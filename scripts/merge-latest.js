// Merges Linux platform update entries (`linux-x86_64` and `linux-x86_64-deb`) into an existing
// `latest.json` manifest (created by `publicar.ps1` on Windows) without disturbing Windows keys.
const fs = require('fs');
const assert = require('assert');

function mergeLatestJson(baseManifest, linuxPlatforms) {
  if (!baseManifest || typeof baseManifest !== 'object') {
    throw new Error('Manifesto base inválido');
  }
  const existingPlatforms =
    baseManifest.platforms && typeof baseManifest.platforms === 'object'
      ? baseManifest.platforms
      : {};

  return {
    ...baseManifest,
    platforms: {
      ...existingPlatforms,
      ...linuxPlatforms,
    },
  };
}

function runSelfTest() {
  const winManifest = {
    version: '2.1.12',
    notes: 'Correções Windows + Linux',
    pub_date: '2026-12-02T12:00:00Z',
    platforms: {
      'windows-x86_64': {
        signature: 'WIN_SIG_PRIMARY',
        url: 'https://github.com/Persith/hawk-releases/releases/download/v2.1.12/Hawk_2.1.12_x64-setup.exe',
      },
      'windows-x86_64-nsis': {
        signature: 'WIN_SIG_NSIS',
        url: 'https://github.com/Persith/hawk-releases/releases/download/v2.1.12/Hawk_2.1.12_x64-setup.exe',
      },
    },
  };

  const merged = mergeLatestJson(winManifest, {
    'linux-x86_64': {
      signature: 'LINUX_APPIMAGE_SIG',
      url: 'https://github.com/Persith/hawk-releases/releases/download/v2.1.12/Hawk_2.1.12_amd64.AppImage',
    },
    'linux-x86_64-deb': {
      signature: 'LINUX_DEB_SIG',
      url: 'https://github.com/Persith/hawk-releases/releases/download/v2.1.12/Hawk_2.1.12_amd64.deb',
    },
  });

  assert.strictEqual(merged.version, '2.1.12');
  assert.strictEqual(merged.notes, winManifest.notes);
  assert.strictEqual(merged.pub_date, winManifest.pub_date);
  assert.deepStrictEqual(merged.platforms['windows-x86_64'], winManifest.platforms['windows-x86_64']);
  assert.deepStrictEqual(merged.platforms['windows-x86_64-nsis'], winManifest.platforms['windows-x86_64-nsis']);
  assert.strictEqual(merged.platforms['linux-x86_64'].signature, 'LINUX_APPIMAGE_SIG');
  assert.strictEqual(merged.platforms['linux-x86_64-deb'].signature, 'LINUX_DEB_SIG');
  console.log('merge-latest.js self-test OK (Windows keys preserved intact)');
}

if (require.main === module) {
  const args = process.argv.slice(2);
  if (args.includes('--test')) {
    runSelfTest();
    process.exit(0);
  }
  const getArg = (flag) => {
    const idx = args.indexOf(flag);
    return idx >= 0 && idx + 1 < args.length ? args[idx + 1] : null;
  };
  const basePath = getArg('--base');
  const outPath = getArg('--out');
  const appUrl = getArg('--appimage-url');
  const appSig = getArg('--appimage-sig');
  const debUrl = getArg('--deb-url');
  const debSig = getArg('--deb-sig');
  if (!basePath || !outPath || !appUrl || !appSig || !debUrl || !debSig) {
    console.error('Usage: merge-latest.js --base <in.json> --out <out.json> --appimage-url <u> --appimage-sig <s> --deb-url <u> --deb-sig <s>');
    process.exit(1);
  }
  const base = JSON.parse(fs.readFileSync(basePath, 'utf8'));
  const merged = mergeLatestJson(base, {
    'linux-x86_64': { signature: appSig.trim(), url: appUrl },
    'linux-x86_64-deb': { signature: debSig.trim(), url: debUrl },
  });
  fs.writeFileSync(outPath, JSON.stringify(merged, null, 2) + '\n', 'utf8');
}

module.exports = { mergeLatestJson };
