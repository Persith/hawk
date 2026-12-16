//! Linux firewall diagnosis (`ufw` / `firewalld`) and `pkexec` port authorization helper.
//! Shared between Phone (`phone/mod.rs`) and LAN KVM (Fase 4).

use crate::linux::env::{self, run_pkexec};
use serde_json::{json, Value};
use std::process::Command;

fn firewalld_running() -> bool {
    Command::new("firewall-cmd")
        .arg("--state")
        .output()
        .map_or(false, |o| {
            o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "running"
        })
}

fn firewalld_has_tcp(port: u16, range_end: Option<u16>) -> bool {
    let Ok(out) = Command::new("firewall-cmd").arg("--list-ports").output() else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    firewalld_ports_has_tcp(&text, port, range_end)
}

pub(crate) fn firewalld_ports_has_tcp(text: &str, port: u16, range_end: Option<u16>) -> bool {
    let target = match range_end {
        Some(end) => format!("{port}-{end}/tcp"),
        None => format!("{port}/tcp"),
    };
    if text.split_whitespace().any(|t| t == target) {
        return true;
    }
    let want_hi = range_end.unwrap_or(port);
    for tok in text.split_whitespace() {
        if let Some(r) = tok.strip_suffix("/tcp") {
            if let Some((a, b)) = r.split_once('-') {
                if let (Ok(lo), Ok(hi)) = (a.parse::<u16>(), b.parse::<u16>()) {
                    if lo <= port && want_hi <= hi {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn ufw_status_text() -> Option<(bool, String)> {
    if let Ok(o) = Command::new("ufw").arg("status").output() {
        if o.status.success() {
            let txt = String::from_utf8_lossy(&o.stdout).to_string();
            let active = txt.lines().any(|l| {
                let s = l.to_ascii_lowercase();
                s.starts_with("status:") && s.contains("active") && !s.contains("inactive")
            });
            return Some((active, txt));
        }
    }
    let conf = std::fs::read_to_string("/etc/ufw/ufw.conf").ok()?;
    let active = conf.lines().any(|l| {
        let s = l.trim().to_ascii_lowercase();
        s == "enabled=yes"
    });
    let mut rules = std::fs::read_to_string("/etc/ufw/user.rules").unwrap_or_default();
    if let Ok(r6) = std::fs::read_to_string("/etc/ufw/user6.rules") {
        rules.push('\n');
        rules.push_str(&r6);
    }
    Some((active, rules))
}

#[cfg(test)]
pub(crate) fn ufw_status_allows_tcp(text: &str, port: u16, range_end: Option<u16>) -> Option<bool> {
    let has_status_header = text
        .lines()
        .any(|l| l.to_ascii_lowercase().trim_start().starts_with("status:"));
    if has_status_header {
        let active = text.lines().any(|l| {
            let s = l.to_ascii_lowercase();
            s.starts_with("status:") && s.contains("active") && !s.contains("inactive")
        });
        if !active {
            return None;
        }
    }
    Some(ufw_has_tcp(text, port, range_end))
}

pub(crate) fn ufw_has_tcp(text: &str, port: u16, range_end: Option<u16>) -> bool {
    let single = format!("{port}/tcp");
    let colon = range_end.map(|e| format!("{port}:{e}/tcp"));
    let dash = range_end.map(|e| format!("{port}-{e}/tcp"));
    for line in text.lines() {
        let low = line.to_ascii_lowercase();
        if low.contains("deny") || low.contains("reject") {
            continue;
        }
        if low.contains(&single)
            || colon.as_ref().map_or(false, |c| low.contains(c))
            || dash.as_ref().map_or(false, |d| low.contains(d))
            || low.contains(&format!("--dport {port} "))
            || (range_end.is_some() && low.contains(&format!("--dport {port}:{}", range_end.unwrap())))
        {
            return true;
        }
    }
    false
}

/// Diagnoses whether TCP `port` (or inclusive range `[port, range_end]`) is allowed.
pub fn diagnose_tcp(port: u16, range_end: Option<u16>) -> Value {
    if firewalld_running() {
        if firewalld_has_tcp(port, range_end) {
            return json!({ "estado": "ok", "tipo": "firewalld", "detalhe": "Porta liberada no firewalld." });
        }
        return json!({
            "estado": "faltando",
            "tipo": "firewalld",
            "detalhe": match range_end {
                Some(e) => format!("O firewalld está ativo e bloqueia TCP {port}–{e}."),
                None => format!("O firewalld está ativo e ainda não liberou a porta TCP {port}."),
            }
        });
    }

    if let Some((active, txt)) = ufw_status_text() {
        if active {
            if ufw_has_tcp(&txt, port, range_end) {
                return json!({ "estado": "ok", "tipo": "ufw", "detalhe": "Porta liberada no ufw." });
            }
            return json!({
                "estado": "faltando",
                "tipo": "ufw",
                "detalhe": match range_end {
                    Some(e) => format!("O ufw está ativo e ainda não liberou TCP {port}–{e}."),
                    None => format!("O ufw está ativo e ainda não liberou a porta TCP {port}."),
                }
            });
        }
        return json!({ "estado": "ok", "tipo": "ufw-inativo", "detalhe": "ufw inativo." });
    }

    json!({ "estado": "ok", "tipo": "nenhum", "detalhe": "Nenhum firewall restritivo detectado." })
}

/// Opens `port` (or `[port, range_end]`) in firewalld or ufw via `pkexec` without `/tmp` files.
pub fn allow_tcp(port: u16, range_end: Option<u16>) -> Value {
    let res = if firewalld_running() {
        let spec = match range_end {
            Some(e) => format!("{port}-{e}/tcp"),
            None => format!("{port}/tcp"),
        };
        run_pkexec(
            &format!("firewall-cmd --permanent --add-port={spec} && firewall-cmd --reload"),
            None,
        )
    } else if env::find_in_path("ufw").is_some() {
        let spec = match range_end {
            Some(e) => format!("{port}:{e}/tcp"),
            None => format!("{port}/tcp"),
        };
        run_pkexec(&format!("ufw allow {spec} comment 'Hawk'"), None)
    } else {
        Ok(())
    };

    let fw = diagnose_tcp(port, range_end);
    match res {
        Ok(()) => json!({ "ok": true, "firewall": fw }),
        Err(error) => json!({ "ok": false, "error": error, "firewall": fw }),
    }
}

pub fn open_settings() -> Value {
    let ok = Command::new("gufw").spawn().is_ok()
        || Command::new("firewall-config").spawn().is_ok();
    json!({ "ok": ok })
}
