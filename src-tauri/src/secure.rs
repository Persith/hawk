//! Cross-platform secret protection (`protect` / `unprotect`):
//! - Windows: DPAPI (`CryptProtectData` / `CryptUnprotectData`), preserving the exact legacy hex encoding.
//! - Linux: symmetric ChaCha20-Poly1305 encrypted with a 32-byte key stored in Secret Service (`keyring`),
//!   falling back to a `0600` key file in `~/.config/hawk/secret.key` when Secret Service is absent.

#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
static USING_FALLBACK: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
pub fn using_fallback() -> bool {
    USING_FALLBACK.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub fn protect(plain: &[u8]) -> Result<String, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI encrypt error: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let hex = hex_encode(slice);
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
        Ok(hex)
    }
}

#[cfg(windows)]
pub fn unprotect(hex_cipher: &str) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let cipher = hex_decode(hex_cipher).ok_or_else(|| "Cipher DPAPI inválido".to_string())?;
    unsafe {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI decrypt error: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let out = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
        Ok(out)
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::{hex_decode, hex_encode, USING_FALLBACK};
    use chacha20poly1305::aead::{Aead, KeyInit};
    use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
    use rand::RngCore;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, OnceLock};

    const PREFIX: &str = "v1:";
    static KEY_CACHE: OnceLock<Mutex<Option<[u8; 32]>>> = OnceLock::new();
    static HAS_SECRET_SERVICE: OnceLock<bool> = OnceLock::new();

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum SecretRead {
        Ok([u8; 32]),
        NotFound,
        Failed(String),
    }

    pub(crate) trait KeyBackend {
        fn has_secret_service(&self) -> bool;
        fn ss_get(&self) -> SecretRead;
        fn ss_set(&self, key: &[u8; 32]) -> Result<(), String>;
        fn file_read(&self) -> Option<[u8; 32]>;
        fn file_write(&self, key: &[u8; 32]) -> Result<(), String>;
        fn file_remove(&self);
    }

    /// Resolves the master key strictly:
    /// - When Secret Service exists on D-Bus: NEVER create/use fallback `secret.key` on error (prevents data loss);
    ///   if `secret.key` exists from before Secret Service was available and SS has no entry yet, migrate it cleanly.
    /// - Only when Secret Service is absent from D-Bus (`!has_secret_service()`): use `secret.key` (0600).
    pub(crate) fn resolve_master_key(
        b: &impl KeyBackend,
        gen_key: impl FnOnce() -> [u8; 32],
    ) -> Result<([u8; 32], bool), String> {
        if b.has_secret_service() {
            match b.ss_get() {
                SecretRead::Ok(k) => return Ok((k, false)),
                SecretRead::Failed(e) => return Err(e),
                SecretRead::NotFound => {
                    let had_file = b.file_read();
                    let key = had_file.unwrap_or_else(gen_key);
                    b.ss_set(&key)?;
                    if had_file.is_some() {
                        b.file_remove();
                    }
                    return Ok((key, false));
                }
            }
        }

        if let Some(k) = b.file_read() {
            return Ok((k, true));
        }
        let k = gen_key();
        b.file_write(&k)?;
        Ok((k, true))
    }

    fn detect_secret_service() -> bool {
        *HAS_SECRET_SERVICE.get_or_init(|| {
            let Ok(conn) = zbus::blocking::Connection::session() else {
                return false;
            };
            conn.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &("org.freedesktop.secrets",),
            )
            .ok()
            .and_then(|m| m.body().deserialize::<bool>().ok())
            .unwrap_or(false)
        })
    }

    fn fallback_key_path() -> PathBuf {
        crate::core::user_file("secret.key")
    }

    fn parse_hex_key(raw: &str) -> Option<[u8; 32]> {
        let bytes = hex_decode(raw.trim())?;
        if bytes.len() != 32 {
            return None;
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        Some(key)
    }

    struct LiveBackend;

    impl KeyBackend for LiveBackend {
        fn has_secret_service(&self) -> bool {
            detect_secret_service()
        }

        fn ss_get(&self) -> SecretRead {
            let entry = match keyring::Entry::new("local.hawk", "master-key") {
                Ok(e) => e,
                Err(e) => return SecretRead::Failed(format!("Secret Service init error: {e}")),
            };
            match entry.get_password() {
                Ok(hex) => parse_hex_key(&hex)
                    .map(SecretRead::Ok)
                    .unwrap_or_else(|| SecretRead::Failed("Chave inválida no Secret Service.".into())),
                Err(keyring::Error::NoEntry) => SecretRead::NotFound,
                Err(e) => SecretRead::Failed(format!("Secret Service bloqueado ou indisponível: {e}")),
            }
        }

        fn ss_set(&self, key: &[u8; 32]) -> Result<(), String> {
            let entry = keyring::Entry::new("local.hawk", "master-key")
                .map_err(|e| format!("Secret Service init error: {e}"))?;
            entry
                .set_password(&hex_encode(key))
                .map_err(|e| format!("Falha ao gravar chave no Secret Service: {e}"))
        }

        fn file_read(&self) -> Option<[u8; 32]> {
            let raw = std::fs::read_to_string(fallback_key_path()).ok()?;
            parse_hex_key(&raw)
        }

        fn file_write(&self, key: &[u8; 32]) -> Result<(), String> {
            let path = fallback_key_path();
            std::fs::write(&path, hex_encode(key)).map_err(|e| format!("secret.key write: {e}"))?;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            Ok(())
        }

        fn file_remove(&self) {
            let _ = std::fs::remove_file(fallback_key_path());
        }
    }

    fn random_key() -> [u8; 32] {
        let mut k = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut k);
        k
    }

    fn load_or_create_key() -> Result<[u8; 32], String> {
        let mutex = KEY_CACHE.get_or_init(|| Mutex::new(None));
        let mut guard = mutex.lock().unwrap();
        if let Some(k) = *guard {
            return Ok(k);
        }

        let (key, fallback) = resolve_master_key(&LiveBackend, random_key)?;
        USING_FALLBACK.store(fallback, Ordering::Relaxed);
        *guard = Some(key);
        Ok(key)
    }

    pub fn probe_secret_service() {
        let _ = load_or_create_key();
    }

    pub fn protect_with_key(key: &[u8; 32], plain: &[u8]) -> Result<String, String> {
        let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ct = cipher
            .encrypt(nonce, plain)
            .map_err(|e| format!("Secret encrypt error: {e}"))?;
        let mut payload = Vec::with_capacity(12 + ct.len());
        payload.extend_from_slice(&nonce_bytes);
        payload.extend_from_slice(&ct);
        Ok(format!("{PREFIX}{}", hex_encode(&payload)))
    }

    pub fn unprotect_with_key(key: &[u8; 32], encoded: &str) -> Result<Vec<u8>, String> {
        let clean = encoded.trim();
        let hex_part = clean
            .strip_prefix(PREFIX)
            .ok_or_else(|| "Formato de segredo inválido para Linux.".to_string())?;
        let data = hex_decode(hex_part).ok_or_else(|| "Dados cifrados inválidos.".to_string())?;
        if data.len() < 12 + 16 {
            return Err("Dados cifrados incompletos.".to_string());
        }
        let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
        let nonce = Nonce::from_slice(&data[..12]);
        cipher
            .decrypt(nonce, &data[12..])
            .map_err(|e| format!("Secret decrypt error: {e}"))
    }

    pub fn protect(plain: &[u8]) -> Result<String, String> {
        protect_with_key(&load_or_create_key()?, plain)
    }

    pub fn unprotect(encoded: &str) -> Result<Vec<u8>, String> {
        unprotect_with_key(&load_or_create_key()?, encoded)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::cell::{Cell, RefCell};

        struct MockBackend {
            has_ss: bool,
            ss_val: RefCell<Option<[u8; 32]>>,
            ss_err: Option<String>,
            file_val: RefCell<Option<[u8; 32]>>,
            wrote_file: Cell<bool>,
            removed_file: Cell<bool>,
        }

        impl KeyBackend for MockBackend {
            fn has_secret_service(&self) -> bool { self.has_ss }
            fn ss_get(&self) -> SecretRead {
                if let Some(e) = &self.ss_err {
                    return SecretRead::Failed(e.clone());
                }
                match *self.ss_val.borrow() {
                    Some(k) => SecretRead::Ok(k),
                    None => SecretRead::NotFound,
                }
            }
            fn ss_set(&self, key: &[u8; 32]) -> Result<(), String> {
                if let Some(e) = &self.ss_err {
                    return Err(e.clone());
                }
                *self.ss_val.borrow_mut() = Some(*key);
                Ok(())
            }
            fn file_read(&self) -> Option<[u8; 32]> { *self.file_val.borrow() }
            fn file_write(&self, key: &[u8; 32]) -> Result<(), String> {
                self.wrote_file.set(true);
                *self.file_val.borrow_mut() = Some(*key);
                Ok(())
            }
            fn file_remove(&self) {
                self.removed_file.set(true);
                *self.file_val.borrow_mut() = None;
            }
        }

        #[test]
        fn encrypt_decrypt_round_trip_and_tamper() {
            let key = [0x42u8; 32];
            let msg = b"refresh-token-secreto";
            let enc = protect_with_key(&key, msg).unwrap();
            assert!(enc.starts_with("v1:"));
            assert_eq!(unprotect_with_key(&key, &enc).unwrap(), msg);

            let mut raw = hex_decode(enc.strip_prefix("v1:").unwrap()).unwrap();
            let last = raw.len() - 1;
            raw[last] ^= 0x01;
            let bad = format!("v1:{}", hex_encode(&raw));
            assert!(unprotect_with_key(&key, &bad).is_err());
        }

        #[test]
        fn without_secret_service_uses_fallback_file() {
            let b = MockBackend {
                has_ss: false,
                ss_val: RefCell::new(None),
                ss_err: None,
                file_val: RefCell::new(None),
                wrote_file: Cell::new(false),
                removed_file: Cell::new(false),
            };
            let (k, fb) = resolve_master_key(&b, || [7u8; 32]).unwrap();
            assert_eq!(k, [7u8; 32]);
            assert!(fb);
            assert!(b.wrote_file.get());
        }

        #[test]
        fn locked_secret_service_returns_error_without_touching_fallback() {
            let b = MockBackend {
                has_ss: true,
                ss_val: RefCell::new(None),
                ss_err: Some("locked".into()),
                file_val: RefCell::new(None),
                wrote_file: Cell::new(false),
                removed_file: Cell::new(false),
            };
            assert!(resolve_master_key(&b, || [9u8; 32]).is_err());
            assert!(!b.wrote_file.get());
        }

        #[test]
        fn migrates_existing_file_key_into_secret_service_and_removes_file() {
            let old_key = [0x11u8; 32];
            let b = MockBackend {
                has_ss: true,
                ss_val: RefCell::new(None),
                ss_err: None,
                file_val: RefCell::new(Some(old_key)),
                wrote_file: Cell::new(false),
                removed_file: Cell::new(false),
            };
            let (k, fb) = resolve_master_key(&b, || [0x99u8; 32]).unwrap();
            assert_eq!(k, old_key);
            assert!(!fb);
            assert_eq!(*b.ss_val.borrow(), Some(old_key));
            assert!(b.removed_file.get());
        }
    }
}

#[cfg(target_os = "linux")]
pub fn protect(plain: &[u8]) -> Result<String, String> {
    linux_impl::protect(plain)
}

#[cfg(target_os = "linux")]
pub fn unprotect(encoded: &str) -> Result<Vec<u8>, String> {
    linux_impl::unprotect(encoded)
}

#[cfg(target_os = "linux")]
pub fn probe() {
    linux_impl::probe_secret_service();
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let clean = s.trim();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        out.push(u8::from_str_radix(&clean[i..i + 2], 16).ok()?);
    }
    Some(out)
}
