//! Read-only Firewall diagnostics (Windows Defender via COM on Windows; `ufw` / `firewalld` on Linux)
//! plus Hawk rule-naming helpers. Never disables firewall or modifies non-Hawk rules.

use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::path::{Path, PathBuf};
#[cfg(windows)]
use windows::core::{Interface, IUnknown, VARIANT};
#[cfg(windows)]
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
#[cfg(windows)]
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, NetFwPolicy2, NET_FW_ACTION_ALLOW, NET_FW_ACTION_BLOCK,
    NET_FW_PROFILE2_ALL, NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC,
    NET_FW_PROFILE_TYPE2, NET_FW_RULE_DIR_IN,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
#[cfg(windows)]
use windows::Win32::System::Ole::IEnumVARIANT;

#[cfg(windows)]
const BASE_TCP_RULE_NAME: &str = "Hawk - Compartilhamento de Mouse (TCP 53341-53345)";
#[cfg(windows)]
const LEGACY_UDP_RULE_NAME: &str = "Hawk - Compartilhamento de Mouse (UDP 53340)";
#[cfg(windows)]
const PROTOCOL_TCP: i32 = 6;
#[cfg(windows)]
const PROTOCOL_ANY: i32 = 256;
#[cfg(windows)]
const VT_DISPATCH: u16 = 9;
#[cfg(windows)]
const VT_UNKNOWN: u16 = 13;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallDiagnosis {
    pub estado: String,
    pub detalhe: String,
}

static LAST_DIAGNOSIS: OnceLock<Mutex<(Option<Instant>, FirewallDiagnosis)>> = OnceLock::new();

fn diag_mutex() -> &'static Mutex<(Option<Instant>, FirewallDiagnosis)> {
    LAST_DIAGNOSIS.get_or_init(|| {
        Mutex::new((
            None,
            FirewallDiagnosis {
                estado: "faltando".to_string(),
                #[cfg(windows)]
                detalhe: "Verificando regras do Firewall do Windows…".to_string(),
                #[cfg(not(windows))]
                detalhe: "Verificando regras do Firewall…".to_string(),
            },
        ))
    })
}

pub fn cached_diagnosis() -> FirewallDiagnosis {
    diag_mutex().lock().unwrap().1.clone()
}

pub fn diagnose_if_stale(max_age: Duration) -> FirewallDiagnosis {
    let stale = {
        let guard = diag_mutex().lock().unwrap();
        match guard.0 {
            Some(at) => at.elapsed() >= max_age,
            None => true,
        }
    };
    if stale {
        diagnose_and_cache()
    } else {
        cached_diagnosis()
    }
}

pub fn diagnose_and_cache() -> FirewallDiagnosis {
    let diag = diagnose();
    *diag_mutex().lock().unwrap() = (Some(Instant::now()), diag.clone());
    diag
}

#[cfg(windows)]
mod win_fw {
    use super::*;

    fn normalize_path(s: &str) -> String {
    let trimmed = s.trim().trim_matches('"');
    let expanded = expand_env_vars(trimmed);
    expanded.replace('/', "\\").to_ascii_lowercase()
}

fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if let Ok(val) = std::env::var(var) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            out.push_str(after);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

pub fn is_test_exe(exe: &Path) -> bool {
    let Ok(local_app_data) = std::env::var("LOCALAPPDATA") else {
        return true;
    };
    let installed_dir = PathBuf::from(local_app_data).join("Hawk");
    let exe_norm = normalize_path(&exe.to_string_lossy());
    let dir_norm = normalize_path(&installed_dir.to_string_lossy());
    !(exe_norm.starts_with(&(dir_norm.clone() + "\\")) || exe_norm == dir_norm)
}

pub fn tcp_rule_name_for_exe(exe: &Path) -> String {
    if is_test_exe(exe) {
        format!("{BASE_TCP_RULE_NAME} (teste)")
    } else {
        BASE_TCP_RULE_NAME.to_string()
    }
}

pub fn legacy_udp_rule_name_for_exe(exe: &Path) -> String {
    if is_test_exe(exe) {
        format!("{LEGACY_UDP_RULE_NAME} (teste)")
    } else {
        LEGACY_UDP_RULE_NAME.to_string()
    }
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn enter() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { should_uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("CoInitializeEx falhou: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

fn rule_covers_kvm_ports(local_ports: &str) -> bool {
    let p = local_ports.trim();
    if p.is_empty() || p == "*" {
        return true;
    }
    let mut covered_53341 = false;
    for part in p.split(',') {
        let token = part.trim();
        if let Some((a, b)) = token.split_once('-') {
            if let (Ok(start), Ok(end)) = (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                if start <= 53341 && end >= 53341 {
                    covered_53341 = true;
                }
            }
        } else if token == "53341" {
            covered_53341 = true;
        }
    }
    covered_53341
}

fn active_profile_list(mask: i32) -> Vec<NET_FW_PROFILE_TYPE2> {
    let mut list = Vec::new();
    for p in [
        NET_FW_PROFILE2_DOMAIN,
        NET_FW_PROFILE2_PRIVATE,
        NET_FW_PROFILE2_PUBLIC,
    ] {
        if (mask & p.0) != 0 {
            list.push(p);
        }
    }
    if list.is_empty() {
        list.push(NET_FW_PROFILE2_PRIVATE);
        list.push(NET_FW_PROFILE2_PUBLIC);
    }
    list
}

pub fn diagnose() -> FirewallDiagnosis {
    let Ok(exe) = std::env::current_exe() else {
        return FirewallDiagnosis {
            estado: "faltando".to_string(),
            detalhe: "Não foi possível identificar o caminho do executável do Hawk.".to_string(),
        };
    };
    let current_exe_norm = normalize_path(&exe.to_string_lossy());
    let current_file_name = exe
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "hawk.exe".to_string());
    let expected_rule_norm = tcp_rule_name_for_exe(&exe).to_ascii_lowercase();

    let Ok(_com) = ComGuard::enter() else {
        return FirewallDiagnosis {
            estado: "faltando".to_string(),
            detalhe: "Não foi possível consultar o Firewall do Windows neste momento.".to_string(),
        };
    };

    unsafe {
        let Ok(policy): windows::core::Result<INetFwPolicy2> =
            CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)
        else {
            return FirewallDiagnosis {
                estado: "faltando".to_string(),
                detalhe: "Serviço do Firewall do Windows indisponível.".to_string(),
            };
        };

        let current_profiles = policy.CurrentProfileTypes().unwrap_or(0);
        let profiles = active_profile_list(current_profiles);

        let mut any_fw_enabled = false;
        let mut block_all_inbound = false;
        for &prof in &profiles {
            if policy
                .get_FirewallEnabled(prof)
                .map(|b| b.as_bool())
                .unwrap_or(false)
            {
                any_fw_enabled = true;
                if policy
                    .get_BlockAllInboundTraffic(prof)
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
                {
                    block_all_inbound = true;
                }
            }
        }

        if !any_fw_enabled {
            return FirewallDiagnosis {
                estado: "ok".to_string(),
                detalhe: "O Firewall do Windows está desligado no perfil de rede atual.".to_string(),
            };
        }
        if block_all_inbound {
            return FirewallDiagnosis {
                estado: "bloqueado".to_string(),
                detalhe: "O Firewall do Windows está configurado para bloquear todas as conexões de entrada no perfil atual.".to_string(),
            };
        }

        let Ok(rules) = policy.Rules() else {
            return FirewallDiagnosis {
                estado: "faltando".to_string(),
                detalhe: "Não foi possível ler as regras do Firewall do Windows.".to_string(),
            };
        };
        let Ok(unknown) = rules._NewEnum() else {
            return FirewallDiagnosis {
                estado: "faltando".to_string(),
                detalhe: "Não foi possível listar as regras do Firewall do Windows.".to_string(),
            };
        };
        let Ok(enum_var): windows::core::Result<IEnumVARIANT> = unknown.cast() else {
            return FirewallDiagnosis {
                estado: "faltando".to_string(),
                detalhe: "Erro ao enumerar regras do Firewall do Windows.".to_string(),
            };
        };

        let mut has_block_for_exe = false;
        let mut has_allow_for_exe = false;
        let mut has_disabled_for_exe = false;
        let mut has_other_path = false;

        let active_mask = if current_profiles != 0 {
            current_profiles
        } else {
            NET_FW_PROFILE2_PRIVATE.0 | NET_FW_PROFILE2_PUBLIC.0
        };

        let mut vars: [VARIANT; 32] = std::array::from_fn(|_| VARIANT::default());
        loop {
            let mut fetched = 0u32;
            let hr = enum_var.Next(&mut vars, &mut fetched);
            if fetched == 0 {
                break;
            }
            for var in vars.iter().take(fetched as usize) {
                // the enumerator hands out rules as VT_DISPATCH, which IUnknown::try_from(VARIANT) rejects
                // (it only takes VT_UNKNOWN): read the interface pointer directly for both kinds
                let raw = var.as_raw();
                let vt = raw.Anonymous.Anonymous.vt;
                let ptr = raw.Anonymous.Anonymous.Anonymous.pdispVal;
                if (vt != VT_DISPATCH && vt != VT_UNKNOWN) || ptr.is_null() {
                    continue;
                }
                let Some(unk) = IUnknown::from_raw_borrowed(&ptr) else {
                    continue;
                };
                let Ok(rule): windows::core::Result<INetFwRule> = unk.cast() else {
                    continue;
                };
                if rule.Direction().ok() != Some(NET_FW_RULE_DIR_IN) {
                    continue;
                }
                let prof_mask = rule.Profiles().unwrap_or(NET_FW_PROFILE2_ALL.0);
                if prof_mask != NET_FW_PROFILE2_ALL.0 && (prof_mask & active_mask) == 0 {
                    continue;
                }
                let proto = rule.Protocol().unwrap_or(PROTOCOL_ANY);
                if proto != PROTOCOL_TCP && proto != PROTOCOL_ANY {
                    continue;
                }

                let app_raw = rule
                    .ApplicationName()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let app_norm = normalize_path(&app_raw);
                let name_norm = rule
                    .Name()
                    .map(|b| b.to_string().trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let ports_str = rule
                    .LocalPorts()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let enabled = rule.Enabled().map(|b| b.as_bool()).unwrap_or(false);
                let action = rule.Action().unwrap_or(NET_FW_ACTION_BLOCK);

                let is_current_exe = !app_norm.is_empty() && app_norm == current_exe_norm;
                let is_hawk_tcp_rule_name = name_norm == expected_rule_norm
                    || name_norm == BASE_TCP_RULE_NAME.to_ascii_lowercase();
                let is_same_exe_basename = !app_norm.is_empty()
                    && app_norm.ends_with(&format!("\\{current_file_name}"));

                if is_current_exe {
                    if !rule_covers_kvm_ports(&ports_str) {
                        continue;
                    }
                    if action == NET_FW_ACTION_BLOCK && enabled {
                        has_block_for_exe = true;
                    } else if action == NET_FW_ACTION_ALLOW {
                        if enabled {
                            has_allow_for_exe = true;
                        } else {
                            has_disabled_for_exe = true;
                        }
                    }
                } else if (is_hawk_tcp_rule_name || (is_same_exe_basename && rule_covers_kvm_ports(&ports_str)))
                    && !app_norm.is_empty()
                    && action == NET_FW_ACTION_ALLOW
                    && enabled
                {
                    has_other_path = true;
                }
            }
            for var in vars.iter_mut().take(fetched as usize) {
                *var = VARIANT::default();
            }
            if hr == S_FALSE {
                break;
            }
        }

        if has_block_for_exe {
            FirewallDiagnosis {
                estado: "bloqueado".to_string(),
                detalhe: "Existe uma regra de bloqueio no Firewall do Windows impedindo conexões para o Hawk (comum quando o aviso inicial do Windows foi recusado).".to_string(),
            }
        } else if has_allow_for_exe {
            FirewallDiagnosis {
                estado: "ok".to_string(),
                detalhe: "Regra de entrada TCP (53341–53345) ativa no Firewall do Windows para este Hawk.".to_string(),
            }
        } else if has_disabled_for_exe {
            FirewallDiagnosis {
                estado: "desativada".to_string(),
                detalhe: "A regra do Firewall do Windows para o Hawk existe, mas está desmarcada.".to_string(),
            }
        } else if has_other_path {
            FirewallDiagnosis {
                estado: "outro_caminho".to_string(),
                detalhe: "Existe uma regra do Firewall do Windows apontando para outra pasta do Hawk.".to_string(),
            }
        } else {
            FirewallDiagnosis {
                estado: "faltando".to_string(),
                detalhe: "Ainda não existe regra liberando a entrada TCP (53341–53345) no Firewall do Windows.".to_string(),
            }
        }
    }
}

pub fn open_firewall_settings() -> Result<(), String> {
    std::process::Command::new("control.exe")
        .args([
            "/name",
            "Microsoft.WindowsFirewall",
            "/page",
            "pageConfigureApps",
        ])
        .spawn()
        .map_err(|e| format!("Não foi possível abrir o Firewall do Windows: {e}"))?;
    Ok(())
}
} // mod win_fw

#[cfg(windows)]
pub use win_fw::{diagnose, legacy_udp_rule_name_for_exe, open_firewall_settings, tcp_rule_name_for_exe};

#[cfg(all(test, target_os = "linux"))]
pub fn diagnose_from_firewalld_output(text: &str) -> FirewallDiagnosis {
    if crate::linux::firewall::firewalld_ports_has_tcp(text, 53341, Some(53345)) {
        FirewallDiagnosis {
            estado: "ok".to_string(),
            detalhe: "Portas TCP 53341–53345 liberadas no firewalld.".to_string(),
        }
    } else {
        FirewallDiagnosis {
            estado: "faltando".to_string(),
            detalhe: "O firewalld está ativo e bloqueia TCP 53341–53345.".to_string(),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
pub fn diagnose_from_ufw_output(text: &str) -> FirewallDiagnosis {
    match crate::linux::firewall::ufw_status_allows_tcp(text, 53341, Some(53345)) {
        Some(true) => FirewallDiagnosis {
            estado: "ok".to_string(),
            detalhe: "Portas TCP 53341–53345 liberadas no ufw.".to_string(),
        },
        Some(false) => FirewallDiagnosis {
            estado: "faltando".to_string(),
            detalhe: "O ufw está ativo e ainda não liberou TCP 53341–53345.".to_string(),
        },
        None => FirewallDiagnosis {
            estado: "ok".to_string(),
            detalhe: "ufw inativo.".to_string(),
        },
    }
}

#[cfg(target_os = "linux")]
pub fn diagnose() -> FirewallDiagnosis {
    let val = crate::linux::firewall::diagnose_tcp(53341, Some(53345));
    FirewallDiagnosis {
        estado: val
            .get("estado")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("ok")
            .to_string(),
        detalhe: val
            .get("detalhe")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
    }
}

#[cfg(target_os = "linux")]
pub fn open_firewall_settings() -> Result<(), String> {
    let res = crate::linux::firewall::open_settings();
    if res.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err("Nenhum painel gráfico de firewall (gufw ou firewall-config) encontrado.".to_string())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn firewalld_sample_outputs() {
        let ok = diagnose_from_firewalld_output("53318/tcp 53341-53345/tcp");
        assert_eq!(ok.estado, "ok");

        let ok_wide = diagnose_from_firewalld_output("53340-53350/tcp");
        assert_eq!(ok_wide.estado, "ok");

        let missing = diagnose_from_firewalld_output("53318/tcp 22/tcp");
        assert_eq!(missing.estado, "faltando");
    }

    #[test]
    fn ufw_sample_outputs() {
        let active_ok = "Status: active\n\nTo Action From\n53341:53345/tcp ALLOW Anywhere\n";
        assert_eq!(diagnose_from_ufw_output(active_ok).estado, "ok");

        let active_dash = "Status: active\n53341-53345/tcp ALLOW IN Anywhere\n";
        assert_eq!(diagnose_from_ufw_output(active_dash).estado, "ok");

        let active_missing = "Status: active\n22/tcp ALLOW Anywhere\n53341:53345/tcp DENY Anywhere\n";
        assert_eq!(diagnose_from_ufw_output(active_missing).estado, "faltando");

        let inactive = "Status: inactive\n";
        assert_eq!(diagnose_from_ufw_output(inactive).estado, "ok");
    }
}
