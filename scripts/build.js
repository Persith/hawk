// "npm run build": tauri build, cross-platform (Windows NSIS + Linux AppImage/.deb):
// - On Windows:
//   - Rust's build folder is %LOCALAPPDATA%\hawk-build (outside OneDrive).
//   - MinGW's windres does not accept accents in paths: creates/reuses an NTFS junction in %USERPROFILE%\hawk.
// - On Linux:
//   - Rust's build folder is $XDG_CACHE_HOME/hawk-build (or ~/.cache/hawk-build).
//   - Updater key sits in ~/.hawk-chaves/hawk-updater.key (same layout as %USERPROFILE%\.hawk-chaves).
const { spawnSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const isWin = process.platform === 'win32';
const root = path.join(__dirname, '..');
let cwd = root;

if (isWin && /[^\x00-\x7f]/.test(fs.realpathSync(root))) {
  const real = fs.realpathSync(root).toLowerCase();
  const candidates = ['hawk', 'hawk-projeto'].map((n) => path.join(process.env.USERPROFILE || os.homedir(), n));
  for (const j of candidates) {
    if (fs.existsSync(j)) {
      if (fs.realpathSync(j).toLowerCase() === real) { cwd = j; break; }
      continue;
    }
    fs.symlinkSync(root, j, 'junction');
    console.log(`Junção criada para compilar sem acentos: ${j}`);
    cwd = j;
    break;
  }
  if (cwd === root) console.warn('Aviso: a pasta tem acento e não deu para criar a junção; o build pode falhar no windres.');
}

if (isWin) {
  process.env.CARGO_TARGET_DIR = path.join(process.env.LOCALAPPDATA || os.homedir(), 'hawk-build');
} else {
  const cacheHome = process.env.XDG_CACHE_HOME || path.join(os.homedir(), '.cache');
  process.env.CARGO_TARGET_DIR = path.join(cacheHome, 'hawk-build');
  if (!fs.existsSync('/dev/fuse') && !process.env.APPIMAGE_EXTRACT_AND_RUN) {
    process.env.APPIMAGE_EXTRACT_AND_RUN = '1';
  }
}

const args = ['tauri', 'build'];
const homeDir = isWin ? (process.env.USERPROFILE || os.homedir()) : os.homedir();
const key = path.join(homeDir, '.hawk-chaves', 'hawk-updater.key');
if (fs.existsSync(key)) {
  process.env.TAURI_SIGNING_PRIVATE_KEY = fs.readFileSync(key, 'utf8').trim();
  process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD || '';
} else {
  console.warn(`Sem a chave de atualização (${key}): o instalador sai sem assinatura e não pode ser publicado como atualização.`);
  const cfg = JSON.stringify({ bundle: { createUpdaterArtifacts: false } });
  args.push('--config', isWin ? JSON.stringify(cfg) : cfg);
}
const r = spawnSync('npx', args, { stdio: 'inherit', shell: isWin, cwd });
process.exit(r.status === null ? 1 : r.status);
