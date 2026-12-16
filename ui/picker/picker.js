/* The Coletor de Cor magnifier: draws the n x n pixels around the mouse that src-tauri/src/picker.rs sends with
   every "picker" event, each as a square, the middle one (the colour that a click takes) outlined. */
const canvas = document.getElementById('c');
const ctx = canvas.getContext('2d');
const SIZE = canvas.width;

function draw(p) {
  const n = p.n || 0;
  if (!n || !p.px || p.px.length < n * n) return;
  const cell = SIZE / n;
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      ctx.fillStyle = p.px[y * n + x];
      ctx.fillRect(Math.floor(x * cell), Math.floor(y * cell), Math.ceil(cell), Math.ceil(cell));
    }
  }
  // a faint grid, so each pixel reads as one
  ctx.strokeStyle = 'rgba(0, 0, 0, 0.18)';
  ctx.lineWidth = 1;
  for (let i = 1; i < n; i++) {
    const v = Math.round(i * cell) + 0.5;
    ctx.beginPath(); ctx.moveTo(v, 0); ctx.lineTo(v, SIZE); ctx.stroke();
    ctx.beginPath(); ctx.moveTo(0, v); ctx.lineTo(SIZE, v); ctx.stroke();
  }
  // the pixel the click takes: white outline with a dark edge, readable on any colour
  const m = Math.floor(n / 2);
  const x0 = Math.round(m * cell);
  const s = Math.round(cell);
  ctx.lineWidth = 3; ctx.strokeStyle = 'rgba(0, 0, 0, 0.75)'; ctx.strokeRect(x0 + 0.5, x0 + 0.5, s - 1, s - 1);
  ctx.lineWidth = 1.5; ctx.strokeStyle = '#fff'; ctx.strokeRect(x0 + 0.5, x0 + 0.5, s - 1, s - 1);
  document.getElementById('chip').style.background = p.hex;
  document.getElementById('hex').textContent = p.hex;
  document.getElementById('zoom').textContent = `${p.zoom}x`;
}

window.__TAURI__.event.listen('picker', (e) => { if (e.payload && e.payload.on) draw(e.payload); });
