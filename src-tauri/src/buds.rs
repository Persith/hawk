//! Samsung Galaxy Buds settings (Windows RFCOMM transport; shared protocol in `buds_proto.rs`).

use crate::buds_proto::{
    self, apply_message, decode, eq_frame, family_for_uuid, guess, noise_frame, Family, State,
};
use crate::core::{self, emit};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use windows::core::GUID;
use windows::Win32::Networking::WinSock::{
    closesocket, connect, recv, send, socket, WSAStartup, INVALID_SOCKET, SEND_RECV_FLAGS, SOCKADDR, SOCKET,
    SOCK_STREAM, WSADATA,
};

pub const LABEL: &str = buds_proto::LABEL;

struct Session {
    gen: u64,
    sock: Option<usize>,
    state: State,
}

static SESSION: Mutex<Session> = Mutex::new(Session {
    gen: 0,
    sock: None,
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

#[repr(C, packed(1))]
struct SockaddrBth {
    family: u16,
    addr: u64,
    service: GUID,
    port: u32,
}
const AF_BTH: u16 = 32;
const BTHPROTO_RFCOMM: i32 = 3;

fn wsa() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let mut d = WSADATA::default();
        let _ = WSAStartup(0x0202, &mut d);
    });
}

fn open_socket(addr: u64, service: GUID) -> Option<SOCKET> {
    unsafe {
        let s = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM).ok()?;
        if s == INVALID_SOCKET {
            return None;
        }
        let sa = SockaddrBth { family: AF_BTH, addr, service, port: 0 };
        let r = connect(s, &sa as *const _ as *const SOCKADDR, std::mem::size_of::<SockaddrBth>() as i32);
        if r != 0 {
            let _ = closesocket(s);
            return None;
        }
        Some(s)
    }
}

fn write(bytes: &[u8]) {
    let sock = SESSION.lock().unwrap().sock;
    if let Some(s) = sock {
        unsafe {
            let _ = send(SOCKET(s), bytes, SEND_RECV_FLAGS(0));
        }
    }
}

fn close_socket() {
    let sock = SESSION.lock().unwrap().sock.take();
    if let Some(s) = sock {
        unsafe {
            let _ = closesocket(SOCKET(s));
        }
    }
}

/// Opens the Buds window and connects the RFCOMM channel (`id`: 12 hex digits).
pub fn open(id: &str, name: &str) {
    let Ok(addr) = u64::from_str_radix(id, 16) else { return };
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
        wsa();
        let (fam, uuids) = guess(&name);
        let mut found = None;
        for u in uuids {
            if let Some(sock) = open_socket(addr, GUID::from_u128(u)) {
                found = Some((sock, fam.unwrap_or_else(|| family_for_uuid(u))));
                break;
            }
        }
        let Some((sock, family)) = found else {
            let mut s = SESSION.lock().unwrap();
            if s.gen == gen {
                s.state.status = "error";
                drop(s);
                send_state();
            }
            core::log_launch(&format!("buds: could not open the serial channel to {name}"));
            return;
        };
        {
            let mut s = SESSION.lock().unwrap();
            if s.gen != gen {
                unsafe { let _ = closesocket(sock); }
                return;
            }
            s.sock = Some(sock.0);
            s.state.status = "connected";
            s.state.family = Some(family);
            s.state.can_anc = matches!(family, Family::Live | Family::Modern);
            s.state.can_ambient = family != Family::Live;
        }
        send_state();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = unsafe { recv(sock, &mut chunk, SEND_RECV_FLAGS(0)) };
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
            s.sock = None;
            if s.state.status == "connected" {
                s.state.status = "closed";
            }
            drop(s);
            send_state();
        }
    });
}

fn show_window() {
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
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
            w.on_window_event(|e| if let tauri::WindowEvent::Destroyed = e { close_socket(); });
        }
        Err(e) => core::log_launch(&format!("buds window: {e}")),
    }
}

pub fn close() {
    close_socket();
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let _ = w.close();
    }
}

fn family() -> Option<Family> {
    SESSION.lock().unwrap().state.family
}

fn set_local(f: impl FnOnce(&mut State)) {
    f(&mut SESSION.lock().unwrap().state);
    send_state();
}

/// 0 off, 1 noise cancelling, 2 ambient
pub fn set_noise(mode: u8) {
    let Some(f) = family() else { return };
    let Some(pkt) = noise_frame(f, mode) else { return };
    write(&pkt);
    set_local(|s| s.noise = Some(mode));
}

/// 0 Normal (off), 1..5 presets
pub fn set_eq(preset: u8) {
    let Some(f) = family() else { return };
    let preset = preset.min(5);
    write(&eq_frame(f, preset));
    set_local(|s| s.eq = Some(preset));
}

/// Ambient sound button: on = ambient mode, off = noise control off
pub fn set_ambient(on: bool) {
    set_noise(if on { 2 } else { 0 });
}
