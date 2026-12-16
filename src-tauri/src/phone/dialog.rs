use std::path::PathBuf;

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::process::Command;

    use tauri::Manager;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FOLDERID_Downloads, IFileOpenDialog, IShellItemArray, SHGetKnownFolderPath,
        FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
        KF_FLAG_DEFAULT, SIGDN_FILESYSPATH,
    };

    pub fn downloads_dir() -> PathBuf {
        unsafe {
            if let Ok(raw) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
                let s = raw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(raw.0 as *const _));
                if !s.is_empty() {
                    let p = PathBuf::from(s);
                    if p.exists() {
                        return p;
                    }
                }
            }
        }
        let fallback = crate::core::home().join("Downloads");
        let _ = std::fs::create_dir_all(&fallback);
        fallback
    }

    pub fn phone_window_hwnd() -> Option<isize> {
        let app = crate::core::app();
        let win = app.get_webview_window("phone")?;
        win.hwnd().ok().map(|h| h.0 as isize)
    }

    pub fn pick_files_multi() -> Result<Option<Vec<PathBuf>>, String> {
        let owner_raw = phone_window_hwnd().unwrap_or(0);
        let (tx, rx) = std::sync::mpsc::channel();

        std::thread::spawn(move || {
            let res = unsafe { pick_files_sta(owner_raw) };
            let _ = tx.send(res);
        });

        rx.recv()
            .map_err(|_| "Falha ao abrir o seletor de arquivos".to_string())?
    }

    unsafe fn pick_files_sta(owner_raw: isize) -> Result<Option<Vec<PathBuf>>, String> {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();

        let result = (|| -> Result<Option<Vec<PathBuf>>, String> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("Erro ao criar diálogo: {e}"))?;

            let opts = dialog
                .GetOptions()
                .map_err(|e| format!("Erro ao ler opções do diálogo: {e}"))?;
            dialog
                .SetOptions(
                    opts | FOS_ALLOWMULTISELECT
                        | FOS_FORCEFILESYSTEM
                        | FOS_FILEMUSTEXIST
                        | FOS_PATHMUSTEXIST,
                )
                .map_err(|e| format!("Erro ao configurar diálogo: {e}"))?;

            let title: Vec<u16> = "Selecionar arquivos para enviar ao celular\0"
                .encode_utf16()
                .collect();
            let _ = dialog.SetTitle(windows::core::PCWSTR(title.as_ptr()));

            let owner = if owner_raw != 0 {
                HWND(owner_raw as *mut _)
            } else {
                HWND::default()
            };

            if let Err(err) = dialog.Show(owner) {
                if err.code() == ERROR_CANCELLED.to_hresult() {
                    return Ok(None);
                }
                return Err(format!("Diálogo cancelado ou falhou: {err}"));
            }

            let items: IShellItemArray = dialog
                .GetResults()
                .map_err(|e| format!("Erro ao obter arquivos selecionados: {e}"))?;
            let count = items
                .GetCount()
                .map_err(|e| format!("Erro ao contar arquivos: {e}"))?;

            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(item) = items.GetItemAt(i) {
                    if let Ok(psz) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        let s = pwstr_take_and_free(psz);
                        if !s.is_empty() {
                            paths.push(PathBuf::from(s));
                        }
                    }
                }
            }
            Ok(Some(paths))
        })();

        if should_uninit {
            CoUninitialize();
        }
        result
    }

    unsafe fn pwstr_take_and_free(ptr: PWSTR) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let s = ptr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(ptr.0 as *const _));
        s
    }

    pub fn reveal_in_explorer(path: &str) {
        let p = PathBuf::from(path);
        if !p.exists() {
            if let Some(parent) = p.parent() {
                if parent.exists() {
                    let _ = Command::new("explorer.exe").arg(parent).spawn();
                }
            }
            return;
        }
        let canonical = std::fs::canonicalize(&p).unwrap_or(p);
        let clean = canonical
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        use std::os::windows::process::CommandExt;
        let _ = Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", clean.replace('/', "\\")))
            .spawn();
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::PathBuf;

    pub fn downloads_dir() -> PathBuf {
        if let Some(d) = dirs::download_dir().filter(|p| p.exists()) {
            return d;
        }
        let fallback = crate::core::home().join("Downloads");
        let _ = std::fs::create_dir_all(&fallback);
        fallback
    }

    pub fn pick_files_multi() -> Result<Option<Vec<PathBuf>>, String> {
        Ok(crate::linux::capture::pick_files(
            "phone",
            "Selecionar arquivos para enviar ao celular",
        ))
    }

    pub fn reveal_in_explorer(path: &str) {
        crate::core::reveal_path(path);
    }
}

pub fn downloads_dir() -> PathBuf {
    imp::downloads_dir()
}

pub fn pick_files_multi() -> Result<Option<Vec<PathBuf>>, String> {
    imp::pick_files_multi()
}

pub fn reveal_in_explorer(path: &str) {
    imp::reveal_in_explorer(path)
}
