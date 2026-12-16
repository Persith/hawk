//! WhatsApp notifications still in the Windows notification center (UserNotificationListener).
//! Same output as the old src/notify.ps1, one line whenever the list changes:
//!   {"status":"ok","items":[{"id":1,"time":1731340000000,"title":"Maria","body":"oi"}]}
//!   {"status":"denied"}  when Windows does not let Hawk read notifications (Settings > Privacy > Notifications)
//! Nothing is stored. Polled every 1.5 s: an unpackaged app cannot subscribe to NotificationChanged.
//! HAWK_NOTIFY_APP (tests) matches another app instead of WhatsApp.

use crate::json::{string, ticks_to_unix_ms, Obj};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

fn alive(pid: u32) -> bool {
    if pid == 0 { return true; }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(h);
        running
    }
}

fn item(n: &UserNotification, wanted: &str) -> Option<String> {
    let info = n.AppInfo().ok()?;
    let aumid = info.AppUserModelId().map(|s| s.to_string()).unwrap_or_default();
    let name = info.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default();
    if !format!("{aumid} {name}").to_lowercase().contains(wanted) { return None; }
    let binding = n.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?;
    let texts: Vec<String> = binding.GetTextElements().ok()?.into_iter()
        .map(|t| t.Text().map(|s| s.to_string()).unwrap_or_default()).collect();
    let mut o = Obj::new();
    o.int("id", n.Id().ok()? as i64)
        .int("time", ticks_to_unix_ms(n.CreationTime().ok()?.UniversalTime))
        .raw("title", string(texts.first().map(String::as_str).unwrap_or("")))
        .raw("body", string(&texts.iter().skip(1).cloned().collect::<Vec<_>>().join("\n")));
    Some(o.build())
}

fn read_list(listener: &UserNotificationListener, wanted: &str) -> Option<String> {
    if listener.GetAccessStatus().ok()? != UserNotificationListenerAccessStatus::Allowed {
        return Some("{\"status\":\"denied\"}".into());
    }
    let list = listener.GetNotificationsAsync(NotificationKinds::Toast).ok()?.get().ok()?;
    let items: Vec<String> = list.into_iter().filter_map(|n| item(&n, wanted)).collect();
    Some(format!("{{\"status\":\"ok\",\"items\":[{}]}}", items.join(",")))
}

pub fn run(parent: u32, lines: std::sync::mpsc::Receiver<Option<String>>, emit_line: impl Fn(&str)) {
    let wanted = std::env::var("HAWK_NOTIFY_APP").unwrap_or_else(|_| "WhatsApp".into()).to_lowercase();
    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => { eprintln!("notification listener: {}", e.message()); return; }
    };
    let mut last = String::new();
    while alive(parent) {
        match read_list(&listener, &wanted) {
            Some(line) if line != last => { emit_line(&line); last = line; }
            Some(_) => {}
            None => eprintln!("could not read the notification center"),
        }
        // commands wake the loop at once; the list is read again right after them
        match lines.recv_timeout(Duration::from_millis(1500)) {
            Ok(Some(cmd)) => {
                let mut todo = vec![cmd];
                while let Ok(next) = lines.try_recv() {
                    match next { Some(c) => todo.push(c), None => return }
                }
                for c in todo {
                    if let Some(id) = c.trim().strip_prefix("remove ").and_then(|v| v.trim().parse::<u32>().ok()) {
                        if let Err(e) = listener.RemoveNotification(id) { eprintln!("remove: {}", e.message()); }
                    }
                }
            }
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return, // stdin closed: Hawk quit
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
