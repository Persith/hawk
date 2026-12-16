/* Captura de Tela (Ctrl+Alt+S, src-tauri/src/shot.rs): the box taken from the screen, with annotations on top.
   - Lápis: free drawing; Seta: press and drag, adjustable by tips or body; Retângulo: press and drag,
     adjustable by corners or body; Texto: drag a box and type in it (font colour, transparent or white
     background). Colour and thickness (the font size for Texto).
   - Undo / redo (buttons, Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z); a new annotation after undoing drops the redo list.
     Typing in a text box, Ctrl+Z undoes the typing first; in an empty box it removes the box.
   - Copiar / Salvar: the capture and every annotation merged in one PNG; Cancelar, Esc or the X: nothing kept.
   Annotations live in image pixels (the capture's own size), so the export is sharp whatever the window size. */
const $ = (id) => document.getElementById(id);
const COLORS = ['#ff3b30', '#ffd60a', '#34c759', '#4b85f8', '#ffffff', '#111111'];
const FONT = '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif';
const opt = { tool: 'pen', color: COLORS[0], width: 4, bg: 'none' };

const cv = $('canvas');
const stage = $('stage');
const ctx = cv.getContext('2d');
let cap = null;     // { w, h, scale }
let img = null;
let base = null;    // the capture with every annotation done so far (what gets exported)
let items = [];     // the annotations, in order (undo pops the last)
let undone = [];    // what undo took away (redo puts it back)
let live = null;    // the one being drawn
let editing = null; // the text box being typed in: { el, x, y, w, h } (image pixels)
let shapeEdit = null; // arrow or rect just drawn, still adjustable by handles or body (not in items yet)
let drag = null;    // active handle drag: { handle, px, py, snap }
const HANDLE = 7;     // handle radius, CSS px
let k = 1;          // image pixels per CSS pixel
let busy = false;

const fontCss = () => 10 + opt.width * 2; // the thickness slider is the font size for Texto (14 to 42 px)
const clampX = (x) => Math.max(0, Math.min(cap.w, x));
const clampY = (y) => Math.max(0, Math.min(cap.h, y));

// ---------------------------------------------------------------- loading and fitting the capture

async function load() {
  dropText();
  const c = await shot.get().catch(() => null);
  if (!c) { shot.close(); return; }
  cap = c;
  $('meta').textContent = `${c.w} × ${c.h}`;
  img = new Image();
  img.onload = () => {
    cv.width = c.w; cv.height = c.h;
    base = document.createElement('canvas');
    base.width = c.w; base.height = c.h;
    items = []; undone = []; live = null; shapeEdit = null; drag = null;
    layout();
    rebuild();
    setMsg('');
  };
  img.src = c.src;
}

// the capture at its size on screen when it fits, smaller when it does not
function layout() {
  if (!cap) return;
  commitText();
  const aw = stage.clientWidth - 28, ah = stage.clientHeight - 24;
  const nw = cap.w / (cap.scale || 1), nh = cap.h / (cap.scale || 1);
  const fit = Math.min(1, aw / nw, ah / nh);
  const cw = Math.max(1, Math.floor(nw * fit)), ch = Math.max(1, Math.floor(nh * fit));
  cv.style.width = `${cw}px`;
  cv.style.height = `${ch}px`;
  k = cap.w / cw;
  if (shapeEdit) render();
}
window.addEventListener('resize', layout);

// ---------------------------------------------------------------- drawing

function drawItem(c, it) {
  c.save();
  c.strokeStyle = c.fillStyle = it.color;
  c.lineCap = 'round';
  c.lineJoin = 'round';
  c.lineWidth = it.width;
  if (it.type === 'pen') {
    const p = it.pts;
    if (p.length === 1) { c.beginPath(); c.arc(p[0][0], p[0][1], it.width / 2, 0, Math.PI * 2); c.fill(); }
    else {
      c.beginPath();
      c.moveTo(p[0][0], p[0][1]);
      for (let i = 1; i < p.length - 1; i++) {
        c.quadraticCurveTo(p[i][0], p[i][1], (p[i][0] + p[i + 1][0]) / 2, (p[i][1] + p[i + 1][1]) / 2);
      }
      c.lineTo(p[p.length - 1][0], p[p.length - 1][1]);
      c.stroke();
    }
  } else if (it.type === 'arrow') {
    const { x1, y1, x2, y2 } = it;
    const len = Math.hypot(x2 - x1, y2 - y1);
    const a = Math.atan2(y2 - y1, x2 - x1);
    const head = Math.min(Math.max(it.width * 3.4, it.width + 10 * k), len * 0.6);
    const back = head * 0.8; // the line stops inside the head, so its round end does not poke through the tip
    c.beginPath();
    c.moveTo(x1, y1);
    c.lineTo(x2 - Math.cos(a) * back, y2 - Math.sin(a) * back);
    c.stroke();
    c.beginPath();
    c.moveTo(x2, y2);
    c.lineTo(x2 - head * Math.cos(a - 0.42), y2 - head * Math.sin(a - 0.42));
    c.lineTo(x2 - head * Math.cos(a + 0.42), y2 - head * Math.sin(a + 0.42));
    c.closePath();
    c.lineWidth = Math.max(1, it.width * 0.5);
    c.fill();
    c.stroke();
  } else if (it.type === 'rect') {
    c.strokeRect(it.x, it.y, it.w, it.h);
  } else if (it.type === 'box') { // the text box being dragged (not kept)
    c.setLineDash([6 * k, 4 * k]);
    c.lineWidth = 1.5 * k;
    c.strokeStyle = '#4b85f8';
    c.strokeRect(Math.min(it.x1, it.x2), Math.min(it.y1, it.y2), Math.abs(it.x2 - it.x1), Math.abs(it.y2 - it.y1));
  } else if (it.type === 'text') {
    c.font = `600 ${it.size}px ${FONT}`;
    const lh = it.size * 1.25;
    // (a little slack: the canvas measures a hair wider than the text box, which would break lines earlier)
    const lines = wrap(c, it.text, it.w - it.padX * 2 + it.size * 0.15);
    const h = Math.max(it.h, lines.length * lh + it.padY * 2);
    if (it.bg === 'white') { c.fillStyle = '#fff'; c.fillRect(it.x, it.y, it.w, h); c.fillStyle = it.color; }
    c.textBaseline = 'middle';
    lines.forEach((line, i) => c.fillText(line, it.x + it.padX, it.y + it.padY + i * lh + lh / 2));
  }
  c.restore();
}

// the same line breaks as the text box (word by word; a word too long is cut)
function wrap(c, text, maxW) {
  const out = [];
  for (const para of String(text).split('\n')) {
    let line = '';
    for (const word of para.split(/(\s+)/)) {
      if (!word) continue;
      if (c.measureText(line + word).width <= maxW) { line += word; continue; }
      if (line.trim()) { out.push(line.trimEnd()); line = word.trimStart(); } else line += word;
      // a single word wider than the box: cut it
      while (line.length > 1 && c.measureText(line).width > maxW) {
        let i = line.length - 1;
        while (i > 1 && c.measureText(line.slice(0, i)).width > maxW) i--;
        out.push(line.slice(0, i));
        line = line.slice(i);
      }
    }
    out.push(line);
  }
  return out;
}

function shapeHandles(s) {
  if (!s) return [];
  if (s.type === 'arrow') {
    return [
      { id: 'b', x: s.x2, y: s.y2 },
      { id: 'a', x: s.x1, y: s.y1 },
    ];
  }
  const r = s.x + s.w, b = s.y + s.h;
  return [
    { id: 'nw', x: s.x, y: s.y },
    { id: 'ne', x: r, y: s.y },
    { id: 'sw', x: s.x, y: b },
    { id: 'se', x: r, y: b },
  ];
}

function shapeCursor(h) {
  if (!h) return '';
  if (h === 'nw' || h === 'se') return 'nwse-resize';
  if (h === 'ne' || h === 'sw') return 'nesw-resize';
  return 'move';
}

function distToSeg(px, py, x1, y1, x2, y2) {
  const dx = x2 - x1, dy = y2 - y1;
  const len2 = dx * dx + dy * dy;
  const t = len2 ? Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / len2)) : 0;
  return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
}

function render() {
  if (!base) return;
  ctx.clearRect(0, 0, cv.width, cv.height);
  ctx.drawImage(base, 0, 0);
  if (live) drawItem(ctx, live);
  if (shapeEdit) {
    // the shape being adjusted and its handles: only on screen, never in the exported image (base)
    drawItem(ctx, shapeEdit);
    for (const h of shapeHandles(shapeEdit)) {
      // a ring, so the tip or corner stays visible through it
      ctx.beginPath();
      ctx.arc(h.x, h.y, HANDLE * k, 0, Math.PI * 2);
      ctx.fillStyle = 'rgba(75, 133, 248, 0.18)';
      ctx.fill();
      ctx.lineWidth = 3.5 * k;
      ctx.strokeStyle = '#4b85f8';
      ctx.stroke();
      ctx.lineWidth = 1.8 * k;
      ctx.strokeStyle = '#fff';
      ctx.stroke();
    }
  }
}

// the adjustable shape handle under a point (handle id, 'move' or null)
function hitHandle(x, y) {
  if (!shapeEdit) return null;
  const r = (HANDLE + 5) * k;
  for (const h of shapeHandles(shapeEdit)) {
    if (Math.hypot(x - h.x, y - h.y) <= r) return h.id;
  }
  if (shapeEdit.type === 'rect') {
    const pad = Math.max(shapeEdit.width / 2, 6 * k);
    if (x >= shapeEdit.x - pad && x <= shapeEdit.x + shapeEdit.w + pad
        && y >= shapeEdit.y - pad && y <= shapeEdit.y + shapeEdit.h + pad) {
      return 'move';
    }
  } else if (shapeEdit.type === 'arrow') {
    const tol = Math.max(shapeEdit.width / 2 + 5 * k, 8 * k);
    if (distToSeg(x, y, shapeEdit.x1, shapeEdit.y1, shapeEdit.x2, shapeEdit.y2) <= tol) {
      return 'move';
    }
  }
  return null;
}

function dragShape(x, y) {
  if (!drag || !shapeEdit) return;
  const { handle, px, py, snap } = drag;
  if (handle === 'move') {
    const dx = x - px, dy = y - py;
    if (shapeEdit.type === 'arrow') {
      shapeEdit.x1 = snap.x1 + dx; shapeEdit.y1 = snap.y1 + dy;
      shapeEdit.x2 = snap.x2 + dx; shapeEdit.y2 = snap.y2 + dy;
    } else {
      shapeEdit.x = Math.max(0, Math.min(cap.w - snap.w, snap.x + dx));
      shapeEdit.y = Math.max(0, Math.min(cap.h - snap.h, snap.y + dy));
    }
    return;
  }
  if (shapeEdit.type === 'arrow') {
    if (handle === 'a') { shapeEdit.x1 = x; shapeEdit.y1 = y; }
    else { shapeEdit.x2 = x; shapeEdit.y2 = y; }
    return;
  }
  // resize rect keeping the opposite corner fixed, clamped within the capture (min 8x8 px)
  const cx = clampX(x), cy = clampY(y);
  const minW = Math.min(8, cap.w), minH = Math.min(8, cap.h);
  const right = snap.x + snap.w, bottom = snap.y + snap.h;
  if (handle.includes('w')) {
    const nx = Math.max(0, Math.min(cx, right - minW));
    shapeEdit.x = nx; shapeEdit.w = right - nx;
  } else {
    const nr = Math.min(cap.w, Math.max(cx, snap.x + minW));
    shapeEdit.x = snap.x; shapeEdit.w = nr - snap.x;
  }
  if (handle.includes('n')) {
    const ny = Math.max(0, Math.min(cy, bottom - minH));
    shapeEdit.y = ny; shapeEdit.h = bottom - ny;
  } else {
    const nb = Math.min(cap.h, Math.max(cy, snap.y + minH));
    shapeEdit.y = snap.y; shapeEdit.h = nb - snap.y;
  }
}

function styleShape() {
  if (!shapeEdit) return;
  shapeEdit.color = opt.color;
  shapeEdit.width = opt.width * k;
  render();
}

// the adjustable shape is done: no more handles, it goes into the history (undo can still take it away)
function commitShape() {
  if (!shapeEdit) return;
  const s = shapeEdit;
  shapeEdit = null;
  drag = null;
  push(s);
}
function rebuild() {
  const b = base.getContext('2d');
  b.clearRect(0, 0, base.width, base.height);
  b.drawImage(img, 0, 0);
  items.forEach((it) => drawItem(b, it));
  render();
  buttons();
}
function push(it) {
  items.push(it);
  undone = []; // a new annotation after undoing: the undone ones cannot come back
  drawItem(base.getContext('2d'), it);
  render();
  buttons();
}
function undo() {
  if (editing) { dropText(); buttons(); return; }
  if (shapeEdit) { shapeEdit = null; drag = null; render(); buttons(); return; }
  if (!items.length) return;
  undone.push(items.pop());
  rebuild();
}
function redo() {
  if (editing) commitText();
  commitShape();
  if (!undone.length) return;
  const it = undone.pop();
  items.push(it);
  drawItem(base.getContext('2d'), it);
  render();
  buttons();
}
function buttons() {
  $('undo').disabled = !items.length && !editing && !shapeEdit;
  $('redo').disabled = !undone.length;
}

// ---------------------------------------------------------------- the mouse on the capture

const at = (e) => {
  const r = cv.getBoundingClientRect();
  return [(e.clientX - r.left) * k, (e.clientY - r.top) * k];
};

stage.addEventListener('pointerdown', (e) => {
  if (e.target.closest('.tbox, .th')) return;
  if (e.button === 2 && live) { live = null; render(); return; } // the right button while drawing: drops it
  if (e.button !== 0 || !base) return;
  const [x, y] = at(e);
  // a shape being adjusted: a handle or body drags it (including handle edges slightly outside the canvas)
  const h = hitHandle(x, y);
  if (h) {
    stage.setPointerCapture(e.pointerId);
    drag = { handle: h, px: x, py: y, snap: { ...shapeEdit } };
    return;
  }
  commitShape();
  if (editing) { commitText(); if (opt.tool === 'text') return; } // a click outside the box ends the typing
  if (e.target !== cv) return;
  stage.setPointerCapture(e.pointerId);
  if (opt.tool === 'pen') live = { type: 'pen', color: opt.color, width: opt.width * k, pts: [[x, y]] };
  else if (opt.tool === 'arrow') live = { type: 'arrow', color: opt.color, width: opt.width * k, x1: x, y1: y, x2: x, y2: y };
  else if (opt.tool === 'rect') {
    const sx = clampX(x), sy = clampY(y);
    live = { type: 'rect', color: opt.color, width: opt.width * k, ax: sx, ay: sy, x: sx, y: sy, w: 0, h: 0 };
  }
  else live = { type: 'box', x1: x, y1: y, x2: x, y2: y };
  render();
});
stage.addEventListener('pointermove', (e) => {
  const [x, y] = at(e);
  if (drag) {
    dragShape(x, y);
    const cur = shapeCursor(drag.handle);
    cv.style.cursor = cur;
    stage.style.cursor = cur;
    render();
    return;
  }
  if (!live && !e.target.closest('.tbox, .th')) {
    const h = hitHandle(x, y);
    const cur = (e.target === cv || h) ? shapeCursor(h) : '';
    cv.style.cursor = cur;
    stage.style.cursor = h ? cur : '';
  }
  if (!live) return;
  if (live.type === 'pen') {
    const last = live.pts[live.pts.length - 1];
    if (Math.hypot(x - last[0], y - last[1]) < 1.5 * k) return;
    live.pts.push([x, y]);
  } else if (live.type === 'rect') {
    const px = clampX(x), py = clampY(y);
    live.x = Math.min(live.ax, px);
    live.y = Math.min(live.ay, py);
    live.w = Math.abs(px - live.ax);
    live.h = Math.abs(py - live.ay);
  } else { live.x2 = x; live.y2 = y; }
  render();
});
stage.addEventListener('pointerup', () => {
  if (drag) { drag = null; stage.style.cursor = ''; return; }
  if (!live) return;
  const it = live;
  live = null;
  if (it.type === 'pen') push(it);
  else if (it.type === 'arrow') {
    if (Math.hypot(it.x2 - it.x1, it.y2 - it.y1) > 4 * k) {
      shapeEdit = it; // adjustable until a click outside it or another tool
      undone = [];    // a new annotation: the undone ones cannot come back
    }
    render();
    buttons();
  } else if (it.type === 'rect') {
    if (it.w >= 4 * k && it.h >= 4 * k) {
      const w = Math.min(cap.w, Math.max(8, it.w));
      const h = Math.min(cap.h, Math.max(8, it.h));
      shapeEdit = {
        type: 'rect',
        color: it.color,
        width: it.width,
        x: Math.min(it.x, cap.w - w),
        y: Math.min(it.y, cap.h - h),
        w,
        h,
      };
      undone = [];
    }
    render();
    buttons();
  }
  else { render(); openText(it); }
});
stage.addEventListener('contextmenu', (e) => { if (e.target === cv || live) e.preventDefault(); });

// ---------------------------------------------------------------- text boxes

function openText(box) {
  let x = Math.min(box.x1, box.x2), y = Math.min(box.y1, box.y2);
  let w = Math.abs(box.x2 - box.x1), h = Math.abs(box.y2 - box.y1);
  // a click (or a tiny box): a box of a useful size, kept inside the capture
  if (w < 40 * k) w = Math.min(220 * k, cap.w - x);
  if (h < 24 * k) h = Math.min((fontCss() * 1.25 + 12) * k, cap.h - y);
  x = Math.max(0, Math.min(x, cap.w - w)); y = Math.max(0, Math.min(y, cap.h - h));
  const el = document.createElement('textarea');
  el.className = 'tbox';
  el.spellcheck = false;
  Object.assign(el.style, { left: `${x / k}px`, top: `${y / k}px`, width: `${w / k}px`, height: `${h / k}px` });
  $('paper').append(el);
  // the four corners: dragging one resizes the box, the text re-wraps to it
  const handles = ['nw', 'ne', 'sw', 'se'].map((c) => {
    const d = document.createElement('div');
    d.className = `th ${c}`;
    d.addEventListener('pointerdown', (e) => startResize(e, c));
    $('paper').append(d);
    return d;
  });
  editing = { el, x, y, w, h, handles };
  styleText();
  el.addEventListener('input', grow);
  el.focus();
  buttons();
}
function styleText() {
  if (!editing) return;
  const s = editing.el.style;
  s.color = opt.color;
  s.fontSize = `${fontCss()}px`;
  editing.el.classList.toggle('white', opt.bg === 'white');
  grow();
}
// the box grows downwards as the text needs
function grow() {
  if (!editing) return;
  const el = editing.el;
  el.style.height = `${editing.h / k}px`;
  if (el.scrollHeight > el.clientHeight) el.style.height = `${el.scrollHeight + 3}px`;
  placeHandles();
}
function placeHandles() {
  if (!editing) return;
  const { el, handles } = editing;
  const l = el.offsetLeft, t = el.offsetTop, r = l + el.offsetWidth, b = t + el.offsetHeight;
  const pos = { nw: [l, t], ne: [r, t], sw: [l, b], se: [r, b] };
  handles.forEach((d) => { const [x, y] = pos[d.classList[1]]; d.style.left = `${x}px`; d.style.top = `${y}px`; });
}
// a corner dragged: the opposite corner stays put; at least 40 x 24 px, inside the capture
function startResize(e, corner) {
  if (!editing || e.button !== 0) return;
  e.preventDefault(); // the text box keeps the focus (and the typing goes on)
  const d = e.currentTarget;
  d.setPointerCapture(e.pointerId);
  const start = { px: e.clientX, py: e.clientY, x: editing.x, y: editing.y, w: editing.w, h: editing.el.offsetHeight * k };
  const minW = 40 * k, minH = 24 * k;
  const move = (ev) => {
    const dx = (ev.clientX - start.px) * k, dy = (ev.clientY - start.py) * k;
    let { x, y, w, h } = start;
    if (corner.includes('w')) { const nx = Math.max(0, Math.min(x + dx, x + w - minW)); w += x - nx; x = nx; }
    else w = Math.max(minW, Math.min(w + dx, cap.w - x));
    if (corner.includes('n')) { const ny = Math.max(0, Math.min(y + dy, y + h - minH)); h += y - ny; y = ny; }
    else h = Math.max(minH, Math.min(h + dy, cap.h - y));
    Object.assign(editing, { x, y, w, h });
    Object.assign(editing.el.style, { left: `${x / k}px`, top: `${y / k}px`, width: `${w / k}px` });
    grow(); // the text re-wraps; the box never gets shorter than its text
  };
  const up = () => { d.removeEventListener('pointermove', move); d.removeEventListener('pointerup', up); editing && editing.el.focus(); };
  d.addEventListener('pointermove', move);
  d.addEventListener('pointerup', up);
}
function commitText() {
  if (!editing) return;
  const { el, x, y, w } = editing;
  const text = el.value.replace(/\s+$/, '');
  const h = el.offsetHeight * k;
  dropText();
  if (!text.trim()) { buttons(); return; }
  // the textarea's border (1.5 px) and padding (4 / 6 px), so the text lands where it was typed
  push({ type: 'text', text, x, y, w, h, color: opt.color, bg: opt.bg, size: fontCss() * k, padX: 7.5 * k, padY: 5.5 * k });
}
function dropText() {
  if (!editing) return;
  editing.el.remove();
  editing.handles.forEach((d) => d.remove());
  editing = null;
}

// ---------------------------------------------------------------- the toolbar

function setTool(t) {
  if (t !== 'text') commitText();
  commitShape();
  opt.tool = t;
  document.body.dataset.tool = t;
  document.querySelectorAll('[data-tool]').forEach((b) => b.classList.toggle('active', b.dataset.tool === t));
  $('textBg').hidden = t !== 'text';
  $('width').title = t === 'text' ? 'Tamanho da fonte' : 'Grossura do traço';
  widthDot();
}
document.querySelectorAll('[data-tool]').forEach((b) => b.addEventListener('click', () => setTool(b.dataset.tool)));
// the toolbar's buttons do not take the focus away from a text box being typed in
$('tools').addEventListener('mousedown', (e) => { if (e.target.closest('button')) e.preventDefault(); });

function setColor(c) {
  opt.color = c;
  document.querySelectorAll('.swatch').forEach((s) => s.classList.toggle('active', !s.classList.contains('custom') && s.dataset.c === c));
  $('custom').parentElement.classList.toggle('active', !COLORS.includes(c));
  widthDot();
  styleText();
  styleShape();
}
COLORS.forEach((c) => {
  const b = document.createElement('button');
  b.className = 'swatch';
  b.dataset.c = c;
  b.style.setProperty('--c', c);
  b.title = c;
  b.addEventListener('click', () => setColor(c));
  $('colors').append(b);
});
{
  const wrapEl = document.createElement('span');
  wrapEl.className = 'swatch custom';
  wrapEl.title = 'Outra cor';
  const input = document.createElement('input');
  input.type = 'color';
  input.id = 'custom';
  input.value = '#bf5af2';
  input.addEventListener('input', () => setColor(input.value));
  wrapEl.append(input);
  $('colors').append(wrapEl);
}

function widthDot() {
  const d = $('widthDot');
  d.style.setProperty('--d', `${Math.min(18, opt.tool === 'text' ? 6 + opt.width * 0.75 : opt.width + 1)}px`);
  d.style.setProperty('--c', opt.color);
}
$('width').addEventListener('input', (e) => { opt.width = Number(e.target.value); widthDot(); styleText(); styleShape(); });

document.querySelectorAll('[data-bg]').forEach((b) => b.addEventListener('click', () => {
  opt.bg = b.dataset.bg;
  document.querySelectorAll('[data-bg]').forEach((x) => x.classList.toggle('active', x === b));
  styleText();
  if (editing) editing.el.focus();
}));

$('undo').addEventListener('click', undo);
$('redo').addEventListener('click', redo);

// ---------------------------------------------------------------- copy, save, cancel

function setMsg(text, error) {
  $('msg').textContent = text || '';
  $('msg').classList.toggle('error', !!error);
}
function finalImage() {
  commitShape();
  commitText();
  return base.toDataURL('image/png');
}
function lock(on) {
  busy = on;
  ['copy', 'save', 'cancel'].forEach((id) => { $(id).disabled = on; });
}
async function copy() {
  if (busy || !base) return;
  lock(true);
  setMsg('Copiando…');
  const ok = await shot.copy(finalImage()).catch(() => false);
  if (!ok) { lock(false); setMsg('Não deu para copiar a imagem. Tente de novo.', true); }
  // copied: Hawk closes the window (and drops the capture)
}
async function save() {
  if (busy || !base) return;
  lock(true);
  setMsg('');
  const r = await shot.save(finalImage()).catch(() => null);
  if (r && r.ok) return; // saved: Hawk closes the window
  lock(false);
  if (!r || !r.cancel) setMsg((r && r.error) || 'Não deu para salvar a imagem.', true);
}
const cancel = () => shot.close();

$('copy').addEventListener('click', copy);
$('save').addEventListener('click', save);
$('cancel').addEventListener('click', cancel);
$('close').addEventListener('click', cancel);

// ---------------------------------------------------------------- the keyboard

window.addEventListener('keydown', (e) => {
  const ctrl = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  if (editing && e.target === editing.el) {
    // typing: the text box's own undo / redo first; Esc or Ctrl+Enter ends the box
    if (e.key === 'Escape' || (ctrl && e.key === 'Enter')) { e.preventDefault(); commitText(); return; }
    if (ctrl && key === 'z' && !e.shiftKey && editing.el.value === '') { e.preventDefault(); dropText(); buttons(); }
    return;
  }
  if (e.target.tagName === 'INPUT' && e.target.type !== 'range') return;
  if (shapeEdit && (e.key === 'Escape' || e.key === 'Enter')) { e.preventDefault(); commitShape(); return; }
  if (e.key === 'Escape') { e.preventDefault(); cancel(); return; }
  if (ctrl && key === 'z' && !e.shiftKey) { e.preventDefault(); undo(); return; }
  if (ctrl && (key === 'y' || (key === 'z' && e.shiftKey))) { e.preventDefault(); redo(); return; }
  if (ctrl && key === 'c') { e.preventDefault(); copy(); return; }
  if (ctrl && key === 's') { e.preventDefault(); save(); return; }
  if (!ctrl && !e.altKey) {
    if (key === 'l') setTool('pen');
    else if (key === 's') setTool('arrow');
    else if (key === 'r') setTool('rect');
    else if (key === 't') setTool('text');
  }
});

setTool('pen');
setColor(opt.color);
shot.onNew(load);
load();
