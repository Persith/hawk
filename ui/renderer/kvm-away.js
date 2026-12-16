/* Hawk panel (src/renderer): while this PC's mouse is on the other PC (Compartilhamento de Mouse,
   src-tauri/src/kvm), the notch grows with a notice under it, like the Coletor de texto's hint, saying how to get
   the mouse back. It stays the whole time the mouse is away and goes when it comes back (or the link drops).
   Uses devices.js's showBt / endBt and picker.js's textBlock. */

let kvmAway = false;
let kvmAwayName = '';
let kvmAwayTimer = null;

const KVM_MOUSE_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/></svg>';

function showKvmAway() {
  const icon = document.createElement('span');
  icon.className = 'bt-icon kvm-icon';
  icon.innerHTML = KVM_MOUSE_ICON;
  const row = document.createElement('div');
  row.className = 'bt-row';
  const where = kvmAwayName ? `Mouse em ${kvmAwayName}` : 'Mouse no outro computador';
  row.append(icon, textBlock(where, 'Ctrl + Alt + Esc traz ele de volta a qualquer hora'));
  showBt([row], { ms: 24 * 60 * 60 * 1000 });
}

api.onKvmControl && api.onKvmControl((p) => {
  const away = !!p && p.state === 'controlling';
  if (away === kvmAway) return;
  kvmAway = away;
  clearInterval(kvmAwayTimer);
  if (away) {
    kvmAwayName = (p && p.name) || '';
    if (expanded) setExpanded(false);
    showKvmAway();
    // another notice (a song, a device) may take the space for a moment: put this one back when it ends
    kvmAwayTimer = setInterval(() => { if (!island.classList.contains('bt-peeking')) showKvmAway(); }, 1500);
  } else {
    endBt();
  }
});
