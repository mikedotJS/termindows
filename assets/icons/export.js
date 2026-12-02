// Exports the chosen app icon (A · Prompt) for the builds:
//   crates/desktop/icons/termindows.ico     16-256 px, PNG entries (Windows exe resource)
//   crates/desktop/icons/termindows-128.rgba raw RGBA, the window icon on Linux
//   web/favicon.svg                          the web build's favicon
// 16-32 px come from the 32 px master, larger sizes from the 1024 master.
// Usage: python3 assets/icons/build.py && node assets/icons/export.js   (needs playwright)
const { chromium } = require('playwright'); const fs = require('fs'); const path = require('path');
const root = path.join(__dirname, '..', '..');
const NAME = 'a-prompt';
const svg = s => fs.readFileSync(path.join(__dirname, `${NAME}-${s <= 32 ? 32 : 1024}.svg`), 'utf8');
const SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
(async () => {
  const b = await chromium.launch(); const p = await b.newPage();
  const out = {};
  for (const s of SIZES.concat([128])) {
    out[s] = await p.evaluate(async ([src, s]) => {
      const img = new Image(); img.src = 'data:image/svg+xml;base64,' + btoa(src); await img.decode();
      const c = document.createElement('canvas'); c.width = c.height = s;
      const g = c.getContext('2d'); g.imageSmoothingQuality = 'high'; g.drawImage(img, 0, 0, s, s);
      return { png: c.toDataURL('image/png').split(',')[1], rgba: Array.from(g.getImageData(0, 0, s, s).data) };
    }, [svg(s), s]);
  }
  await b.close();
  // .ico: ICONDIR + ICONDIRENTRY per size + PNG payloads
  const pngs = SIZES.map(s => Buffer.from(out[s].png, 'base64'));
  const head = Buffer.alloc(6 + 16 * SIZES.length);
  head.writeUInt16LE(0, 0); head.writeUInt16LE(1, 2); head.writeUInt16LE(SIZES.length, 4);
  let off = head.length;
  SIZES.forEach((s, i) => {
    const e = 6 + 16 * i;
    head.writeUInt8(s >= 256 ? 0 : s, e); head.writeUInt8(s >= 256 ? 0 : s, e + 1);
    head.writeUInt16LE(1, e + 4); head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(pngs[i].length, e + 8); head.writeUInt32LE(off, e + 12);
    off += pngs[i].length;
  });
  const dir = path.join(root, 'crates', 'desktop', 'icons');
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'termindows.ico'), Buffer.concat([head, ...pngs]));
  fs.writeFileSync(path.join(dir, 'termindows-128.rgba'), Buffer.from(out[128].rgba));
  fs.writeFileSync(path.join(root, 'web', 'favicon.svg'), svg(32));
  console.log('icons exported');
})();
