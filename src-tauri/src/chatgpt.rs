//! ChatGPT card (Ajustes > ChatGPT): follows the ChatGPT app for Windows and tells when an answer is done.
//! No account, no API: Hawk only looks at the app's window through UI Automation (what screen readers use).
//! While ChatGPT writes an answer its window shows a "stop" button (Stop streaming / Parar...); Hawk checks
//! for it every 1.5 s: it appears = working, it is gone (twice in a row) = done. Nothing is read from the
//! conversation itself. The states go to the panel as the same hook-style events as Claude / Antigravity
//! ("chatgpt": UserPromptSubmit, then Stop), so the card reuses claude-state.js.
//! Experimental: the button's name is the app's choice and may change when it updates.

use crate::core::{self, emit};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};

static GEN: AtomicU64 = AtomicU64::new(0);
const SESSION: &str = "gpt:app";

/// on / off from Ajustes (and at start-up)
pub fn set(on: bool) {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if !on { return; }
    std::thread::spawn(move || watch(gen));
}

fn is_chatgpt(pid: u32) -> bool {
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok { return false; }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
        path.rsplit('\\').next().map_or(false, |n| n == "chatgpt.exe")
    }
}

/// the ChatGPT app's visible top-level windows
pub fn windows_of_app() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let out = &mut *(lp.0 as *mut Vec<HWND>);
        if IsWindowVisible(h).as_bool() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != 0 && is_chatgpt(pid) { out.push(h); }
        }
        BOOL(1)
    }
    let mut out: Vec<HWND> = Vec::new();
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize)); }
    out
}

/// a button that stops the answer being written
fn is_stop(name: &str, id: &str) -> bool {
    let n = name.trim().to_lowercase();
    let id = id.to_lowercase();
    const WORDS: &[&str] = &["stop streaming", "stop generating", "stop response", "stop responding",
        "parar de gerar", "parar streaming", "parar resposta", "parar de responder", "interromper"];
    n == "stop" || n == "parar" || WORDS.iter().any(|w| n.contains(w)) || id.contains("stop-button") || id.contains("stopbutton")
}

/// is an answer being written in any of the app's windows?
fn writing(uia: &windows::Win32::UI::Accessibility::IUIAutomation, wins: &[HWND]) -> bool {
    use windows::Win32::UI::Accessibility::{TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId};
    unsafe {
        let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::core::VARIANT::from(UIA_ButtonControlTypeId.0)) else { return false };
        for h in wins {
            let Ok(el) = uia.ElementFromHandle(*h) else { continue };
            let Ok(all) = el.FindAll(TreeScope_Descendants, &cond) else { continue };
            for i in 0..all.Length().unwrap_or(0) {
                let Ok(b) = all.GetElement(i) else { continue };
                let name = b.CurrentName().map(|s| s.to_string()).unwrap_or_default();
                let id = b.CurrentAutomationId().map(|s| s.to_string()).unwrap_or_default();
                if is_stop(&name, &id) { return true; }
            }
        }
    }
    false
}

fn watch(gen: u64) {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let uia: IUIAutomation = match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
        Ok(u) => u,
        Err(e) => { core::log_launch(&format!("chatgpt: UI Automation {e}")); return; }
    };
    let mut working = false;
    let mut misses = 0;
    while GEN.load(Ordering::SeqCst) == gen {
        let wins = windows_of_app();
        let now = !wins.is_empty() && writing(&uia, &wins);
        if now {
            misses = 0;
            if !working {
                working = true;
                emit("chatgpt", json!({ "session_id": SESSION, "cwd": "ChatGPT", "hook_event_name": "UserPromptSubmit", "prompt": "" }));
            }
        } else if working {
            misses += 1;
            // gone twice in a row (or the app closed): the answer is done
            if misses >= 2 || wins.is_empty() {
                working = false;
                misses = 0;
                emit("chatgpt", json!({ "session_id": SESSION, "cwd": "ChatGPT", "hook_event_name": "Stop", "last_assistant_message": "" }));
            }
        }
        std::thread::sleep(Duration::from_millis(if wins.is_empty() { 3000 } else { 1500 }));
    }
}

/// the card clicked: the ChatGPT app in front (false = it is not open)
pub fn open() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
    let Some(h) = windows_of_app().into_iter().next() else { return false };
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        let _ = SetForegroundWindow(h);
    }
    true
}
