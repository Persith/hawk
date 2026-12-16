//! The current Windows media session (GlobalSystemMediaTransportControls) for the music card, and the
//! playing app's own volume (its slider in the Windows volume mixer, through Core Audio sessions).
//! Same behaviour as the old src/media.ps1:
//!   every 500 ms - a cheap signature (app, play state, timeline); metadata only when it changed or after a command
//!   every 5 s    - metadata anyway (some apps change the title without touching the timeline)
//!   every 1 s    - volume, from the cached audio sessions
//! `art` (the cover, a data: URL) is sent only when the track changes.

use crate::json::{base64, ticks_to_unix_ms, Obj};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// "Chrome", "Spotify.exe", "Pkg_xyz!Spotify" -> the process name its audio sessions belong to
fn app_process(aumid: &str) -> String {
    let id = aumid.rsplit('!').next().unwrap_or(aumid);
    let lower = id.to_ascii_lowercase();
    if lower.ends_with(".exe") { id[..id.len() - 4].to_string() } else { id.to_string() }
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok { return None; }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let file = path.rsplit('\\').next().unwrap_or(&path).to_string();
        Some(app_process(&file))
    }
}

/// Volume of one app's audio sessions. Enumerating every session (and naming each process) is the
/// expensive part, so the matches are cached: again when the app changes, every 10 s, or on an error.
struct Audio { app: String, at: Option<Instant>, sessions: Vec<ISimpleAudioVolume> }

impl Audio {
    fn new() -> Self { Audio { app: String::new(), at: None, sessions: Vec::new() } }

    fn find(app: &str) -> windows::core::Result<Vec<ISimpleAudioVolume>> {
        let mut out = Vec::new();
        if app.is_empty() { return Ok(out); }
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
            let list = mgr.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let Ok(c) = list.GetSession(i) else { continue };
                let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = c2.GetProcessId() else { continue };
                if pid == 0 { continue; }
                if process_name(pid).map_or(false, |n| n.eq_ignore_ascii_case(app)) {
                    if let Ok(v) = c2.cast::<ISimpleAudioVolume>() { out.push(v); }
                }
            }
        }
        Ok(out)
    }

    fn cached(&mut self, app: &str) -> &Vec<ISimpleAudioVolume> {
        let stale = self.app != app || self.at.map_or(true, |t| t.elapsed() > Duration::from_secs(10));
        if stale {
            self.sessions = Self::find(app).unwrap_or_default();
            self.app = app.to_string();
            self.at = Some(Instant::now());
        }
        &self.sessions
    }
    fn drop_cache(&mut self) { self.at = None; }

    /// None when the app has no audio session on the default device
    fn get(&mut self, app: &str) -> Option<f32> {
        let r = unsafe {
            self.cached(app).first().map(|s| -> windows::core::Result<f32> {
                let v = s.GetMasterVolume()?;
                let muted = s.GetMute()?.as_bool();
                Ok(if muted { 0.0 } else { v })
            })
        };
        match r {
            Some(Ok(v)) => Some(v),
            Some(Err(_)) => { self.drop_cache(); None }
            None => None,
        }
    }

    fn set(&mut self, app: &str, v: f32) {
        let ctx = GUID::zeroed();
        let mut failed = false;
        for s in self.cached(app).clone() {
            unsafe {
                if s.SetMasterVolume(v, &ctx).is_err() { failed = true; continue; }
                if v > 0.0 { let _ = s.SetMute(false, &ctx); }
            }
        }
        if failed { self.drop_cache(); }
    }
}

/// cheap fingerprint of the session: a new track, play/pause or seek changes it
fn signature(s: &Option<Session>) -> String {
    let Some(s) = s else { return "none".into() };
    let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
    let status = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|v| v.0).unwrap_or(-1);
    let (upd, end) = s.GetTimelineProperties().map(|t| (
        t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0),
        t.EndTime().map(|d| d.Duration).unwrap_or(0),
    )).unwrap_or((0, 0));
    format!("{app}|{status}|{upd}|{end}")
}

fn cover(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<String> {
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8_000_000 { return None; }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = if bytes[0] == 0xFF { "image/jpeg" } else { "image/png" };
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

/// what the music card shows; `key` is the same state without the cover, to compare two reads
struct State { present: bool, app: String, track: String, fields: Obj, key: String }

fn read_state(s: &Option<Session>, last_track: &mut String) -> windows::core::Result<State> {
    let Some(s) = s else {
        last_track.clear();
        let mut o = Obj::new();
        o.bool("present", false);
        return Ok(State { present: false, app: String::new(), track: String::new(), key: o.build(), fields: o });
    };
    let p = s.TryGetMediaPropertiesAsync()?.get()?;
    let info = s.GetPlaybackInfo()?;
    let t = s.GetTimelineProperties()?;
    let title = p.Title()?.to_string();
    let artist = p.Artist()?.to_string();
    let app = s.SourceAppUserModelId()?.to_string();
    let track = format!("{title}|{artist}");
    let start = t.StartTime()?.Duration;
    let mut o = Obj::new();
    o.bool("present", true)
        .str("track", &track)
        .str("title", &title)
        .str("artist", &artist)
        .str("app", &app)
        .bool("playing", info.PlaybackStatus()? == Status::Playing)
        .num("duration", (t.EndTime()?.Duration - start) as f64 / 1e7, 2)
        .num("position", (t.Position()?.Duration - start) as f64 / 1e7, 2)
        .int("updated", ticks_to_unix_ms(t.LastUpdatedTime()?.UniversalTime))
        .bool("canSeek", info.Controls().and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false));
    let key = o.build();
    if track != *last_track {
        if let Some(art) = cover(&p) { o.str("art", &art); }
        *last_track = track.clone();
    }
    Ok(State { present: true, app, track, fields: o, key })
}

fn command(line: &str, s: &Option<Session>, audio: &mut Audio) {
    let Some(s) = s else { return };
    let mut parts = line.trim().split_whitespace();
    let cmd = parts.next().unwrap_or("");
    let arg = parts.next().and_then(|v| v.parse::<f64>().ok());
    let _ = (|| -> windows::core::Result<()> {
        match cmd {
            "toggle" => { s.TryTogglePlayPauseAsync()?.get()?; }
            "next" => { s.TrySkipNextAsync()?.get()?; }
            "prev" => { s.TrySkipPreviousAsync()?.get()?; }
            "seek" => if let Some(sec) = arg { if sec >= 0.0 { s.TryChangePlaybackPositionAsync((sec * 1e7) as i64)?.get()?; } },
            "volume" => if let Some(v) = arg {
                audio.set(&app_process(&s.SourceAppUserModelId()?.to_string()), v.clamp(0.0, 1.0) as f32);
            },
            // Ctrl+Alt+, / . : up or down from the app's current volume
            "volstep" => if let Some(d) = arg {
                let app = app_process(&s.SourceAppUserModelId()?.to_string());
                if let Some(cur) = audio.get(&app) {
                    let v = ((cur as f64 + d).clamp(0.0, 1.0) * 100.0).round() / 100.0;
                    audio.set(&app, v as f32);
                }
            },
            _ => {}
        }
        Ok(())
    })();
}

pub fn run(lines: std::sync::mpsc::Receiver<Option<String>>) {
    let mgr = match Manager::RequestAsync().and_then(|op| op.get()) {
        Ok(m) => m,
        Err(e) => {
            let mut o = Obj::new();
            o.bool("present", false).str("error", &e.message());
            emit_line(&o.build());
            // keep answering nothing until Hawk closes stdin (it would only respawn us)
            while let Ok(Some(_)) = lines.recv() {}
            return;
        }
    };
    let mut audio = Audio::new();
    let mut last_track = String::new();
    let mut last_sig = String::new();
    let mut last_key = String::new();
    let mut last_vol: Option<f64> = None;
    let mut present = false;
    let mut cur_app = String::new();
    let mut tick: u64 = 0;
    let mut clock = Instant::now();
    let period = Duration::from_millis(500);
    loop {
        // wait for a command or the next tick, whichever comes first
        let mut acted = false;
        let wait = period.saturating_sub(clock.elapsed());
        let first = if wait.is_zero() { Err(RecvTimeoutError::Timeout) } else { lines.recv_timeout(wait) };
        let mut pending = Vec::new();
        match first {
            Ok(Some(l)) => pending.push(l),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return, // stdin closed: Hawk quit
            Err(RecvTimeoutError::Timeout) => {}
        }
        while let Ok(next) = lines.try_recv() {
            match next { Some(l) => pending.push(l), None => return }
        }
        let session = mgr.GetCurrentSession().ok();
        for l in &pending { command(l, &session, &mut audio); acted = true; }
        let due = clock.elapsed() >= period;
        if !(acted || due) { continue; }
        if due { tick += 1; clock = Instant::now(); }
        let session = if acted { mgr.GetCurrentSession().ok() } else { session };

        let mut changed = false;
        let mut out: Option<String> = None;
        let sig = signature(&session);
        if acted || sig != last_sig || (due && tick % 10 == 0) {
            match read_state(&session, &mut last_track) {
                Ok(st) => {
                    last_sig = sig;
                    let has_art = st.fields.build().contains("\"art\":");
                    if has_art || st.key != last_key {
                        last_key = st.key.clone();
                        present = st.present;
                        cur_app = st.app.clone();
                        let _ = &st.track;
                        out = Some(st.fields.build());
                        changed = true;
                    }
                }
                Err(e) => {
                    let mut o = Obj::new();
                    o.bool("present", false).str("error", &e.message());
                    out = Some(o.build());
                    last_sig.clear(); last_track.clear(); last_key.clear();
                    present = false;
                    changed = true;
                }
            }
        }
        if present && (acted || changed || (due && tick % 2 == 0)) {
            let v = audio.get(&app_process(&cur_app)).map(|v| (v as f64 * 1000.0).round() / 1000.0);
            if v != last_vol { last_vol = v; changed = true; }
        }
        if changed {
            // the state line, or the last one again with only the volume changed (no cover)
            let mut line = out.unwrap_or_else(|| last_key.clone());
            if present {
                if let Some(v) = last_vol {
                    line.pop(); // the closing brace
                    line.push_str(&format!(",\"volume\":{}}}", crate::json::number(v, 3)));
                }
            }
            emit_line(&line);
        }
    }
}

/// a state line from the loop above, as the "media" event for the music card
fn emit_line(line: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) { crate::core::emit("media", v); }
}
