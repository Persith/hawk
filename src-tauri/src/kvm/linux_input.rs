//! Linux KVM input backend coordinator (`#[cfg(target_os = "linux")]`):
//! 1. X11 (`x11rb`: XTest / XFixes / XProto warp & query).
//! 2. Wayland (`ashpd::desktop::remote_desktop` + `ConnectToEIS` via `reis`, with persisted restore token).
//! 3. Opt-in Compatibility Mode (`evdev::uinput::VirtualDevice`, with `pkexec` udev rule installation via stdin).

use crate::kvm::{keycodes, store};
use crate::linux::env::{self, run_pkexec};
use serde_json::{json, Value};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxBackend {
    X11,
    WaylandPortal,
    CompatEvdev,
}

const COMPAT_UDEV_RULE_PATH: &str = "/etc/udev/rules.d/71-hawk-kvm.rules";
const COMPAT_UDEV_RULES: &str = "# Permissões de compatibilidade do Hawk (Compartilhamento de Teclado e Mouse: mouse/teclado em compositors sem portais)\n\
KERNEL==\"uinput\", TAG+=\"uaccess\"\n\
SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_KEYBOARD}==\"1\", TAG+=\"uaccess\"\n\
SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_MOUSE}==\"1\", TAG+=\"uaccess\"\n\
SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_TOUCHPAD}==\"1\", TAG+=\"uaccess\"\n";

/// Selects active backend in priority order:
/// 1) X11 (or XWayland fallback when Wayland portals are absent),
/// 2) Wayland Portals (InputCapture + RemoteDesktop + EIS),
/// 3) Opt-in Compatibility Mode (`evdev + uinput`) when user explicitly toggled it on and devices are accessible.
pub fn active_backend() -> LinuxBackend {
    if store::is_compat_mode() && has_uinput_access() {
        return LinuxBackend::CompatEvdev;
    }
    let e = env::get();
    if env::is_wayland_session() && (e.portal_input_capture || e.portal_remote_desktop) {
        return LinuxBackend::WaylandPortal;
    }
    if std::env::var("DISPLAY").map_or(false, |d| !d.trim().is_empty()) {
        return LinuxBackend::X11;
    }
    if env::is_wayland_session() {
        return LinuxBackend::WaylandPortal;
    }
    LinuxBackend::X11
}

pub fn has_uinput_access() -> bool {
    use std::fs::OpenOptions;
    OpenOptions::new().write(true).open("/dev/uinput").is_ok()
}

pub fn compat_status() -> Value {
    let udev_installed = std::path::Path::new(COMPAT_UDEV_RULE_PATH).exists();
    let uinput_ready = has_uinput_access();
    let backend = match active_backend() {
        LinuxBackend::X11 => "x11",
        LinuxBackend::WaylandPortal => "wayland-portal",
        LinuxBackend::CompatEvdev => "compat-evdev",
    };
    let e = env::get();
    json!({
        "enabled": store::is_compat_mode(),
        "uinputReady": uinput_ready,
        "udevInstalled": udev_installed,
        "backend": backend,
        "session": e.session,
        "desktop": e.desktop,
        "portalInputCapture": e.portal_input_capture,
        "portalRemoteDesktop": e.portal_remote_desktop,
        "portalScreenCast": e.portal_screen_cast,
        "compatAvailable": true,
    })
}

/// Installs `/etc/udev/rules.d/71-hawk-kvm.rules` via `pkexec` streaming fixed rules over `stdin` (no `/tmp`).
pub fn install_compat_udev_rules() -> Result<(), String> {
    let script = format!(
        "install -m 0644 /dev/stdin {COMPAT_UDEV_RULE_PATH} && \
         udevadm control --reload-rules && \
         udevadm trigger --subsystem-match=input --subsystem-match=misc"
    );
    run_pkexec(&script, Some(COMPAT_UDEV_RULES.as_bytes()))
}

/// Removes `/etc/udev/rules.d/71-hawk-kvm.rules` via `pkexec` and reloads udev rules.
pub fn remove_compat_udev_rules() -> Result<(), String> {
    let script = format!(
        "rm -f {COMPAT_UDEV_RULE_PATH} && \
         udevadm control --reload && \
         udevadm trigger --subsystem-match=input --subsystem-match=misc"
    );
    run_pkexec(&script, None)
}

// ============================================================================
// Persistent X11 Injection Connection (XTest / WarpPointer / QueryPointer)
// ============================================================================

struct X11Conn {
    conn: x11rb::rust_connection::RustConnection,
    root: u32,
}

static X11_INJ_LOCK: OnceLock<Mutex<Option<X11Conn>>> = OnceLock::new();

fn with_x11<R>(f: impl FnOnce(&x11rb::rust_connection::RustConnection, u32) -> Option<R>) -> Option<R> {
    use x11rb::connection::Connection as _;
    let cell = X11_INJ_LOCK.get_or_init(|| Mutex::new(None));
    let mut g = cell.lock().unwrap();
    if g.is_none() {
        if let Ok((conn, screen_num)) = x11rb::rust_connection::RustConnection::connect(None) {
            let root = conn.setup().roots[screen_num].root;
            *g = Some(X11Conn { conn, root });
        }
    }
    let res = g.as_ref().and_then(|c| f(&c.conn, c.root));
    if res.is_none() {
        *g = None;
    }
    res
}

pub fn x11_query_pointer() -> Option<(i32, i32, u16)> {
    use x11rb::protocol::xproto::ConnectionExt as _;
    with_x11(|conn, root| {
        let rep = conn.query_pointer(root).ok()?.reply().ok()?;
        Some((rep.root_x as i32, rep.root_y as i32, rep.mask.into()))
    })
}

pub fn x11_warp_pointer(x: i32, y: i32) {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::ConnectionExt as _;
    with_x11(|conn, root| {
        let _ = conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, x as i16, y as i16);
        let _ = conn.flush();
        Some(())
    });
}

fn x11_button_code(button: &str) -> Option<u8> {
    match button {
        "left" => Some(1),
        "middle" => Some(2),
        "right" => Some(3),
        "x1" => Some(8),
        "x2" => Some(9),
        _ => None,
    }
}

pub fn x11_mouse_button(button: &str, down: bool) {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xtest::ConnectionExt as _;
    let Some(detail) = x11_button_code(button) else { return };
    let ev_type = if down {
        x11rb::protocol::xproto::BUTTON_PRESS_EVENT
    } else {
        x11rb::protocol::xproto::BUTTON_RELEASE_EVENT
    };
    with_x11(|conn, _root| {
        let _ = conn.xtest_fake_input(ev_type, detail, x11rb::CURRENT_TIME, x11rb::NONE, 0, 0, 0);
        let _ = conn.flush();
        Some(())
    });
}

pub fn x11_mouse_wheel(delta: i32, horizontal: bool) {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xtest::ConnectionExt as _;
    let det = match (horizontal, delta > 0) {
        (false, true) => 4u8,  // scroll up
        (false, false) => 5u8, // scroll down
        (true, true) => 7u8,   // scroll right
        (true, false) => 6u8,  // scroll left
    };
    let steps = (delta.abs() / 120).clamp(1, 5);
    with_x11(|conn, _root| {
        for _ in 0..steps {
            let _ = conn.xtest_fake_input(
                x11rb::protocol::xproto::BUTTON_PRESS_EVENT,
                det,
                x11rb::CURRENT_TIME,
                x11rb::NONE,
                0,
                0,
                0,
            );
            let _ = conn.xtest_fake_input(
                x11rb::protocol::xproto::BUTTON_RELEASE_EVENT,
                det,
                x11rb::CURRENT_TIME,
                x11rb::NONE,
                0,
                0,
                0,
            );
        }
        let _ = conn.flush();
        Some(())
    });
}

pub fn x11_key(vk: u16, scan: u16, down: bool, extended: bool) {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xtest::ConnectionExt as _;
    let Some(ev) = keycodes::scancode_to_evdev(scan, extended, vk) else { return };
    let Some(kc) = keycodes::evdev_to_x11_keycode(ev) else { return };
    let ev_type = if down {
        x11rb::protocol::xproto::KEY_PRESS_EVENT
    } else {
        x11rb::protocol::xproto::KEY_RELEASE_EVENT
    };
    with_x11(|conn, _root| {
        let _ = conn.xtest_fake_input(ev_type, kc, x11rb::CURRENT_TIME, x11rb::NONE, 0, 0, 0);
        let _ = conn.flush();
        Some(())
    });
}

// ============================================================================
// Wayland RemoteDesktop Portal + EIS (`reis`) Sender
// ============================================================================

enum EisCmd {
    MoveRel(i32, i32),
    MoveAbs(f32, f32),
    Button(u32, bool),
    Scroll(i32, bool),
    Key(u32, bool),
    Shutdown,
}

static EIS_TX: OnceLock<Mutex<Option<mpsc::Sender<EisCmd>>>> = OnceLock::new();
static EIS_ACTIVE: AtomicBool = AtomicBool::new(false);
static EIS_HAS_ABS: AtomicBool = AtomicBool::new(false);
static EIS_STARTING: AtomicBool = AtomicBool::new(false);

fn eis_tx_mutex() -> &'static Mutex<Option<mpsc::Sender<EisCmd>>> {
    EIS_TX.get_or_init(|| Mutex::new(None))
}

pub fn ensure_wayland_remote_desktop() {
    if EIS_ACTIVE.load(Ordering::Relaxed) || EIS_STARTING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let (tx, rx) = mpsc::channel::<EisCmd>();
        *eis_tx_mutex().lock().unwrap() = Some(tx);
        let res = run_wayland_eis_sender(rx);
        EIS_ACTIVE.store(false, Ordering::SeqCst);
        EIS_HAS_ABS.store(false, Ordering::SeqCst);
        EIS_STARTING.store(false, Ordering::SeqCst);
        *eis_tx_mutex().lock().unwrap() = None;
        if let Err(e) = res {
            crate::kvm::diag_log(&format!("wayland RemoteDesktop EIS stopped: {e}"));
        }
    });
}

pub fn stop_wayland_remote_desktop() {
    if let Some(tx) = eis_tx_mutex().lock().unwrap().take() {
        let _ = tx.send(EisCmd::Shutdown);
    }
    EIS_ACTIVE.store(false, Ordering::SeqCst);
}

fn send_eis(cmd: EisCmd) -> bool {
    if let Some(tx) = eis_tx_mutex().lock().unwrap().as_ref() {
        return tx.send(cmd).is_ok();
    }
    false
}

fn run_wayland_eis_sender(rx: mpsc::Receiver<EisCmd>) -> Result<(), String> {
    use ashpd::desktop::remote_desktop::{DeviceType, RemoteDesktop};
    use ashpd::desktop::PersistMode;
    use ashpd::WindowIdentifier;
    use futures_util::StreamExt;
    use reis::ei;
    use reis::ei::handshake::ContextType;
    use reis::event::{DeviceCapability, EiEvent};

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio init: {e}"))?;

    rt.block_on(async move {
        let proxy = RemoteDesktop::new().await.map_err(|e| format!("RemoteDesktop portal: {e}"))?;
        let session = proxy
            .create_session()
            .await
            .map_err(|e| format!("create_session: {e}"))?;
        let restore = store::wayland_remote_token();
        proxy
            .select_devices(
                &session,
                DeviceType::Keyboard | DeviceType::Pointer,
                restore.as_deref(),
                PersistMode::ExplicitlyRevoked,
            )
            .await
            .map_err(|e| format!("select_devices: {e}"))?;
        let resp = proxy
            .start(&session, &WindowIdentifier::default())
            .await
            .map_err(|e| format!("start: {e}"))?
            .response()
            .map_err(|e| format!("start response: {e}"))?;
        if let Some(tok) = resp.restore_token() {
            store::set_wayland_remote_token(Some(tok));
        }

        let fd = proxy
            .connect_to_eis(&session)
            .await
            .map_err(|e| format!("connect_to_eis: {e}"))?;
        let stream = UnixStream::from(fd);
        let context = ei::Context::new(stream).map_err(|e| format!("ei context: {e}"))?;
        let (connection, mut events) = context
            .handshake_tokio("hawk-kvm", ContextType::Sender)
            .await
            .map_err(|e| format!("ei handshake: {e}"))?;

        let mut emulating_seq: u32 = 1;
        let mut ptr_rel: Option<(reis::event::Device, ei::Pointer)> = None;
        let mut ptr_abs: Option<(reis::event::Device, ei::PointerAbsolute)> = None;
        let mut btn_dev: Option<(reis::event::Device, ei::Button)> = None;
        let mut scroll_dev: Option<(reis::event::Device, ei::Scroll)> = None;
        let mut kbd_dev: Option<(reis::event::Device, ei::Keyboard)> = None;
        let started_at = Instant::now();

        EIS_ACTIVE.store(true, Ordering::SeqCst);
        loop {
            while let Ok(Some(Ok(ev))) = tokio::time::timeout(Duration::from_millis(1), events.next()).await {
                match ev {
                    EiEvent::SeatAdded(evt) => {
                        evt.seat.bind_capabilities(
                            DeviceCapability::Pointer
                                | DeviceCapability::PointerAbsolute
                                | DeviceCapability::Keyboard
                                | DeviceCapability::Button
                                | DeviceCapability::Scroll,
                        );
                        let _ = connection.flush();
                    }
                    EiEvent::DeviceAdded(evt) => {
                        let d = evt.device;
                        if let Some(p) = d.interface::<ei::Pointer>() {
                            ptr_rel = Some((d.clone(), p));
                        }
                        if let Some(pa) = d.interface::<ei::PointerAbsolute>() {
                            EIS_HAS_ABS.store(true, Ordering::SeqCst);
                            ptr_abs = Some((d.clone(), pa));
                        }
                        if let Some(b) = d.interface::<ei::Button>() {
                            btn_dev = Some((d.clone(), b));
                        }
                        if let Some(s) = d.interface::<ei::Scroll>() {
                            scroll_dev = Some((d.clone(), s));
                        }
                        if let Some(k) = d.interface::<ei::Keyboard>() {
                            kbd_dev = Some((d.clone(), k));
                        }
                    }
                    EiEvent::DeviceResumed(evt) => {
                        evt.device.device().start_emulating(connection.serial(), emulating_seq);
                        emulating_seq = emulating_seq.wrapping_add(1);
                        let _ = connection.flush();
                    }
                    EiEvent::Disconnected(_) => return Ok(()),
                    _ => {}
                }
            }

            let mut did_work = false;
            while let Ok(cmd) = rx.try_recv() {
                did_work = true;
                let ts = started_at.elapsed().as_micros() as u64;
                let serial = connection.serial();
                match cmd {
                    EisCmd::MoveRel(dx, dy) => {
                        if let Some((ref d, ref p)) = ptr_rel {
                            p.motion_relative(dx as f32, dy as f32);
                            d.device().frame(serial, ts);
                        }
                    }
                    EisCmd::MoveAbs(ax, ay) => {
                        if let Some((ref d, ref pa)) = ptr_abs {
                            pa.motion_absolute(ax, ay);
                            d.device().frame(serial, ts);
                        }
                    }
                    EisCmd::Button(code, down) => {
                        if let Some((ref d, ref b)) = btn_dev {
                            let st = if down {
                                ei::button::ButtonState::Press
                            } else {
                                ei::button::ButtonState::Released
                            };
                            b.button(code, st);
                            d.device().frame(serial, ts);
                        }
                    }
                    EisCmd::Scroll(delta, horizontal) => {
                        if let Some((ref d, ref s)) = scroll_dev {
                            let step = if delta > 0 { -120 } else { 120 };
                            if horizontal {
                                s.scroll_discrete(-step, 0);
                            } else {
                                s.scroll_discrete(0, step);
                            }
                            d.device().frame(serial, ts);
                        }
                    }
                    EisCmd::Key(ev_code, down) => {
                        if let Some((ref d, ref k)) = kbd_dev {
                            let st = if down {
                                ei::keyboard::KeyState::Press
                            } else {
                                ei::keyboard::KeyState::Released
                            };
                            k.key(ev_code, st);
                            d.device().frame(serial, ts);
                        }
                    }
                    EisCmd::Shutdown => {
                        let _ = session.close().await;
                        return Ok(());
                    }
                }
            }
            if did_work {
                let _ = connection.flush();
            } else {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        }
    })
}

// ============================================================================
// Opt-in Compatibility Mode (`evdev::uinput::VirtualDevice`)
// ============================================================================

static UINPUT_DEV: OnceLock<Mutex<Option<evdev::uinput::VirtualDevice>>> = OnceLock::new();

pub fn close_uinput() {
    if let Some(cell) = UINPUT_DEV.get() {
        *cell.lock().unwrap() = None;
    }
}

fn with_uinput<F: FnOnce(&mut evdev::uinput::VirtualDevice)>(f: F) -> bool {
    let cell = UINPUT_DEV.get_or_init(|| Mutex::new(None));
    let mut g = cell.lock().unwrap();
    if g.is_none() {
        *g = create_virtual_device().ok();
    }
    if let Some(ref mut dev) = *g {
        f(dev);
        true
    } else {
        false
    }
}

fn create_virtual_device() -> Result<evdev::uinput::VirtualDevice, String> {
    use evdev::{uinput::VirtualDevice, AttributeSet, KeyCode, RelativeAxisCode};

    let mut keys = AttributeSet::<KeyCode>::new();
    for k in keycodes::KEY_TABLE {
        keys.insert(KeyCode(k.evdev));
    }
    for btn in [0x110u16, 0x111, 0x112, 0x113, 0x114] {
        keys.insert(KeyCode(btn));
    }
    let mut axes = AttributeSet::<RelativeAxisCode>::new();
    axes.insert(RelativeAxisCode::REL_X);
    axes.insert(RelativeAxisCode::REL_Y);
    axes.insert(RelativeAxisCode::REL_WHEEL);
    axes.insert(RelativeAxisCode::REL_HWHEEL);

    VirtualDevice::builder()
        .map_err(|e| format!("uinput open: {e}"))?
        .name("Hawk KVM Virtual Input")
        .with_keys(&keys)
        .map_err(|e| format!("uinput keys: {e}"))?
        .with_relative_axes(&axes)
        .map_err(|e| format!("uinput axes: {e}"))?
        .build()
        .map_err(|e| format!("uinput build: {e}"))
}

fn evdev_button_code(button: &str) -> Option<u16> {
    match button {
        "left" => Some(0x110),   // BTN_LEFT
        "right" => Some(0x111),  // BTN_RIGHT
        "middle" => Some(0x112), // BTN_MIDDLE
        "x1" => Some(0x113),     // BTN_SIDE
        "x2" => Some(0x114),     // BTN_EXTRA
        _ => None,
    }
}

// ============================================================================
// Unified Platform Injection Entrypoints for `kvm/inject.rs`
// ============================================================================

pub fn get_cursor_pos() -> Option<(i32, i32)> {
    x11_query_pointer().map(|(x, y, _)| (x, y))
}

pub fn set_cursor_pos(x: i32, y: i32) {
    match active_backend() {
        LinuxBackend::X11 => x11_warp_pointer(x, y),
        LinuxBackend::WaylandPortal => {
            if EIS_HAS_ABS.load(Ordering::Relaxed) {
                send_eis(EisCmd::MoveAbs(x as f32, y as f32));
            }
        }
        LinuxBackend::CompatEvdev => {
            if std::env::var("DISPLAY").map_or(false, |d| !d.is_empty()) {
                x11_warp_pointer(x, y);
            }
        }
    }
}

pub fn inject_rel_move(dx: i32, dy: i32) {
    match active_backend() {
        LinuxBackend::X11 => {
            // Handled via warp_pointer in inject.rs
        }
        LinuxBackend::WaylandPortal => {
            ensure_wayland_remote_desktop();
            send_eis(EisCmd::MoveRel(dx, dy));
        }
        LinuxBackend::CompatEvdev => {
            use evdev::{EventType, InputEvent, RelativeAxisCode};
            with_uinput(|dev| {
                let evs = [
                    InputEvent::new_now(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, dx),
                    InputEvent::new_now(EventType::RELATIVE.0, RelativeAxisCode::REL_Y.0, dy),
                ];
                let _ = dev.emit(&evs);
            });
        }
    }
}

pub fn uses_relative_move_backend() -> bool {
    matches!(active_backend(), LinuxBackend::WaylandPortal | LinuxBackend::CompatEvdev)
}

pub fn inject_mouse_button(button: &str, down: bool) {
    match active_backend() {
        LinuxBackend::X11 => x11_mouse_button(button, down),
        LinuxBackend::WaylandPortal => {
            ensure_wayland_remote_desktop();
            if let Some(code) = evdev_button_code(button) {
                send_eis(EisCmd::Button(code as u32, down));
            }
        }
        LinuxBackend::CompatEvdev => {
            if let Some(code) = evdev_button_code(button) {
                with_uinput(|dev| {
                    let ev = evdev::InputEvent::new_now(
                        evdev::EventType::KEY.0,
                        code,
                        if down { 1 } else { 0 },
                    );
                    let _ = dev.emit(&[ev]);
                });
            }
        }
    }
}

pub fn inject_mouse_wheel(delta: i32, horizontal: bool) {
    match active_backend() {
        LinuxBackend::X11 => x11_mouse_wheel(delta, horizontal),
        LinuxBackend::WaylandPortal => {
            ensure_wayland_remote_desktop();
            send_eis(EisCmd::Scroll(delta, horizontal));
        }
        LinuxBackend::CompatEvdev => {
            use evdev::{EventType, InputEvent, RelativeAxisCode};
            let axis = if horizontal {
                RelativeAxisCode::REL_HWHEEL.0
            } else {
                RelativeAxisCode::REL_WHEEL.0
            };
            let ticks = (delta / 120).clamp(-5, 5);
            let val = if ticks == 0 { if delta > 0 { 1 } else { -1 } } else { ticks };
            with_uinput(|dev| {
                let ev = InputEvent::new_now(EventType::RELATIVE.0, axis, val);
                let _ = dev.emit(&[ev]);
            });
        }
    }
}

pub fn inject_key(vk: u16, scan: u16, down: bool, extended: bool) {
    match active_backend() {
        LinuxBackend::X11 => x11_key(vk, scan, down, extended),
        LinuxBackend::WaylandPortal => {
            ensure_wayland_remote_desktop();
            if let Some(ev) = keycodes::scancode_to_evdev(scan, extended, vk) {
                send_eis(EisCmd::Key(ev as u32, down));
            }
        }
        LinuxBackend::CompatEvdev => {
            if let Some(ev) = keycodes::scancode_to_evdev(scan, extended, vk) {
                with_uinput(|dev| {
                    let evt = evdev::InputEvent::new_now(
                        evdev::EventType::KEY.0,
                        ev,
                        if down { 1 } else { 0 },
                    );
                    let _ = dev.emit(&[evt]);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wslg_x11_xinput2_and_xtest_cursor_round_trip() {
        let display_set = std::env::var("DISPLAY").map_or(false, |d| !d.trim().is_empty());
        if !display_set {
            eprintln!("DISPLAY is not set; skipping live X11 test.");
            return;
        }
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xinput::ConnectionExt as _;
        use x11rb::protocol::xtest::ConnectionExt as _;

        let (conn, screen_num) = x11rb::rust_connection::RustConnection::connect(None)
            .expect("connect to X11 DISPLAY");
        let xi_ver = conn
            .xinput_xi_query_version(2, 0)
            .expect("send XIQueryVersion")
            .reply()
            .expect("XIQueryVersion reply");
        assert!(xi_ver.major_version >= 2, "expected XInput2 >= 2.0");

        let xtest_ver = conn
            .xtest_get_version(2, 2)
            .expect("send XTestGetVersion")
            .reply()
            .expect("XTestGetVersion reply");
        assert!(
            (xtest_ver.major_version, xtest_ver.minor_version) >= (2, 1),
            "expected XTest >= 2.1"
        );

        let screen = &conn.setup().roots[screen_num];
        let max_x = (screen.width_in_pixels as i32).saturating_sub(2).max(1);
        let max_y = (screen.height_in_pixels as i32).saturating_sub(2).max(1);

        let (orig_x, orig_y, _) = x11_query_pointer().expect("initial QueryPointer");
        let target_x = if orig_x + 40 < max_x { orig_x + 40 } else { (orig_x - 40).max(1) };
        let target_y = if orig_y + 25 < max_y { orig_y + 25 } else { (orig_y - 25).max(1) };

        // Test XTest MotionNotify + WarpPointer (note: under WSLg rootless XWayland, Weston may
        // keep pointer anchored to the Windows host when no X11 window holds focus/grab).
        conn.xtest_fake_input(
            x11rb::protocol::xproto::MOTION_NOTIFY_EVENT,
            0,
            x11rb::CURRENT_TIME,
            screen.root,
            target_x as i16,
            target_y as i16,
            0,
        )
        .expect("xtest_fake_input motion");
        conn.flush().expect("flush xtest");
        std::thread::sleep(Duration::from_millis(30));

        let after_xtest = x11_query_pointer().expect("after XTest QueryPointer");
        if after_xtest.0 == orig_x && after_xtest.1 == orig_y {
            x11_warp_pointer(target_x, target_y);
            std::thread::sleep(Duration::from_millis(30));
        }
        let (after_x, after_y, _) = x11_query_pointer().expect("after QueryPointer");
        x11_warp_pointer(orig_x, orig_y);

        let moved = (after_x - target_x).abs() <= 2 && (after_y - target_y).abs() <= 2;
        let is_xwayland = std::env::var("WAYLAND_DISPLAY").map_or(false, |v| !v.is_empty());
        if moved {
            eprintln!(
                "WSLg/X11 cursor moved OK: ({orig_x},{orig_y}) -> ({after_x},{after_y}), restored"
            );
        } else if is_xwayland {
            eprintln!(
                "WSLg XWayland detected (XI={}.{}, XTest={}.{} ok, QueryPointer=({orig_x},{orig_y})), rootless compositor ignores global pointer warp without X11 window focus (expected under XWayland)",
                xi_ver.major_version,
                xi_ver.minor_version,
                xtest_ver.major_version,
                xtest_ver.minor_version
            );
        } else {
            panic!(
                "cursor did not reach target via XTest/WarpPointer on X11: expected ({target_x}, {target_y}), got ({after_x}, {after_y})"
            );
        }
    }
}
