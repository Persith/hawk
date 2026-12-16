/* Hawk · Galaxy Buds: battery of each earbud and the case, noise control, ambient sound and equalizer.
   Everything comes from src-tauri/src/buds.rs ("buds-state"); the buttons send the change and show it right away.
   Noise control on the Buds is one mode at a time: 0 off, 1 noise cancelling, 2 ambient sound. */
const $ = (id) => document.getElementById(id);

function bat(id, v) {
  const el = $(id);
  const has = Number.isFinite(v);
  el.classList.toggle('none', !has);
  el.classList.toggle('low', has && v <= 20);
  el.querySelector('.val b').textContent = has ? `${v}%` : '—';
  el.querySelector('.mini u').style.width = `${has ? v : 0}%`;
}

function render(s) {
  if (!s) return;
  $('name').textContent = s.name || 'Galaxy Buds';
  const st = $('status');
  const text = { connecting: 'Conectando…', connected: 'Conectado', error: 'Não conectou' }[s.status] || 'Desconectado';
  st.className = s.status === 'connected' ? 'ok' : s.status === 'connecting' ? '' : 'bad';
  $('statusText').textContent = text;
  const live = s.status === 'connected';
  $('main').classList.toggle('off', !live);
  const msg = $('msg');
  msg.hidden = live || s.status === 'connecting';
  msg.textContent = s.status === 'error'
    ? 'Não foi possível abrir a conexão de ajustes com os Buds. Confira se eles estão conectados a este PC e fora do estojo, e se o app Galaxy Buds (ou outro) não está usando essa conexão.'
    : 'A conexão com os Buds caiu. Feche e abra de novo pelo Ctrl+Alt+B.';

  bat('batL', s.battery_l);
  bat('batR', s.battery_r);
  bat('batC', s.battery_case);
  $('batC').hidden = s.family === 'legacy'; // the first Galaxy Buds don't report the case
  document.querySelector('.sep').hidden = s.family === 'legacy';

  // Cancelamento Ativo / Desativado (only on pairs with noise cancelling); Som Ambiente on pairs that have it
  $('seg').hidden = !s.can_anc;
  document.querySelector('[data-noise="1"]').classList.toggle('on', s.noise === 1);
  document.querySelector('[data-noise="0"]').classList.toggle('on', s.noise === 0 || s.noise === 2);
  $('ambRow').hidden = !s.can_ambient;
  const amb = s.noise === 2;
  $('ambient').setAttribute('aria-checked', String(amb));
  $('ambState').textContent = amb ? 'Ativado' : 'Desativado';
  document.querySelectorAll('[data-eq]').forEach((b) => b.classList.toggle('on', Number(b.dataset.eq) === s.eq));
}

document.querySelectorAll('[data-noise]').forEach((b) => b.addEventListener('click', () => buds.noise(Number(b.dataset.noise))));
document.querySelectorAll('[data-eq]').forEach((b) => b.addEventListener('click', () => buds.eq(Number(b.dataset.eq))));
$('ambient').addEventListener('click', () => buds.ambient($('ambient').getAttribute('aria-checked') !== 'true'));
$('close').addEventListener('click', () => buds.close());
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.preventDefault(); buds.close(); } });

buds.onState(render);
buds.state().then(render);
