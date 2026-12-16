/* Hawk panel (src/renderer): the microphone muted by Ctrl+Alt+M ("mudo" right of the eyes) and the Bluetooth
   devices (src-tauri/src/devices.rs) shown under the closed notch, like the song (music.js):
   - one just connected: its name, kind and battery (when Windows gives it)
   - Ctrl+Alt+B: every connected device with its battery
   - a battery reaching 20%: red eyes and a "Bateria baixa" warning */

api.onMic(({ muted }) => island.classList.toggle('mic-muted', !!muted));

const BT_ICON = {
  fone: '<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="5" height="7" rx="2"/><rect x="16" y="14" width="5" height="7" rx="2"/>',
  mouse: '<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/>',
  teclado: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
  celular: '<rect x="6" y="2" width="12" height="20" rx="3"/><path d="M11 18h2"/>',
  outro: '<path d="m7 7 10 10-5 5V2l5 5L7 17"/>',
};
const BT_KIND = { fone: 'Fone', mouse: 'Mouse', teclado: 'Teclado', celular: 'Celular', outro: 'Bluetooth' };

function btRow(d, note) {
  const low = Number.isFinite(d.battery) && d.battery <= 20;
  const row = document.createElement('div');
  row.className = `bt-row${low ? ' low' : ''}`;
  const icon = document.createElement('span');
  icon.className = 'bt-icon';
  icon.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${BT_ICON[d.kind] || BT_ICON.outro}</svg>`;
  const text = document.createElement('span');
  text.className = 'bt-text';
  const name = document.createElement('b');
  name.className = 'ellipsis';
  name.textContent = d.name;
  const sub = document.createElement('small');
  sub.className = 'ellipsis';
  sub.textContent = note || BT_KIND[d.kind] || 'Bluetooth';
  text.append(name, sub);
  row.append(icon, text);
  if (Number.isFinite(d.battery)) {
    const bat = document.createElement('span');
    bat.className = 'bt-bat';
    bat.innerHTML = '<i><b></b></i>';
    bat.querySelector('b').style.width = `${Math.max(4, d.battery)}%`;
    bat.append(`${d.battery}%`);
    row.append(bat);
  }
  // Samsung Galaxy Buds: an icon button next to the battery that opens their settings (battery of each
  // earbud, noise control, equalizer); icon only, so the name keeps the room
  if (d.buds) {
    const set = document.createElement('button');
    set.className = 'bt-set';
    set.title = 'Ajustes dos Buds';
    set.setAttribute('aria-label', 'Ajustes dos Buds');
    set.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/></svg>';
    set.addEventListener('click', (e) => { e.stopPropagation(); endBt(); api.openBuds(d.id, d.name); });
    row.append(set);
  }
  return row;
}

let btTimer = null;
let btList = false; // the list on screen came from Ctrl+Alt+B (pressing it again closes it)
function showBt(rows, { alert = false, ms = 4500, list = false } = {}) {
  if (expanded || drag) return;
  endPeek(); // the song's peek gives way
  $('btPeek').replaceChildren(...rows);
  island.style.setProperty('--bt-rows', String(rows.length));
  island.classList.add('bt-peeking');
  island.classList.toggle('bt-alert', alert);
  btList = list;
  clearTimeout(btTimer);
  btTimer = setTimeout(endBt, ms);
}
function endBt() { clearTimeout(btTimer); btList = false; island.classList.remove('bt-peeking', 'bt-alert', 'pick-list'); }
// the mouse over the list keeps it open (to reach a device's button); it closes a moment after the mouse leaves
// (not while the Coletor de Cor is on: its live colour stays until a click or Esc, picker.js)
island.addEventListener('mouseenter', () => { if (island.classList.contains('bt-peeking')) clearTimeout(btTimer); });
island.addEventListener('mouseleave', () => {
  if (typeof pickerOn !== 'undefined' && (pickerOn || colorListOpen)) return; // picker.js: they close by their own rules
  if (typeof ocrOn !== 'undefined' && (ocrOn || textListOpen)) return; // ocr.js: the same
  if (island.classList.contains('bt-peeking')) { clearTimeout(btTimer); btTimer = setTimeout(endBt, 2500); }
});

api.onBtConnected((d) => showBt([btRow(d, `${BT_KIND[d.kind] || 'Bluetooth'} conectado`)]));
api.onBtLow((d) => showBt([btRow(d, 'Bateria baixa: carregue')], { alert: true, ms: 8000 }));
api.onBtShow((list) => {
  // Ctrl+Alt+B again while its list is open: close it now
  if (btList && island.classList.contains('bt-peeking')) { endBt(); return; }
  if (!list.length) {
    const none = document.createElement('div');
    none.className = 'bt-row bt-none';
    none.textContent = 'Nenhum dispositivo Bluetooth conectado';
    showBt([none], { ms: 2500, list: true });
    return;
  }
  showBt(list.slice(0, 4).map((d) => btRow(d)), { ms: 6000, list: true });
});
