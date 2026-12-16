//! Shared PulseAudio / PipeWire (`pipewire-pulse`) helper for `linux/media.rs` and `linux/devices.rs`.
//! Uses a synchronous single-threaded `pa_mainloop` inside the caller worker thread.

use libpulse_binding::callbacks::ListResult;
use libpulse_binding::context::{Context, FlagSet, State as ContextState};
use libpulse_binding::mainloop::standard::{IterateResult, Mainloop};
use libpulse_binding::operation::State as OpState;
use libpulse_binding::volume::{ChannelVolumes, Volume};
use std::cell::RefCell;
use std::rc::Rc;

pub struct PulseClient {
    // Drop order matters in libpulse: `ctx` MUST drop before `ml` so pa_context_unref
    // frees its defer events while the mainloop is still alive.
    ctx: Context,
    ml: Mainloop,
}

impl Drop for PulseClient {
    fn drop(&mut self) {
        self.ctx.disconnect();
    }
}

impl PulseClient {
    pub fn connect() -> Option<Self> {
        let mut ml = Mainloop::new()?;
        let mut ctx = Context::new(&ml, "hawk")?;
        if ctx.connect(None, FlagSet::NOFLAGS, None).is_err() {
            return None;
        }
        loop {
            match ml.iterate(true) {
                IterateResult::Quit(_) | IterateResult::Err(_) => {
                    ctx.disconnect();
                    return None;
                }
                IterateResult::Success(_) => {}
            }
            match ctx.get_state() {
                ContextState::Ready => break,
                ContextState::Failed | ContextState::Terminated => {
                    ctx.disconnect();
                    return None;
                }
                _ => {}
            }
        }
        Some(Self { ctx, ml })
    }

    pub fn is_ready(&self) -> bool {
        self.ctx.get_state() == ContextState::Ready
    }

    fn wait_op<T: ?Sized>(&mut self, op: libpulse_binding::operation::Operation<T>) -> bool {
        while op.get_state() == OpState::Running {
            match self.ml.iterate(true) {
                IterateResult::Quit(_) | IterateResult::Err(_) => return false,
                IterateResult::Success(_) => {}
            }
            if !self.is_ready() {
                return false;
            }
        }
        op.get_state() == OpState::Done
    }

    pub fn default_source_name(&mut self) -> Option<String> {
        let out: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let out_c = out.clone();
        let op = self.ctx.introspect().get_server_info(move |info| {
            *out_c.borrow_mut() = info
                .default_source_name
                .as_ref()
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty());
        });
        if !self.wait_op(op) {
            return None;
        }
        let res = out.borrow().clone();
        res
    }

    pub fn default_source_muted(&mut self) -> Option<bool> {
        let name = self.default_source_name()?;
        let out: Rc<RefCell<Option<bool>>> = Rc::new(RefCell::new(None));
        let out_c = out.clone();
        let op = self.ctx.introspect().get_source_info_by_name(&name, move |res| {
            if let ListResult::Item(item) = res {
                *out_c.borrow_mut() = Some(item.mute);
            }
        });
        if !self.wait_op(op) {
            return None;
        }
        let res = *out.borrow();
        res
    }

    pub fn toggle_default_source_mute(&mut self) -> Option<bool> {
        let name = self.default_source_name()?;
        let cur = self.default_source_muted()?;
        let next = !cur;
        let op = self
            .ctx
            .introspect()
            .set_source_mute_by_name(&name, next, None);
        if self.wait_op(op) {
            Some(next)
        } else {
            None
        }
    }

    fn matching_sink_inputs(&mut self, pid: Option<u32>, hints: &[&str]) -> Vec<(u32, f32, bool, ChannelVolumes)> {
        let items: Rc<RefCell<Vec<(Option<u32>, String, String, u32, f32, bool, ChannelVolumes)>>> =
            Rc::new(RefCell::new(Vec::new()));
        let items_c = items.clone();
        let op = self.ctx.introspect().get_sink_input_info_list(move |res| {
            if let ListResult::Item(si) = res {
                let p_pid = si
                    .proplist
                    .get_str("application.process.id")
                    .and_then(|s| s.trim().parse::<u32>().ok());
                let p_name = si
                    .proplist
                    .get_str("application.name")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let p_bin = si
                    .proplist
                    .get_str("application.process.binary")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let vol = si.volume.avg().0 as f32 / Volume::NORMAL.0 as f32;
                items_c.borrow_mut().push((p_pid, p_name, p_bin, si.index, vol, si.mute, si.volume));
            }
        });
        if !self.wait_op(op) {
            return Vec::new();
        }
        let all = items.borrow();
        let pid_matches: Vec<_> = pid
            .map(|target| {
                all.iter()
                    .filter(|(p, _, _, _, _, _, _)| *p == Some(target))
                    .map(|(_, _, _, idx, vol, mute, cv)| (*idx, *vol, *mute, *cv))
                    .collect()
            })
            .unwrap_or_default();
        if !pid_matches.is_empty() {
            return pid_matches;
        }

        let clean_hints: Vec<String> = hints
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        if clean_hints.is_empty() {
            return Vec::new();
        }
        all.iter()
            .filter(|(_, name, bin, _, _, _, _)| {
                clean_hints
                    .iter()
                    .any(|h| name.contains(h) || bin.contains(h) || h.contains(name.as_str()) && !name.is_empty())
            })
            .map(|(_, _, _, idx, vol, mute, cv)| (*idx, *vol, *mute, *cv))
            .collect()
    }

    pub fn get_app_volume(&mut self, pid: Option<u32>, hints: &[&str]) -> Option<f32> {
        let list = self.matching_sink_inputs(pid, hints);
        list.first()
            .map(|(_, vol, mute, _)| if *mute { 0.0 } else { (*vol).clamp(0.0, 1.5) })
    }

    pub fn set_app_volume(&mut self, pid: Option<u32>, hints: &[&str], vol: f32) -> bool {
        let list = self.matching_sink_inputs(pid, hints);
        if list.is_empty() {
            return false;
        }
        let clamped = vol.clamp(0.0, 1.0);
        let raw_v = Volume(((Volume::NORMAL.0 as f32) * clamped).round().max(0.0) as u32);
        let mut any = false;
        for (idx, _, mute, mut cv) in list {
            let channels = cv.len().max(1);
            cv.set(channels, raw_v);
            let op_v = self
                .ctx
                .introspect()
                .set_sink_input_volume(idx, &cv, None);
            if self.wait_op(op_v) {
                any = true;
            }
            if clamped > 0.0 && mute {
                let op_m = self
                    .ctx
                    .introspect()
                    .set_sink_input_mute(idx, false, None);
                let _ = self.wait_op(op_m);
            }
        }
        any
    }
}
