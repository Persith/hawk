// "npm run instalador": after "tauri build", copies installer artifacts to the project folder:
// - Windows: "Instalação Hawk.exe" (NSIS)
// - Linux:   "Hawk_<version>_amd64.AppImage" + "Hawk_<version>_amd64.deb"
const fs = require('fs');
const os = require('os');
const path = require('path');

const root = path.join(__dirname, '..');
const { version } = require(path.join(root, 'package.json'));

function findFirstMatch(dir, exts) {
  if (!fs.existsSync(dir)) return null;
  for (const name of fs.readdirSync(dir)) {
    if (exts.some((ext) => name.endsWith(ext) && name.includes(version))) {
      return path.join(dir, name);
    }
  }
  return null;
}

if (process.platform === 'win32') {
  const built = path.join(process.env.LOCALAPPDATA, 'hawk-build', 'release', 'bundle', 'nsis', `Hawk_${version}_x64-setup.exe`);
  const out = path.join(root, 'Instalação Hawk.exe');

  if (!fs.existsSync(built)) {
    console.error(`Não achei ${built}. Rode "npm run build" antes.`);
    process.exit(1);
  }
  fs.copyFileSync(built, out);
  console.log(`Pronto: ${path.basename(out)} (${(fs.statSync(out).size / 1024 / 1024).toFixed(1)} MB, Hawk ${version})`);
} else {
  const cacheHome = process.env.XDG_CACHE_HOME || path.join(os.homedir(), '.cache');
  const bundleDir = path.join(cacheHome, 'hawk-build', 'release', 'bundle');
  const appImageSrc = findFirstMatch(path.join(bundleDir, 'appimage'), ['.AppImage']);
  const debSrc = findFirstMatch(path.join(bundleDir, 'deb'), ['.deb']);

  if (!appImageSrc && !debSrc) {
    console.error(`Nenhum pacote encontrado em ${bundleDir}. Rode "npm run build" antes.`);
    process.exit(1);
  }

  if (appImageSrc) {
    const outApp = path.join(root, `Hawk_${version}_amd64.AppImage`);
    fs.copyFileSync(appImageSrc, outApp);
    fs.chmodSync(outApp, 0o755);
    console.log(`Pronto: ${path.basename(outApp)} (${(fs.statSync(outApp).size / 1024 / 1024).toFixed(1)} MB, Hawk ${version})`);
  }
  if (debSrc) {
    const outDeb = path.join(root, `Hawk_${version}_amd64.deb`);
    fs.copyFileSync(debSrc, outDeb);
    console.log(`Pronto: ${path.basename(outDeb)} (${(fs.statSync(outDeb).size / 1024 / 1024).toFixed(1)} MB, Hawk ${version})`);
  }
}
