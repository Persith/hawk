//! Linux media session reader (MPRIS2 over D-Bus) and per-app volume control (PulseAudio / PipeWire).
//! Preserves the Windows `media.rs` cadence and `media` event schema:
//!   - every 500 ms (or sooner on `PropertiesChanged`): cheap signature check
//!   - every 5 s: forced metadata refresh
//!   - every 1 s: app volume refresh (`sink-input` in PulseAudio/PipeWire, MPRIS `Volume` fallback)
//!   - `art` (cover data: URL) sent only when the track changes.

use crate::json::{base64, Obj};
use crate::linux::pulse::PulseClient;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedValue, Value as ZValue};

const MAX_ART_BYTES: usize = 8_000_000;
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MprisCandidate {
    pub bus_name: String,
    pub playing: bool,
    pub paused: bool,
    pub last_playing_seq: u64,
    pub last_active_seq: u64,
}

/// Picks the active player: `Playing` with highest `last_playing_seq`; if none playing, most recently active.
pub fn choose_player(candidates: &[MprisCandidate]) -> Option<&MprisCandidate> {
    candidates.iter().max_by_key(|c| {
        (
            c.playing,
            if c.playing { c.last_playing_seq } else { 0 },
            c.paused,
            c.last_active_seq,
        )
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn detect_image_mime(bytes: &[u8], hint: Option<&str>) -> &'static str {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return "image/png";
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    if bytes.starts_with(b"GIF8") {
        return "image/gif";
    }
    if let Some(h) = hint {
        let low = h.to_ascii_lowercase();
        if low.contains("jpeg") || low.ends_with(".jpg") || low.ends_with(".jpeg") {
            return "image/jpeg";
        }
        if low.contains("webp") || low.ends_with(".webp") {
            return "image/webp";
        }
        if low.contains("gif") || low.ends_with(".gif") {
            return "image/gif";
        }
    }
    "image/png"
}

/// Converts `mpris:artUrl` (`file://`, `http(s)://`, or `data:`) into an inline `data:` URL.
pub fn art_url_to_data_url(url: &str) -> Option<String> {
    let clean = url.trim();
    if clean.is_empty() {
        return None;
    }
    if clean.starts_with("data:image/") {
        return Some(clean.to_string());
    }
    if let Some(raw_path) = clean.strip_prefix("file://") {
        // Strip optional localhost host prefix `file://localhost/...`
        let p = raw_path.strip_prefix("localhost").unwrap_or(raw_path);
        let decoded = percent_decode(p);
        let meta = std::fs::metadata(&decoded).ok()?;
        if meta.len() == 0 || meta.len() as usize > MAX_ART_BYTES {
            return None;
        }
        let bytes = std::fs::read(&decoded).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_ART_BYTES {
            return None;
        }
        let mime = detect_image_mime(&bytes, Some(&decoded));
        return Some(format!("data:{mime};base64,{}", base64(&bytes)));
    }
    if clean.starts_with("http://") || clean.starts_with("https://") {
        let (ct, bytes) = tauri::async_runtime::block_on(async {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .ok()?;
            let resp = client.get(clean).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let ct = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            let bytes = resp.bytes().await.ok()?;
            Some((ct, bytes))
        })?;
        if bytes.is_empty() || bytes.len() > MAX_ART_BYTES {
            return None;
        }
        let mime = detect_image_mime(&bytes, ct.as_deref());
        return Some(format!("data:{mime};base64,{}", base64(&bytes)));
    }
    None
}

#[derive(Default)]
struct TrackedPlayer {
    was_playing: bool,
    last_playing_seq: u64,
    last_active_seq: u64,
}

#[derive(Clone, Default)]
struct MprisSnapshot {
    bus_name: String,
    app: String,
    desktop_entry: String,
    pid: Option<u32>,
    playing: bool,
    title: String,
    artist: String,
    duration: f64,
    position: f64,
    can_seek: bool,
    art_url: String,
    track_id: Option<String>,
    mpris_volume: Option<f64>,
}

fn get_prop(conn: &Connection, dest: &str, iface: &str, prop: &str) -> Option<OwnedValue> {
    let reply = conn
        .call_method(Some(dest), MPRIS_PATH, Some(PROPS_IFACE), "Get", &(iface, prop))
        .ok()?;
    reply.body().deserialize::<OwnedValue>().ok()
}

fn get_all_props(conn: &Connection, dest: &str, iface: &str) -> HashMap<String, OwnedValue> {
    conn.call_method(Some(dest), MPRIS_PATH, Some(PROPS_IFACE), "GetAll", &(iface,))
        .ok()
        .and_then(|r| r.body().deserialize::<HashMap<String, OwnedValue>>().ok())
        .unwrap_or_default()
}

fn unwrap_variant<'a>(mut v: &'a ZValue<'a>) -> &'a ZValue<'a> {
    while let ZValue::Value(inner) = v {
        v = inner;
    }
    v
}

fn val_str(v: &ZValue<'_>) -> Option<String> {
    match unwrap_variant(v) {
        ZValue::Str(s) => Some(s.as_str().to_string()),
        ZValue::ObjectPath(p) => Some(p.as_str().to_string()),
        _ => None,
    }
}

fn val_i64(v: &ZValue<'_>) -> Option<i64> {
    match unwrap_variant(v) {
        ZValue::I64(n) => Some(*n),
        ZValue::U64(n) => i64::try_from(*n).ok(),
        ZValue::I32(n) => Some(*n as i64),
        ZValue::U32(n) => Some(*n as i64),
        ZValue::F64(n) => Some(*n as i64),
        _ => None,
    }
}

fn val_f64(v: &ZValue<'_>) -> Option<f64> {
    match unwrap_variant(v) {
        ZValue::F64(n) => Some(*n),
        ZValue::I64(n) => Some(*n as f64),
        ZValue::U64(n) => Some(*n as f64),
        _ => None,
    }
}

fn val_bool(v: &ZValue<'_>) -> Option<bool> {
    match unwrap_variant(v) {
        ZValue::Bool(b) => Some(*b),
        _ => None,
    }
}

fn val_str_array(v: &ZValue<'_>) -> Vec<String> {
    let v = unwrap_variant(v);
    if let ZValue::Array(arr) = v {
        return arr
            .iter()
            .filter_map(|item| val_str(item))
            .filter(|s| !s.trim().is_empty())
            .collect();
    }
    val_str(v).into_iter().filter(|s| !s.trim().is_empty()).collect()
}

fn list_mpris_names(conn: &Connection) -> Vec<String> {
    let Ok(reply) = conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "ListNames",
        &(),
    ) else {
        return Vec::new();
    };
    let names: Vec<String> = reply.body().deserialize().unwrap_or_default();
    names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .collect()
}

fn bus_pid(conn: &Connection, bus_name: &str) -> Option<u32> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixProcessID",
            &(bus_name,),
        )
        .ok()?;
    reply.body().deserialize::<u32>().ok()
}

fn read_snapshot(conn: &Connection, bus_name: &str) -> MprisSnapshot {
    let root = get_all_props(conn, bus_name, MPRIS_ROOT_IFACE);
    let player = get_all_props(conn, bus_name, MPRIS_PLAYER_IFACE);

    let fallback_app = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus_name)
        .split('.')
        .next()
        .unwrap_or("Media")
        .to_string();
    let app = root
        .get("Identity")
        .and_then(|v| val_str(v))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_app);
    let desktop_entry = root
        .get("DesktopEntry")
        .and_then(|v| val_str(v))
        .unwrap_or_default();

    let status = player
        .get("PlaybackStatus")
        .and_then(|v| val_str(v))
        .unwrap_or_default();
    let playing = status == "Playing";
    let can_seek = player.get("CanSeek").and_then(|v| val_bool(v)).unwrap_or(false);
    let mpris_volume = player.get("Volume").and_then(|v| val_f64(v)).map(|v| v.clamp(0.0, 1.0));
    let pos_us = get_prop(conn, bus_name, MPRIS_PLAYER_IFACE, "Position")
        .and_then(|v| val_i64(&v))
        .or_else(|| player.get("Position").and_then(|v| val_i64(v)))
        .unwrap_or(0);

    let mut title = String::new();
    let mut artist = String::new();
    let mut len_us: i64 = 0;
    let mut art_url = String::new();
    let mut track_id = None;

    if let Some(meta_val) = player.get("Metadata") {
        if let ZValue::Dict(dict) = unwrap_variant(&**meta_val) {
            for (k, v) in dict.iter() {
                let Some(key) = val_str(k) else { continue };
                match key.as_str() {
                    "xesam:title" => title = val_str(v).unwrap_or_default(),
                    "xesam:artist" => artist = val_str_array(v).join(", "),
                    "mpris:length" => len_us = val_i64(v).unwrap_or(0),
                    "mpris:artUrl" => art_url = val_str(v).unwrap_or_default(),
                    "mpris:trackid" => track_id = val_str(v),
                    _ => {}
                }
            }
        }
    }

    MprisSnapshot {
        bus_name: bus_name.to_string(),
        app,
        desktop_entry,
        pid: bus_pid(conn, bus_name),
        playing,
        title,
        artist,
        duration: (len_us.max(0) as f64) / 1e6,
        position: (pos_us.max(0) as f64) / 1e6,
        can_seek,
        art_url,
        track_id,
        mpris_volume,
    }
}

fn select_active_bus(
    conn: &Connection,
    tracked: &mut HashMap<String, TrackedPlayer>,
    seq: &mut u64,
) -> Option<(String, bool, bool)> {
    let names = list_mpris_names(conn);
    tracked.retain(|k, _| names.contains(k));
    if names.is_empty() {
        return None;
    }
    let mut candidates = Vec::with_capacity(names.len());
    for name in &names {
        let st = get_prop(conn, name, MPRIS_PLAYER_IFACE, "PlaybackStatus")
            .and_then(|v| val_str(&v))
            .unwrap_or_default();
        let playing = st == "Playing";
        let paused = st == "Paused";
        let entry = tracked.entry(name.clone()).or_insert_with(|| {
            *seq += 1;
            TrackedPlayer {
                was_playing: playing,
                last_playing_seq: if playing { *seq } else { 0 },
                last_active_seq: *seq,
            }
        });
        if playing && !entry.was_playing {
            *seq += 1;
            entry.last_playing_seq = *seq;
            entry.last_active_seq = *seq;
        }
        entry.was_playing = playing;
        candidates.push(MprisCandidate {
            bus_name: name.clone(),
            playing,
            paused,
            last_playing_seq: entry.last_playing_seq,
            last_active_seq: entry.last_active_seq,
        });
    }
    choose_player(&candidates).map(|c| (c.bus_name.clone(), c.playing, c.paused))
}

static SIGNAL_DIRTY: AtomicBool = AtomicBool::new(false);
static WATCHER_ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();

fn ensure_signal_watcher() {
    WATCHER_ONCE.get_or_init(|| {
        std::thread::spawn(move || {
            let Ok(conn) = Connection::session() else { return };
            let rule = "type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path='/org/mpris/MediaPlayer2'";
            let _ = conn.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "AddMatch",
                &(rule,),
            );
            let iter = zbus::blocking::MessageIterator::from(&conn);
            for msg in iter {
                let Ok(m) = msg else { break };
                if m.header().member().map(|s| s.as_str()) == Some("PropertiesChanged") {
                    SIGNAL_DIRTY.store(true, Ordering::Relaxed);
                }
            }
        });
    });
}

fn app_hints(snap: &MprisSnapshot) -> Vec<String> {
    let mut h = Vec::new();
    if !snap.desktop_entry.is_empty() {
        h.push(snap.desktop_entry.clone());
    }
    if !snap.app.is_empty() {
        h.push(snap.app.clone());
    }
    if let Some(tail) = snap.bus_name.strip_prefix("org.mpris.MediaPlayer2.") {
        if let Some(first) = tail.split('.').next() {
            h.push(first.to_string());
        }
    }
    h
}

fn read_volume(pulse: &mut Option<PulseClient>, snap: &MprisSnapshot) -> Option<f64> {
    if pulse.is_none() || !pulse.as_ref().unwrap().is_ready() {
        *pulse = PulseClient::connect();
    }
    let hints = app_hints(snap);
    let refs: Vec<&str> = hints.iter().map(String::as_str).collect();
    if let Some(p) = pulse.as_mut() {
        if let Some(v) = p.get_app_volume(snap.pid, &refs) {
            return Some(((v as f64) * 1000.0).round() / 1000.0);
        }
    }
    snap.mpris_volume.map(|v| (v * 1000.0).round() / 1000.0)
}

fn set_volume(conn: &Connection, pulse: &mut Option<PulseClient>, snap: &MprisSnapshot, v: f64) {
    if pulse.is_none() || !pulse.as_ref().unwrap().is_ready() {
        *pulse = PulseClient::connect();
    }
    let clamped = v.clamp(0.0, 1.0);
    let hints = app_hints(snap);
    let refs: Vec<&str> = hints.iter().map(String::as_str).collect();
    if let Some(p) = pulse.as_mut() {
        if p.set_app_volume(snap.pid, &refs, clamped as f32) {
            return;
        }
    }
    let _ = conn.call_method(
        Some(snap.bus_name.as_str()),
        MPRIS_PATH,
        Some(PROPS_IFACE),
        "Set",
        &(MPRIS_PLAYER_IFACE, "Volume", ZValue::F64(clamped)),
    );
}

fn command(conn: &Connection, line: &str, snap: Option<&MprisSnapshot>, pulse: &mut Option<PulseClient>) {
    let Some(snap) = snap else { return };
    let mut parts = line.trim().split_whitespace();
    let cmd = parts.next().unwrap_or("");
    let arg = parts.next().and_then(|v| v.parse::<f64>().ok());
    let dest = snap.bus_name.as_str();
    match cmd {
        "toggle" => {
            let _ = conn.call_method(Some(dest), MPRIS_PATH, Some(MPRIS_PLAYER_IFACE), "PlayPause", &());
        }
        "next" => {
            let _ = conn.call_method(Some(dest), MPRIS_PATH, Some(MPRIS_PLAYER_IFACE), "Next", &());
        }
        "prev" => {
            let _ = conn.call_method(Some(dest), MPRIS_PATH, Some(MPRIS_PLAYER_IFACE), "Previous", &());
        }
        "seek" => {
            if let Some(sec) = arg.filter(|v| *v >= 0.0) {
                let target_us = (sec * 1e6).round() as i64;
                if let Some(tid) = snap.track_id.as_deref().and_then(|s| ObjectPath::try_from(s).ok()) {
                    let _ = conn.call_method(
                        Some(dest),
                        MPRIS_PATH,
                        Some(MPRIS_PLAYER_IFACE),
                        "SetPosition",
                        &(tid, target_us),
                    );
                } else {
                    let delta_us = target_us - (snap.position * 1e6).round() as i64;
                    let _ = conn.call_method(Some(dest), MPRIS_PATH, Some(MPRIS_PLAYER_IFACE), "Seek", &(delta_us,));
                }
            }
        }
        "volume" => {
            if let Some(v) = arg {
                set_volume(conn, pulse, snap, v);
            }
        }
        "volstep" => {
            if let Some(d) = arg {
                if let Some(cur) = read_volume(pulse, snap) {
                    let v = ((cur + d).clamp(0.0, 1.0) * 100.0).round() / 100.0;
                    set_volume(conn, pulse, snap, v);
                }
            }
        }
        _ => {}
    }
}

fn emit_line(line: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
        crate::core::emit("media", v);
    }
}

pub fn run(lines: std::sync::mpsc::Receiver<Option<String>>) {
    let Ok(conn) = Connection::session() else {
        let mut o = Obj::new();
        o.bool("present", false).str("error", "D-Bus da sessão indisponível");
        emit_line(&o.build());
        while let Ok(Some(_)) = lines.recv() {}
        return;
    };

    ensure_signal_watcher();
    SIGNAL_DIRTY.store(true, Ordering::Relaxed);
    let mut pulse = PulseClient::connect();
    let mut tracked: HashMap<String, TrackedPlayer> = HashMap::new();
    let mut seq: u64 = 0;

    let mut cur_snap: Option<MprisSnapshot> = None;
    let mut last_track = String::new();
    let mut last_art_url = String::new();
    let mut last_art_data: Option<String> = None;
    let mut last_sig = String::new();
    let mut last_key = String::new();
    let mut last_vol: Option<f64> = None;
    let mut tick: u64 = 0;
    let mut clock = Instant::now();
    let period = Duration::from_millis(500);

    loop {
        let mut acted = false;
        let wait = period.saturating_sub(clock.elapsed());
        let first = if wait.is_zero() {
            Err(RecvTimeoutError::Timeout)
        } else {
            lines.recv_timeout(wait)
        };
        let mut pending = Vec::new();
        match first {
            Ok(Some(l)) => pending.push(l),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        while let Ok(next) = lines.try_recv() {
            match next {
                Some(l) => pending.push(l),
                None => return,
            }
        }
        for l in &pending {
            command(&conn, l, cur_snap.as_ref(), &mut pulse);
            acted = true;
        }
        let due = clock.elapsed() >= period;
        let signaled = SIGNAL_DIRTY.swap(false, Ordering::Relaxed);
        if !(acted || due || signaled) {
            continue;
        }
        if due {
            tick += 1;
            clock = Instant::now();
        }

        let active = select_active_bus(&conn, &mut tracked, &mut seq);
        let sig = match &active {
            Some((bus, playing, paused)) => format!("{bus}|{playing}|{paused}"),
            None => "none".to_string(),
        };

        let mut changed = false;
        let mut out: Option<String> = None;
        if acted || signaled || sig != last_sig || (due && tick % 10 == 0) {
            last_sig = sig;
            if let Some((bus, _, _)) = active {
                let snap = read_snapshot(&conn, &bus);
                let track = format!("{}|{}", snap.title, snap.artist);
                let mut o = Obj::new();
                o.bool("present", true)
                    .str("track", &track)
                    .str("title", &snap.title)
                    .str("artist", &snap.artist)
                    .str("app", &snap.app)
                    .bool("playing", snap.playing)
                    .num("duration", snap.duration, 2)
                    .num("position", snap.position, 2)
                    .int("updated", crate::core::now_ms())
                    .bool("canSeek", snap.can_seek);
                let key = o.build();
                if track != last_track || snap.art_url != last_art_url {
                    if snap.art_url != last_art_url {
                        last_art_data = art_url_to_data_url(&snap.art_url);
                        last_art_url = snap.art_url.clone();
                    }
                    if let Some(art) = &last_art_data {
                        o.str("art", art);
                    }
                    last_track = track;
                    changed = true;
                }
                if key != last_key {
                    last_key = key;
                    changed = true;
                }
                cur_snap = Some(snap);
                if changed {
                    out = Some(o.build());
                }
            } else {
                cur_snap = None;
                last_track.clear();
                last_art_url.clear();
                last_art_data = None;
                let mut o = Obj::new();
                o.bool("present", false);
                let key = o.build();
                if key != last_key {
                    last_key = key.clone();
                    out = Some(key);
                    changed = true;
                }
            }
        }

        if let Some(snap) = &cur_snap {
            if acted || changed || (due && tick % 2 == 0) {
                let v = read_volume(&mut pulse, snap);
                if v != last_vol {
                    last_vol = v;
                    changed = true;
                }
            }
        } else {
            last_vol = None;
        }

        if changed {
            let mut line = out.unwrap_or_else(|| last_key.clone());
            if cur_snap.is_some() {
                if let Some(v) = last_vol {
                    line.pop();
                    line.push_str(&format!(",\"volume\":{}}}", crate::json::number(v, 3)));
                }
            }
            emit_line(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_last_started_playing_player_else_most_recent() {
        let p1 = MprisCandidate {
            bus_name: "org.mpris.MediaPlayer2.spotify".into(),
            playing: true,
            paused: false,
            last_playing_seq: 2,
            last_active_seq: 2,
        };
        let p2 = MprisCandidate {
            bus_name: "org.mpris.MediaPlayer2.firefox.instance_1".into(),
            playing: true,
            paused: false,
            last_playing_seq: 5,
            last_active_seq: 5,
        };
        let p3 = MprisCandidate {
            bus_name: "org.mpris.MediaPlayer2.vlc".into(),
            playing: false,
            paused: true,
            last_playing_seq: 1,
            last_active_seq: 9,
        };
        assert_eq!(choose_player(&[p1.clone(), p2.clone(), p3.clone()]).unwrap().bus_name, p2.bus_name);

        let paused_only = [
            MprisCandidate { playing: false, paused: true, last_active_seq: 2, ..p1 },
            MprisCandidate { playing: false, paused: true, last_active_seq: 9, ..p3 },
        ];
        assert_eq!(choose_player(&paused_only).unwrap().bus_name, "org.mpris.MediaPlayer2.vlc");
    }

    #[test]
    fn converts_file_art_url_to_data_url_with_percent_decoding() {
        let dir = std::env::temp_dir().join(format!("hawk-art-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("capa album.png");
        let png_hdr = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
        std::fs::write(&file, png_hdr).unwrap();

        let url = format!("file://{}/capa%20album.png", dir.to_string_lossy());
        let data = art_url_to_data_url(&url).expect("data url");
        assert!(data.starts_with("data:image/png;base64,"));
        assert!(art_url_to_data_url("file:///does/not/exist.png").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    struct MockMprisRoot;

    #[zbus::interface(name = "org.mpris.MediaPlayer2")]
    impl MockMprisRoot {
        #[zbus(property)]
        fn identity(&self) -> String {
            "HawkMockPlayer".into()
        }
        #[zbus(property)]
        fn desktop_entry(&self) -> String {
            "hawkmock".into()
        }
    }

    struct MockMprisPlayer {
        state: std::sync::Arc<std::sync::Mutex<(bool, f64, i64, String)>>,
    }

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl MockMprisPlayer {
        fn play_pause(&self) {
            let mut g = self.state.lock().unwrap();
            g.0 = !g.0;
        }
        fn set_position(&self, _track_id: ObjectPath<'_>, pos_us: i64) {
            self.state.lock().unwrap().2 = pos_us;
        }
        #[zbus(property)]
        fn playback_status(&self) -> String {
            if self.state.lock().unwrap().0 {
                "Playing".into()
            } else {
                "Paused".into()
            }
        }
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn volume(&self) -> f64 {
            self.state.lock().unwrap().1
        }
        #[zbus(property)]
        fn set_volume(&self, v: f64) {
            self.state.lock().unwrap().1 = v;
        }
        #[zbus(property)]
        fn position(&self) -> i64 {
            self.state.lock().unwrap().2
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            let art = self.state.lock().unwrap().3.clone();
            let mut m = HashMap::new();
            m.insert("xesam:title".into(), ZValue::from("Samba Test").try_into().unwrap());
            m.insert("xesam:artist".into(), ZValue::from(vec!["Hawk Band"]).try_into().unwrap());
            m.insert("mpris:length".into(), ZValue::from(60_000_000_i64).try_into().unwrap());
            m.insert("mpris:artUrl".into(), ZValue::from(art.as_str()).try_into().unwrap());
            let tid = ObjectPath::from_static_str_unchecked("/org/mpris/track/1");
            m.insert("mpris:trackid".into(), ZValue::from(tid).try_into().unwrap());
            m
        }
    }

    #[test]
    fn reads_and_controls_mock_mpris_player_over_dbus() {
        let Ok(srv) = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name("org.mpris.MediaPlayer2.hawktest")) else {
                // Skip gracefully only if no session bus is running at all.
                return;
            };
        let dir = std::env::temp_dir().join(format!("hawk-mpris-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let art_file = dir.join("cover.png");
        let png_hdr = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 5, 6, 7];
        std::fs::write(&art_file, png_hdr).unwrap();
        let art_url = format!("file://{}", art_file.to_string_lossy());

        let state = std::sync::Arc::new(std::sync::Mutex::new((true, 0.75, 12_500_000, art_url)));
        let _conn_srv = srv
            .serve_at(MPRIS_PATH, MockMprisRoot)
            .unwrap()
            .serve_at(MPRIS_PATH, MockMprisPlayer { state: state.clone() })
            .unwrap()
            .build()
            .unwrap();

        let cli = Connection::session().expect("client session bus");
        let mut tracked = HashMap::new();
        let mut seq = 0;
        let (bus, playing, _paused) = select_active_bus(&cli, &mut tracked, &mut seq).expect("active mpris");
        assert_eq!(bus, "org.mpris.MediaPlayer2.hawktest");
        assert!(playing);

        let snap = read_snapshot(&cli, &bus);
        assert_eq!(snap.app, "HawkMockPlayer");
        assert_eq!(snap.title, "Samba Test");
        assert_eq!(snap.artist, "Hawk Band");
        assert_eq!(snap.duration, 60.0);
        assert_eq!(snap.position, 12.5);
        assert!(snap.can_seek);
        let data_art = art_url_to_data_url(&snap.art_url).expect("converted art");
        assert!(data_art.starts_with("data:image/png;base64,"));

        assert_eq!(read_volume(&mut None, &snap), Some(0.75));
        command(&cli, "toggle", Some(&snap), &mut None);
        assert!(!state.lock().unwrap().0);
        command(&cli, "seek 30", Some(&snap), &mut None);
        assert_eq!(state.lock().unwrap().2, 30_000_000);
        command(&cli, "volume 0.4", Some(&snap), &mut None);
        assert!((state.lock().unwrap().1 - 0.4).abs() < 1e-6);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
