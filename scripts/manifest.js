// Linux post-build / pre-bundle hook called by tauri.linux.conf.json.
// Prepares/verifies bundled Linux helper resources without PowerShell.
const fs = require('fs');
const path = require('path');

const extDir = path.join(__dirname, '..', 'src-tauri', 'linux', 'gnome-extension');
const metaPath = path.join(extDir, 'metadata.json');
if (!fs.existsSync(metaPath)) {
  console.error(`manifest.js: missing GNOME extension metadata at ${metaPath}`);
  process.exit(1);
}
const desktopPath = path.join(__dirname, '..', 'src-tauri', 'linux', 'hawk.desktop');
if (!fs.existsSync(desktopPath)) {
  console.error(`manifest.js: missing desktop template at ${desktopPath}`);
  process.exit(1);
}
const udevPath = path.join(__dirname, '..', 'src-tauri', 'linux', '70-hawk.rules');
if (!fs.existsSync(udevPath)) {
  console.error(`manifest.js: missing udev rules at ${udevPath}`);
  process.exit(1);
}
for (const f of ['71-hawk-kvm.rules', 'postinst', 'postrm']) {
  const p = path.join(__dirname, '..', 'src-tauri', 'linux', f);
  if (!fs.existsSync(p)) {
    console.error(`manifest.js: missing Linux bundle helper at ${p}`);
    process.exit(1);
  }
}
for (const lfFile of ['postinst', 'postrm', '70-hawk.rules', '71-hawk-kvm.rules', 'hawk.desktop']) {
  const p = path.join(__dirname, '..', 'src-tauri', 'linux', lfFile);
  const raw = fs.readFileSync(p, 'utf8');
  if (raw.includes('\r\n')) {
    fs.writeFileSync(p, raw.replace(/\r\n/g, '\n'), 'utf8');
  }
}
console.log('manifest.js (Linux): resources verified.');
