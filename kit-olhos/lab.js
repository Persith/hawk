/* the lab: loads every theme in eyes/temas.js, and drives the notch the way the Hawk does (classes and
   data-claude on #island, data-edge and classes on body, --eye / --nh / --nw), so a theme that works here
   works in the Hawk. */
const $ = (id) => document.getElementById(id);
const island = $('island');

// ---- load the themes (link + script for each id), then fill the list
function loadTheme(id) {
  return new Promise((done) => {
    const css = document.createElement('link');
    css.rel = 'stylesheet';
    css.href = `eyes/${id}/theme.css`;
    document.head.append(css);
    const js = document.createElement('script');
    js.src = `eyes/${id}/theme.js`;
    js.onload = done;
    js.onerror = () => { console.error(`tema ${id}: eyes/${id}/theme.js não carregou`); done(); };
    document.body.append(js);
  });
}
(async () => {
  for (const id of window.HAWK_EYE_THEMES) await loadTheme(id);
  const sel = $('theme');
  HawkEyes.list().forEach((t) => sel.append(new Option(`${t.name}${t.colorable ? '  (cor ajustável)' : ''}`, t.id)));
  const start = new URLSearchParams(location.search).get('tema') || localStorage.getItem('lab-tema') || 'padrao';
  sel.value = HawkEyes.list().some((t) => t.id === start) ? start : 'padrao';
  const apply = () => {
    HawkEyes.setTheme(sel.value);
    localStorage.setItem('lab-tema', sel.value);
    const colorable = HawkEyes.list().find((t) => t.id === sel.value).colorable;
    $('eyeColor').disabled = !colorable;
    $('colorNote').textContent = colorable ? '' : 'desativada neste tema';
  };
  sel.addEventListener('change', apply);
  apply();
})();

// ---- Claude / Antigravity
document.querySelectorAll('input[name="mood"]').forEach((r) => r.addEventListener('change', () => { island.dataset.claude = r.value; }));
// ---- classes on #island
document.querySelectorAll('[data-class]').forEach((c) => c.addEventListener('change', () => island.classList.toggle(c.dataset.class, c.checked)));
const pick = () => {
  island.classList.toggle('picking', $('picking').checked);
  if ($('picking').checked) island.style.setProperty('--eye', $('pickColor').value); else island.style.removeProperty('--eye');
};
$('picking').addEventListener('change', pick);
$('ccDone').addEventListener('change', () => { island.dataset.cc = $('ccDone').checked ? 'done' : 'idle'; });
$('pickColor').addEventListener('input', pick);
// ---- body
document.querySelectorAll('[data-body]').forEach((c) => c.addEventListener('change', () => document.body.classList.toggle(c.dataset.body, c.checked)));
$('bottom').addEventListener('change', () => { document.body.dataset.edge = $('bottom').checked ? 'bottom' : 'top'; });
// ---- sizes and colour
const size = (k) => { const v = $(k).value; $(`${k}Out`).textContent = v; document.documentElement.style.setProperty(`--${k}`, `${v}px`); };
['nh', 'nw'].forEach((k) => $(k).addEventListener('input', () => size(k)));
$('eyeColor').addEventListener('input', () => document.documentElement.style.setProperty('--eye', $('eyeColor').value));
$('zoom').addEventListener('change', () => $('stage').classList.toggle('zoom', $('zoom').checked));
$('stage').classList.toggle('zoom', $('zoom').checked);

// ---- what the Hawk does not measure yet
const extras = () => {
  const mode = $('audioMode').value;
  HawkEyes.setExtras({
    online: !document.querySelector('[data-extra="offline"]').checked,
    cpuBusy: document.querySelector('[data-extra="cpuBusy"]').checked,
    focus: document.querySelector('[data-extra="focus"]').checked,
    idleSeconds: Number($('idle').value),
    audioLevel: mode === 'null' ? null : mode === 'slider' ? Number($('audio').value) / 100 : beatLevel,
  });
  $('idleOut').textContent = $('idle').value;
};
document.querySelectorAll('[data-extra], #idle, #audio, #audioMode').forEach((el) => el.addEventListener('input', extras));
document.querySelectorAll('[data-extra], #audioMode').forEach((el) => el.addEventListener('change', extras));
// "batida automática": a 120 bpm kick, so a theme can be tested against a moving bass level
let beatLevel = 0;
setInterval(() => {
  if ($('audioMode').value !== 'beat') return;
  const t = (performance.now() / 500) % 1;
  beatLevel = Math.max(0, 1 - t * 3) * 0.9 + 0.1 * Math.random();
  extras();
}, 33);

// ---- events by hand, and the mouse (the Hawk sends the cursor from anywhere on the screen; here, the page)
document.querySelectorAll('[data-emit]').forEach((b) => b.addEventListener('click', () => HawkEyes.emit(b.dataset.emit, { kind: 'attention' })));
addEventListener('mousemove', (e) => HawkEyes.mouse(e.clientX, e.clientY));
