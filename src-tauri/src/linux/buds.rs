//! Linux Samsung Galaxy Buds settings (RFCOMM over BlueZ `ProfileManager1` + `AF_BLUETOOTH` fallback).
//! Protocol, frames, and state structs live in `crate::buds_proto` (zero duplication with Windows).

use crate::buds_proto::{
    self, apply_message, decode, eq_frame, family_for_uuid, guess, noise_frame, uuid_str, Family, State,
};
use crate::core::{self, emit};
use std::collections::HashMap;
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

pub const LABEL: &str = buds_proto::LABEL;

struct Session {
    gen: u64,
    fd: Option<i32>,
    state: State,
}

static SESSION: Mutex<Session> = Mutex::new(Session {
    gen: 0,
    fd: None,
    state: State::closed(),
});

fn send_state() {
    let s = SESSION.lock().unwrap().state.clone();
    emit("buds-state", s);
}

pub fn state() -> serde_json::Value {
    serde_json::to_value(SESSION.lock().unwrap().state.clone()).unwrap_or_default()
}

fn on_message(id: u8, p: &[u8]) {
    let mut s = SESSION.lock().unwrap();
    if apply_message(&mut s.state, id, p) {
        drop(s);
        send_state();
    }
}

fn write_fd(fd: i32, bytes: &[u8]) {
    unsafe {
        let mut sent = 0;
        while sent < bytes.len() {
            let n = libc::write(fd, bytes[sent..].as_ptr() as *const libc::c_void, bytes.len() - sent);
            if n <= 0 {
                break;
            }
            sent += n as usize;
        }
    }
}

fn write(bytes: &[u8]) {
    let fd = SESSION.lock().unwrap().fd;
    if let Some(f) = fd {
        write_fd(f, bytes);
    }
}

fn close_socket() {
    let fd = SESSION.lock().unwrap().fd.take();
    if let Some(f) = fd {
        unsafe {
            libc::shutdown(f, libc::SHUT_RDWR);
            libc::close(f);
        }
    }
}

struct BudsProfileHandler {
    tx: Mutex<Option<mpsc::Sender<OwnedFd>>>,
}

#[zbus::interface(name = "org.bluez.Profile1")]
impl BudsProfileHandler {
    fn new_connection(
        &self,
        _device: OwnedObjectPath,
        fd: zbus::zvariant::OwnedFd,
        _props: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<()> {
        let std_fd: OwnedFd = fd.into();
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(std_fd);
        }
        Ok(())
    }

    fn request_disconnection(&self, _device: OwnedObjectPath) -> zbus::fdo::Result<()> {
        Ok(())
    }

    fn release(&self) -> zbus::fdo::Result<()> {
        Ok(())
    }
}

fn find_bluez_device_path(conn: &Connection, addr12: &str) -> Option<String> {
    let reply = conn
        .call_method(
            Some("org.bluez"),
            "/",
            Some("org.freedesktop.DBus.ObjectManager"),
            "GetManagedObjects",
            &(),
        )
        .ok()?;
    let objs: HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>> =
        reply.body().deserialize().ok()?;
    let suffix = format!(
        "dev_{}_{}_{}_{}_{}_{}",
        &addr12[0..2],
        &addr12[2..4],
        &addr12[4..6],
        &addr12[6..8],
        &addr12[8..10],
        &addr12[10..12]
    );
    objs.into_iter().find_map(|(path, ifaces)| {
        if ifaces.contains_key("org.bluez.Device1") && path.as_str().ends_with(&suffix) {
            Some(path.as_str().to_string())
        } else {
            None
        }
    })
}

static PROFILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Opens an RFCOMM socket via BlueZ `ProfileManager1` + `ConnectProfile` (performs full SDP UUID lookup).
fn open_via_bluez_profile(addr12: &str, uuid: u128) -> Option<OwnedFd> {
    let conn = Connection::system().ok()?;
    let dev_path = find_bluez_device_path(&conn, addr12)?;
    let uuid_s = uuid_str(uuid);
    let seq = PROFILE_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let obj_path = format!("/com/assistentehawk/BudsProfile{seq}");
    let (tx, rx) = mpsc::channel();
    let handler = BudsProfileHandler { tx: Mutex::new(Some(tx)) };
    conn.object_server().at(obj_path.as_str(), handler).ok()?;

    let mut opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    opts.insert("Role", zbus::zvariant::Value::from("client"));
    opts.insert("RequireAuthentication", zbus::zvariant::Value::from(false));
    let reg = conn.call_method(
        Some("org.bluez"),
        "/org/bluez",
        Some("org.bluez.ProfileManager1"),
        "RegisterProfile",
        &(zbus::zvariant::ObjectPath::try_from(obj_path.as_str()).ok()?, uuid_s.as_str(), opts),
    );
    let fd = if reg.is_ok() {
        let _ = conn.call_method(
            Some("org.bluez"),
            dev_path.as_str(),
            Some("org.bluez.Device1"),
            "ConnectProfile",
            &(uuid_s.as_str(),),
        );
        rx.recv_timeout(Duration::from_secs(6)).ok()
    } else {
        None
    };

    if let Ok(p) = zbus::zvariant::ObjectPath::try_from(obj_path.as_str()) {
        let _ = conn.call_method(Some("org.bluez"), "/org/bluez", Some("org.bluez.ProfileManager1"), "UnregisterProfile", &(p.clone(),));
        let _ = conn.object_server().remove::<BudsProfileHandler, _>(p);
    }
    fd
}

/// Direct Linux kernel `AF_BLUETOOTH` / `BTPROTO_RFCOMM` fallback when `ProfileManager1` rejects.
#[repr(C)]
struct SockaddrRc {
    rc_family: u16,
    rc_bdaddr: [u8; 6],
    rc_channel: u8,
}

fn open_via_raw_rfcomm(addr12: &str, channel: u8) -> Option<OwnedFd> {
    if addr12.len() != 12 {
        return None;
    }
    let mut bd = [0u8; 6];
    for i in 0..6 {
        // BlueZ bdaddr_t is reversed byte order in memory
        bd[5 - i] = u8::from_str_radix(&addr12[i * 2..i * 2 + 2], 16).ok()?;
    }
    const AF_BLUETOOTH: i32 = 31;
    const BTPROTO_RFCOMM: i32 = 3;
    unsafe {
        let sock = libc::socket(AF_BLUETOOTH, libc::SOCK_STREAM, BTPROTO_RFCOMM);
        if sock < 0 {
            return None;
        }
        let sa = SockaddrRc {
            rc_family: AF_BLUETOOTH as u16,
            rc_bdaddr: bd,
            rc_channel: channel,
        };
        let r = libc::connect(sock, &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<SockaddrRc>() as libc::socklen_t);
        if r != 0 {
            libc::close(sock);
            return None;
        }
        Some(OwnedFd::from_raw_fd(sock))
    }
}

pub fn open(id: &str, name: &str) {
    let clean: String = id.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() != 12 {
        return;
    }
    close_socket();
    let gen = {
        let mut s = SESSION.lock().unwrap();
        s.gen += 1;
        s.state = State { name: name.to_string(), status: "connecting", ..State::default() };
        s.gen
    };
    show_window();
    send_state();
    let name = name.to_string();
    std::thread::spawn(move || {
        let (fam, uuids) = guess(&name);
        let mut found: Option<(OwnedFd, Family)> = None;
        for u in uuids {
            if let Some(fd) = open_via_bluez_profile(&clean, u) {
                found = Some((fd, fam.unwrap_or_else(|| family_for_uuid(u))));
                break;
            }
        }
        if found.is_none() {
            if let Some(fd) = open_via_raw_rfcomm(&clean, 1) {
                found = Some((fd, fam.unwrap_or(Family::Modern)));
            }
        }
        let Some((owned, family)) = found else {
            let mut s = SESSION.lock().unwrap();
            if s.gen == gen {
                s.state.status = "error";
                drop(s);
                send_state();
            }
            core::log_launch(&format!("buds: could not open RFCOMM channel to {name}"));
            return;
        };
        let raw_fd = owned.into_raw_fd();
        {
            let mut s = SESSION.lock().unwrap();
            if s.gen != gen {
                unsafe { libc::close(raw_fd); }
                return;
            }
            s.fd = Some(raw_fd);
            s.state.status = "connected";
            s.state.family = Some(family);
            s.state.can_anc = matches!(family, Family::Live | Family::Modern);
            s.state.can_ambient = family != Family::Live;
        }
        send_state();

        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = unsafe { libc::read(raw_fd, chunk.as_mut_ptr() as *mut libc::c_void, chunk.len()) };
            if n <= 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n as usize]);
            for (id, payload) in decode(family, &mut buf) {
                on_message(id, &payload);
            }
        }

        let mut s = SESSION.lock().unwrap();
        if s.gen == gen {
            if s.fd.take() == Some(raw_fd) {
                unsafe { libc::close(raw_fd); }
            }
            if s.state.status == "connected" {
                s.state.status = "closed";
            }
            drop(s);
            send_state();
        } else {
            let _ = unsafe { libc::close(raw_fd) };
        }
    });
}

fn show_window() {
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) {
        let w2 = w.clone();
        let _ = crate::window::on_main(move || {
            let _ = w2.show();
        });
        crate::window::take_focus(&w);
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("buds/buds.html".into()))
        .title("Hawk · Galaxy Buds")
        .inner_size(640.0, 372.0)
        .resizable(false)
        .center()
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .build();
    match built {
        Ok(w) => {
            crate::window::strip_frame(&w, true);
            crate::window::take_focus(&w);
            w.on_window_event(|e| {
                if let tauri::WindowEvent::Destroyed = e {
                    close_socket();
                }
            });
        }
        Err(e) => core::log_launch(&format!("buds window: {e}")),
    }
}

pub fn close() {
    close_socket();
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let w2 = w.clone();
        let _ = crate::window::on_main(move || {
            let _ = w2.close();
        });
    }
}

fn family() -> Option<Family> {
    SESSION.lock().unwrap().state.family
}

fn set_local(f: impl FnOnce(&mut State)) {
    f(&mut SESSION.lock().unwrap().state);
    send_state();
}

pub fn set_noise(mode: u8) {
    let Some(f) = family() else { return };
    let Some(pkt) = noise_frame(f, mode) else { return };
    write(&pkt);
    set_local(|s| s.noise = Some(mode));
}

pub fn set_eq(preset: u8) {
    let Some(f) = family() else { return };
    let preset = preset.min(5);
    write(&eq_frame(f, preset));
    set_local(|s| s.eq = Some(preset));
}

pub fn set_ambient(on: bool) {
    set_noise(if on { 2 } else { 0 });
}
