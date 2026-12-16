//! Atualização Automática: checks GitHub Releases via tauri-plugin-updater, snoozes in update.json,
//! notifies the notch + Ajustes, and runs the passive NSIS update with progress throttling.

use crate::core::{self, emit};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri_plugin_updater::{Update, UpdaterExt};

const INITIAL_CHECK_DELAY: Duration = Duration::from_secs(20);
const PERIODIC_CHECK_INTERVAL: Duration = Duration::from_secs(4 * 3600);
const SNOOZE_MS: i64 = 24 * 60 * 60 * 1000;
const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(100); // max 10 events/sec

#[derive(Clone, Serialize, Deserialize)]
struct UpdatePrefs {
    #[serde(default)]
    later_version: Option<String>,
    #[serde(default)]
    later_until: i64,
    #[serde(default = "default_auto_check")]
    auto_check: bool,
}

fn default_auto_check() -> bool {
    true
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            later_version: None,
            later_until: 0,
            auto_check: true,
        }
    }
}

struct UpdaterState {
    status: String,
    current: String,
    version: String,
    notes: String,
    progress: f64,
    error: String,
    hidden: bool,
    auto_check: bool,
    later_version: Option<String>,
    later_until: i64,
    busy: bool,
    pending: Option<Update>,
}

static STATE: OnceLock<Mutex<UpdaterState>> = OnceLock::new();

fn state_lock() -> std::sync::MutexGuard<'static, UpdaterState> {
    STATE
        .get_or_init(|| {
            let prefs = load_prefs();
            let current = app_version_fallback();
            Mutex::new(UpdaterState {
                status: "none".to_string(),
                current,
                version: String::new(),
                notes: String::new(),
                progress: 0.0,
                error: String::new(),
                hidden: false,
                auto_check: prefs.auto_check,
                later_version: prefs.later_version,
                later_until: prefs.later_until,
                busy: false,
                pending: None,
            })
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn app_version_fallback() -> String {
    if let Some(app) = core::APP.get() {
        return app.package_info().version.to_string();
    }
    env!("CARGO_PKG_VERSION").to_string()
}

fn prefs_path() -> std::path::PathBuf {
    core::user_file("update.json")
}

fn load_prefs() -> UpdatePrefs {
    let Ok(raw) = std::fs::read_to_string(prefs_path()) else {
        return UpdatePrefs::default();
    };
    serde_json::from_str::<UpdatePrefs>(&raw).unwrap_or_default()
}

fn save_prefs(st: &UpdaterState) {
    let prefs = UpdatePrefs {
        later_version: st.later_version.clone(),
        later_until: st.later_until,
        auto_check: st.auto_check,
    };
    if let Ok(json_text) = serde_json::to_string_pretty(&prefs) {
        let _ = std::fs::write(prefs_path(), json_text);
    }
}

fn is_snoozed(version: &str, later_version: &Option<String>, later_until: i64) -> bool {
    !version.is_empty()
        && later_version.as_deref() == Some(version)
        && core::now_ms() < later_until
}

fn payload(st: &UpdaterState) -> Value {
    json!({
        "state": st.status,
        "current": st.current,
        "version": st.version,
        "notes": st.notes,
        "progress": st.progress,
        "error": st.error,
        "hidden": st.hidden,
        "autoCheck": st.auto_check,
    })
}

fn emit_snapshot(st: &UpdaterState) {
    emit("update", payload(st));
}

/// Called once in Tauri `setup`: loads persisted preferences and starts the periodic check loop.
pub fn init() {
    {
        let mut st = state_lock();
        st.current = app_version_fallback();
    }

    tauri::async_runtime::spawn(async {
        tokio::time::sleep(INITIAL_CHECK_DELAY).await;
        loop {
            let auto = state_lock().auto_check;
            if auto {
                run_check().await;
            }
            tokio::time::sleep(PERIODIC_CHECK_INTERVAL).await;
        }
    });
}

pub fn state() -> Value {
    let mut st = state_lock();
    if st.current.is_empty() {
        st.current = app_version_fallback();
    }
    if st.status == "available" {
        st.hidden = is_snoozed(&st.version, &st.later_version, st.later_until);
    }
    payload(&st)
}

pub fn check_now() {
    tauri::async_runtime::spawn(async {
        run_check().await;
    });
}

pub fn install() {
    tauri::async_runtime::spawn(async {
        run_install().await;
    });
}

pub fn later() {
    let mut st = state_lock();
    if st.version.is_empty() {
        return;
    }
    st.later_version = Some(st.version.clone());
    st.later_until = core::now_ms() + SNOOZE_MS;
    st.hidden = true;
    save_prefs(&st);
    emit_snapshot(&st);
}

pub fn set_auto(on: bool) {
    let mut st = state_lock();
    st.auto_check = on;
    save_prefs(&st);
    emit_snapshot(&st);
}

async fn run_check() {
    {
        let mut st = state_lock();
        if st.busy {
            return;
        }
        st.busy = true;
        st.status = "checking".to_string();
        st.error.clear();
        emit_snapshot(&st);
    }

    let updater = match core::app().updater() {
        Ok(u) => u,
        Err(e) => {
            core::log_launch(&format!("updater init error: {e}"));
            let mut st = state_lock();
            st.busy = false;
            st.status = "none".to_string();
            emit_snapshot(&st);
            return;
        }
    };

    match updater.check().await {
        Ok(Some(upd)) => {
            let ver = upd.version.clone();
            let notes = upd.body.clone().unwrap_or_default();
            let current = upd.current_version.to_string();
            let mut st = state_lock();
            let hidden = is_snoozed(&ver, &st.later_version, st.later_until);
            st.status = "available".to_string();
            st.current = current;
            st.version = ver;
            st.notes = notes;
            st.progress = 0.0;
            st.error.clear();
            st.hidden = hidden;
            st.pending = Some(upd);
            st.busy = false;
            emit_snapshot(&st);
        }
        Ok(None) => {
            let mut st = state_lock();
            st.status = "none".to_string();
            st.version.clear();
            st.notes.clear();
            st.progress = 0.0;
            st.error.clear();
            st.hidden = false;
            st.pending = None;
            st.busy = false;
            emit_snapshot(&st);
        }
        Err(e) => {
            // Network / offline errors fail silently to avoid noisy dialogs.
            core::log_launch(&format!("updater check error: {e}"));
            let mut st = state_lock();
            st.status = "none".to_string();
            st.version.clear();
            st.notes.clear();
            st.progress = 0.0;
            st.error.clear();
            st.hidden = false;
            st.pending = None;
            st.busy = false;
            emit_snapshot(&st);
        }
    }
}

async fn run_install() {
    let cached = {
        let mut st = state_lock();
        if st.busy {
            return;
        }
        st.busy = true;
        st.pending.take()
    };

    let update = if let Some(upd) = cached {
        upd
    } else {
        let updater = match core::app().updater() {
            Ok(u) => u,
            Err(e) => {
                fail_install(&format!("updater init error: {e}"));
                return;
            }
        };
        match updater.check().await {
            Ok(Some(upd)) => upd,
            Ok(None) => {
                let mut st = state_lock();
                st.status = "none".to_string();
                st.version.clear();
                st.notes.clear();
                st.progress = 0.0;
                st.error.clear();
                st.hidden = false;
                st.busy = false;
                emit_snapshot(&st);
                return;
            }
            Err(e) => {
                fail_install(&format!("updater check-before-install error: {e}"));
                return;
            }
        }
    };

    let target_ver = update.version.clone();
    {
        let mut st = state_lock();
        st.status = "downloading".to_string();
        st.current = update.current_version.to_string();
        st.version = target_ver.clone();
        st.notes = update.body.clone().unwrap_or_default();
        st.progress = 0.0;
        st.error.clear();
        st.hidden = false;
        emit_snapshot(&st);
    }

    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now() - PROGRESS_MIN_INTERVAL;

    let res = update
        .download_and_install(
            |chunk_len, content_len| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let pct = match content_len {
                    Some(total) if total > 0 => (downloaded as f64 / total as f64).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                if last_emit.elapsed() >= PROGRESS_MIN_INTERVAL || pct >= 1.0 {
                    last_emit = Instant::now();
                    let mut st = state_lock();
                    st.progress = pct;
                    emit_snapshot(&st);
                }
            },
            || {
                let mut st = state_lock();
                st.status = "installing".to_string();
                st.progress = 1.0;
                emit_snapshot(&st);
            },
        )
        .await;

    match res {
        Ok(()) => {
            core::log_launch(&format!("updater launched installer for {target_ver}"));
            let mut st = state_lock();
            st.busy = false;
            #[cfg(target_os = "linux")]
            {
                st.status = "restarting".to_string();
                emit_snapshot(&st);
                drop(st);
                restart_after_linux_update();
            }
        }
        Err(e) => {
            fail_install(&format!("updater download_and_install error: {e}"));
        }
    }
}

/// The plugin replaced the AppImage (or installed the .deb) but does not reopen Hawk on Linux.
#[cfg(target_os = "linux")]
fn restart_after_linux_update() {
    crate::linux::relaunch_after_exit();
    match core::APP.get() {
        Some(app) => app.exit(0),
        None => std::process::exit(0),
    }
}

fn fail_install(log_msg: &str) {
    core::log_launch(log_msg);
    let mut st = state_lock();
    st.status = "error".to_string();
    st.error = "Não deu para baixar a atualização. Tente de novo mais tarde.".to_string();
    st.busy = false;
    emit_snapshot(&st);
}
