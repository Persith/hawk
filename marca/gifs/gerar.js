// Gera o GIF de uma cena: node gerar.js <cena.html> <saida.gif>
// Cenas com render(t) viram quadros exatos; cenas com REALTIME (o painel real dentro, ia.html) são gravadas em tempo real.
// Precisa de puppeteer-core, gifenc e pngjs (instalados fora do projeto; aponte NODE_PATH para eles) e do Chrome.
const path = require('path');
const fs = require('fs');
const { pathToFileURL } = require('url');
const puppeteer = require('puppeteer-core');
const { GIFEncoder, quantize, applyPalette } = require('gifenc');
const { PNG } = require('pngjs');

const FPS = 12.5; // 80 ms por quadro
const W = 800, H = 450;
// "cena.html#algo": the part after # picks a variant inside the scene (ia.html#claude)
const [sceneFile, sceneHash] = process.argv[2].split('#');
const scene = path.resolve(sceneFile);
const out = process.argv[3];
const CHROME = path.join('C:', 'Program Files', 'Google', 'Chrome', 'Application', 'chrome.exe');

(async () => {
  const browser = await puppeteer.launch({ executablePath: CHROME, headless: true, args: ['--force-device-scale-factor=1'] });
  const page = await browser.newPage();
  await page.setViewport({ width: W, height: H, deviceScaleFactor: 1 });
  await page.evaluateOnNewDocument(() => { window.__frames = true; });
  await page.goto(pathToFileURL(scene).href + (sceneHash ? '#' + sceneHash : ''));
  await page.evaluate(() => document.fonts.ready);
  const dur = await page.evaluate(() => window.DUR);
  const realtime = await page.evaluate(() => !!window.REALTIME);
  const frames = [];
  const delays = [];
  const shot = async () => PNG.sync.read(Buffer.from(await page.screenshot({ type: 'png', optimizeForSpeed: true, clip: { x: 0, y: 0, width: W, height: H } }))).data;
  if (realtime) {
    // the real panel animates by itself: wait for it to load, start the scene and grab frames as fast as they come
    await page.waitForFunction(() => window.hawkReady, { timeout: 30000 });
    await page.evaluate(() => window.start());
    const t0 = Date.now();
    let last = t0;
    while (Date.now() - t0 < dur * 1000) {
      frames.push(await shot());
      const now = Date.now();
      delays.push(Math.max(20, now - last));
      last = now;
    }
    delays.push(delays.shift()); // each frame shows until the next one was taken
  } else {
    const n = Math.round(dur * FPS);
    for (let i = 0; i < n; i++) {
      await page.evaluate((t) => window.render(t), i / FPS);
      frames.push(await shot());
      delays.push(1000 / FPS);
    }
  }
  await browser.close();
  const n = frames.length;

  // one palette for every frame (no colour flicker), built from frames spread over the animation
  const sample = new Uint8Array(W * H * 4 * 8);
  for (let k = 0; k < 8; k++) sample.set(frames[Math.floor((k * frames.length) / 8)], k * W * H * 4);
  const palette = quantize(sample, 255);
  // the flat colours of the scene come out exact: the nearest palette slot is set to them
  for (const key of [[14, 14, 14], [36, 87, 197]]) {
    let best = 0, bestD = Infinity;
    palette.forEach((c, i) => { const d = (c[0] - key[0]) ** 2 + (c[1] - key[1]) ** 2 + (c[2] - key[2]) ** 2; if (d < bestD) { bestD = d; best = i; } });
    palette[best] = key;
  }
  const CLEAR = palette.length; // an extra slot: "same as the previous frame" (most of each frame), keeps the file small
  palette.push([0, 0, 0]);
  const gif = GIFEncoder();
  let prev = null;
  frames.forEach((rgba, f) => {
    const idx = applyPalette(rgba, palette.slice(0, CLEAR));
    let px = idx;
    if (prev) {
      px = new Uint8Array(idx.length);
      for (let p = 0; p < idx.length; p++) px[p] = idx[p] === prev[p] ? CLEAR : idx[p];
    }
    gif.writeFrame(px, W, H, { palette, delay: delays[f], transparent: !!prev, transparentIndex: CLEAR, dispose: 1 });
    prev = idx;
  });
  gif.finish();
  fs.writeFileSync(out, gif.bytes());
  console.log(`${out}: ${n} quadros, ${(gif.bytes().length / 1024 / 1024).toFixed(2)} MB`);
})();
