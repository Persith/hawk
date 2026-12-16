/* Hawk panel (src/renderer): Dragging the notch to any screen edge, the docked edge, and the eyes following the mouse. */
// ---------------------------------------------------------------- drag to any screen edge
// Two handles move Hawk: the eyes of the closed notch, and the clock / date in the open panel's top bar (the
// panel closes as the drag starts). The hand shows over both. Anywhere else (the panel's screens, the rest of the
// notch) a drag does nothing. While dragged, Hawk comes off the edge and hangs from
// the mouse on a thin rope, swinging, with scared eyes; let go, the rope pulls it back up and it slides to the
// nearest edge (src-tauri/src/window.rs: the window follows the cursor, which holds the rope at its top centre).
let justDragged = false;
const ROPE_TOP = 16;  // where the rope is tied: the window's top centre, this far down (window.rs ROPE_TOP)
const ROPE_LEN = 62;  // from there to the top of the hanging notch
// the eyes' area (both eyes, or the clock in Modo Relógio, with a little room around them)
function overEyes(e) {
  if (island.classList.contains('expanded') || island.classList.contains('water-due') || island.classList.contains('update-due')) return false;
  const sel = document.body.classList.contains('clock-mode') ? '.notch .notch-clock' : '.notch .eye';
  const es = [...document.querySelectorAll(sel)];
  if (!es.length) return false;
  const rs = es.map((x) => x.getBoundingClientRect());
  const pad = 7;
  const l = Math.min(...rs.map((r) => r.left)) - pad, r = Math.max(...rs.map((q) => q.right)) + pad;
  const t = Math.min(...rs.map((q) => q.top)) - pad, b = Math.max(...rs.map((q) => q.bottom)) + pad;
  return e.clientX >= l && e.clientX <= r && e.clientY >= t && e.clientY <= b;
}
// where a press starts a drag: the closed notch's eyes, or the open panel's clock / date
const onHandle = (e) => overEyes(e) || (expanded && !!(e.target.closest && e.target.closest('.bar-center')));
island.addEventListener('pointerdown', (e) => {
  if (e.button !== 0 || !onHandle(e)) return;
  clearTimeout(hoverTimer); // pressed on the eyes: not the hover that opens the panel
  hoverTimer = null;
  drag = { x: e.screenX, y: e.screenY, cx: e.clientX, cy: e.clientY, moved: false };
});
// the hand over the eyes shows they can be grabbed (the clock's hand is plain CSS); only a real change is
// written, since other parts of the panel watch the island's classes
const setGrab = (on) => { if (island.classList.contains('grab-eyes') !== on) island.classList.toggle('grab-eyes', on); };
island.addEventListener('pointermove', (e) => { if (!drag) setGrab(overEyes(e)); });
island.addEventListener('pointerleave', () => setGrab(false));

// ---------------------------------------------------------------- hanging from the rope
// A pendulum: the cursor's sideways acceleration swings Hawk, gravity and a little friction bring it back.
const rope = $('rope');
let swing = null; // { a: angle (rad), w: angular speed, vx: cursor speed, lastX, lastT, raf }
function hang(on) {
  document.body.classList.toggle('hanging', on);
  document.documentElement.style.setProperty('--rope-top', `${ROPE_TOP}px`);
  document.documentElement.style.setProperty('--rope-len', `${ROPE_LEN}px`);
  if (!on) { if (swing) cancelAnimationFrame(swing.raf); swing = null; setSwing(0); return; }
  swing = { a: 0, w: 0, vx: 0, lastX: null, lastT: performance.now(), ax: 0, raf: 0 };
  const g = 2600, L = ROPE_LEN + 20, damp = 2.6;
  const frame = (now) => {
    if (!swing) return;
    const dt = Math.min(0.033, (now - swing.lastT) / 1000) || 0.016;
    swing.lastT = now;
    const acc = -(g / L) * Math.sin(swing.a) - damp * swing.w - (swing.ax / L) * Math.cos(swing.a);
    swing.w += acc * dt;
    swing.a = Math.max(-0.9, Math.min(0.9, swing.a + swing.w * dt));
    swing.ax *= 0.6; // the push lasts only while the mouse speeds up or slows down
    setSwing(swing.a);
    swing.raf = requestAnimationFrame(frame);
  };
  swing.raf = requestAnimationFrame(frame);
}
function setSwing(a) { document.documentElement.style.setProperty('--swing', `${(a * 180 / Math.PI).toFixed(2)}deg`); }
let isWaylandBackend = false;
let waylandDrag = null; // { pendingDx, pendingDy, raf, lastAppliedDx, lastAppliedDy }

function feedSwing(e) {
  if (!swing) return;
  const now = performance.now();
  if (swing.lastX !== null) {
    const dt = Math.max(0.008, (now - swing.lastMove) / 1000);
    const vx = (isWaylandBackend ? (e.movementX || 0) : (e.screenX - swing.lastX)) / dt;
    swing.ax += (vx - swing.vx) / dt * 0.5;
    swing.vx = vx;
  }
  swing.lastX = isWaylandBackend ? (swing.lastX || 0) + (e.movementX || 0) : e.screenX;
  swing.lastMove = now;
}
// Listen on window, not the island: once the panel collapses the cursor is over the window's empty area.
window.addEventListener('pointermove', (e) => {
  if (!drag) return;
  // Button already up: the release was missed (e.g. it happened outside the window). Without this, a
  // stale press turned the next plain hover into a drag that never ends: the notch stuck to the mouse.
  if (!(e.buttons & 1)) { endDrag(); return; }
  if (drag.moved) {
    feedSwing(e);
    if (isWaylandBackend && waylandDrag) {
      let mx = e.movementX || 0;
      let my = e.movementY || 0;
      // Suppress single-frame opposite echo if the compositor shifted the surface under the cursor
      if (waylandDrag.lastAppliedDx && Math.sign(mx) !== Math.sign(waylandDrag.lastAppliedDx) && Math.abs(mx + waylandDrag.lastAppliedDx) <= 2) {
        mx = 0;
        waylandDrag.lastAppliedDx = 0;
      }
      if (waylandDrag.lastAppliedDy && Math.sign(my) !== Math.sign(waylandDrag.lastAppliedDy) && Math.abs(my + waylandDrag.lastAppliedDy) <= 2) {
        my = 0;
        waylandDrag.lastAppliedDy = 0;
      }
      waylandDrag.pendingDx += mx;
      waylandDrag.pendingDy += my;
      if (!waylandDrag.raf && (waylandDrag.pendingDx || waylandDrag.pendingDy)) {
        waylandDrag.raf = requestAnimationFrame(async () => {
          if (!waylandDrag) return;
          waylandDrag.raf = 0;
          const dx = waylandDrag.pendingDx;
          const dy = waylandDrag.pendingDy;
          waylandDrag.pendingDx = 0;
          waylandDrag.pendingDy = 0;
          if (!dx && !dy) return;
          const res = await (api.dragCall ? api.dragCall('move', dx, dy) : Promise.resolve(null)).catch(() => null);
          if (waylandDrag && res) {
            waylandDrag.lastAppliedDx = res.dx || 0;
            waylandDrag.lastAppliedDy = res.dy || 0;
          }
        });
      }
    }
    return;
  }
  const movedDist = isWaylandBackend
    ? Math.hypot(e.clientX - drag.cx, e.clientY - drag.cy)
    : Math.hypot(e.screenX - drag.x, e.screenY - drag.y);
  if (movedDist < 6) return;
  drag.moved = true;
  island.setPointerCapture(e.pointerId); // only now, so a plain click still reaches the notch
  clearTimeout(hoverTimer);
  setExpanded(false);
  setGrab(false);
  island.classList.add('dragging');
  hang(true);
  if (isWaylandBackend) {
    waylandDrag = { pendingDx: 0, pendingDy: 0, raf: 0, lastAppliedDx: 0, lastAppliedDy: 0 };
  }
  api.drag('start');
});
let pullTimer = null;
const endDrag = () => {
  if (!drag) return;
  const { moved } = drag;
  drag = null;
  if (waylandDrag && waylandDrag.raf) cancelAnimationFrame(waylandDrag.raf);
  waylandDrag = null;
  if (!moved) return;
  // the rope pulls Hawk up (CSS: .pulling), then the window slides to the nearest edge and it docks there
  document.body.classList.add('pulling');
  if (swing) { cancelAnimationFrame(swing.raf); swing = null; }
  setSwing(0);
  clearTimeout(pullTimer);
  pullTimer = setTimeout(() => {
    island.classList.remove('dragging');
    document.body.classList.remove('pulling');
    hang(false);
    api.drag('end');
  }, 190);
  api.focus(false);
  justDragged = true; // swallow the click that follows the release
  setTimeout(() => { justDragged = false; });
};
window.addEventListener('pointerup', endDrag);
window.addEventListener('pointercancel', endDrag);
island.addEventListener('lostpointercapture', endDrag); // never leave the window trailing the cursor
island.addEventListener('click', (e) => { if (justDragged) e.stopPropagation(); }, true);
// { edge: 'top'|'bottom' }: docked at the top of the screen or right above the Windows taskbar
api.onEdge((e) => {
  const { edge } = typeof e === 'string' ? { edge: e } : e;
  document.body.dataset.edge = edge;
});

// ---------------------------------------------------------------- eyes follow the mouse
// p = cursor relative to the window, or null when the option is off.
// (the default eyes only; another style looks through HawkEyes, eyes/eyes-core.js)
const eyes = document.querySelectorAll('#notch .eye');
function applyLook(p) {
  if (document.body.classList.contains('clock-mode')) return;
  if (window.HawkEyes && HawkEyes.current && HawkEyes.current !== 'padrao') { HawkEyes.mouse(p ? p.x : null, p ? p.y : null); return; }
  if (!p) { eyes.forEach((e) => { e.style.translate = ''; }); return; }
  const r = $('notch').getBoundingClientRect();
  const dx = p.x - (r.left + r.width / 2);
  const dy = p.y - (r.top + r.height / 2);
  const d = Math.hypot(dx, dy) || 1;
  // The eyes rest at the notch's centre and look from there, as far as the notch's size allows: the reach
  // scales with the eye (bigger notch, bigger look) and never takes an eye past the notch's edge across its
  // thickness. Eased in near the notch, full offset from EYE_RAMP px away.
  // the eye's own size from CSS (its on-screen box shrinks while it blinks)
  const cs = getComputedStyle(eyes[0]);
  const eye = { width: parseFloat(cs.width) || 8, height: parseFloat(cs.height) || 14 };
  const eh = Math.max(eye.width, eye.height);
  const across = (size, eyeSize) => Math.max(0, (size - eyeSize) / 2 - 2); // room to the edge, 2px spare
  const EYE_X = Math.min(eh * 0.34, r.width >= r.height ? Infinity : across(r.width, eye.width));
  const EYE_Y = Math.min(eh * 0.26, r.height > r.width ? Infinity : across(r.height, eye.height));
  const EYE_RAMP = 180;
  const k = Math.min(1, d / EYE_RAMP);
  const v = `${((dx / d) * EYE_X * k).toFixed(1)}px ${((dy / d) * EYE_Y * k).toFixed(1)}px`;
  eyes.forEach((e) => { e.style.translate = v; });
}
api.onLook(applyLook);
if (api.platform) {
  api.platform().then((info) => {
    if (!info || info.os !== 'linux' || info.windowBackend !== 'wayland') return;
    isWaylandBackend = true;
    window.addEventListener('pointermove', (e) => {
      if (window.hawkFollowMouse === false) return;
      applyLook({ x: e.clientX, y: e.clientY });
    });
    window.addEventListener('pointerleave', () => applyLook(null));
  }).catch(() => {});
}
