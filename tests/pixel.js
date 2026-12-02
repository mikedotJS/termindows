// Pixel + motion parity: the Rust/WASM build against the reference mock-up (reference/index.html).
//
// Both pages run under a frozen clock (page.clock) and a seeded Math.random, receive the same input,
// and are captured at the same instants. JS-driven motion (spinner, install steps, paste, timers) is
// stepped with clock.runFor; CSS motion is sampled by pausing every animation at the same currentTime.
//
// Usage: node tests/pixel.js [baseUrl] [outDir]   (default http://127.0.0.1:8765, tests/out)

const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

const BASE = process.argv[2] || 'http://127.0.0.1:8765';
const OUT = process.argv[3] || path.join(__dirname, 'out');
const T0 = new Date('2026-12-01T22:30:00+01:00').getTime();
const FONT_CACHE = new Map();
const BUILDS = { ref: '/reference/index.html', rust: process.env.SELF ? '/reference/index.html' : '/dist-mockup/index.html', ...(process.env.RR ? { ref: '/dist-mockup/index.html' } : {}) };
// dist-mockup/ is the UI built with the `mockup` feature: the mock-up's scripted session, here
// compared with the reference mock-up. The shipped UI (dist/) never simulates; the terminal and
// realzsh suites compare it, on a real or scripted pseudo-terminal, with this mock-up build.

// ── minimal PNG decoder (8-bit RGB/RGBA, non-interlaced: what Chromium writes) ──
function decode(buf) {
  let p = 8, w, h, ct, idat = [];
  while (p < buf.length) {
    const len = buf.readUInt32BE(p), type = buf.toString('ascii', p + 4, p + 8), data = buf.subarray(p + 8, p + 8 + len);
    if (type === 'IHDR') { w = data.readUInt32BE(0); h = data.readUInt32BE(4); ct = data[9]; }
    if (type === 'IDAT') idat.push(data);
    p += 12 + len;
  }
  const bpp = ct === 6 ? 4 : 3, raw = zlib.inflateSync(Buffer.concat(idat)), stride = w * bpp, px = Buffer.alloc(h * stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)], src = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)), row = px.subarray(y * stride, (y + 1) * stride), up = y ? px.subarray((y - 1) * stride, y * stride) : null;
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? row[x - bpp] : 0, b = up ? up[x] : 0, c = up && x >= bpp ? up[x - bpp] : 0;
      let v = src[x];
      if (f === 1) v += a; else if (f === 2) v += b; else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) { const pp = a + b - c, pa = Math.abs(pp - a), pb = Math.abs(pp - b), pc = Math.abs(pp - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c; }
      row[x] = v & 255;
    }
  }
  return { w, h, bpp, px };
}
function diff(a, b) {
  if (a.equals(b)) return { n: 0 };
  const A = decode(a), B = decode(b);
  if (A.w !== B.w || A.h !== B.h) return { n: -1, size: `${A.w}x${A.h} vs ${B.w}x${B.h}` };
  let n = 0, box = [1e9, 1e9, -1, -1];
  for (let y = 0; y < A.h; y++) for (let x = 0; x < A.w; x++) {
    const i = (y * A.w + x) * A.bpp;
    if (A.px[i] !== B.px[i] || A.px[i + 1] !== B.px[i + 1] || A.px[i + 2] !== B.px[i + 2]) { n++; box = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)]; }
  }
  return { n, box };
}

const INIT = (seed) => {
  let s = seed >>> 0;
  Math.random = () => { s = (Math.imul(s, 1664525) + 1013904223) >>> 0; return s / 4294967296; };
  try { navigator.clipboard.writeText = () => Promise.resolve(); } catch (_) {}
};

async function open(browser, build, sc) {
  const ctx = await browser.newContext({ viewport: sc.vp || { width: 1440, height: 900 }, deviceScaleFactor: 1, colorScheme: sc.scheme || 'dark', timezoneId: 'Europe/Paris', locale: 'en-GB' });
  const page = await ctx.newPage();
  // Fonts: Google Fonts responses are cached in-process, so every page gets the same bytes instantly
  // and font-swap timing cannot differ between the two builds.
  await ctx.route(/fonts\.(googleapis|gstatic)\.com/, async (route) => {
    const url = route.request().url();
    if (!FONT_CACHE.has(url)) { const r = await route.fetch(); FONT_CACHE.set(url, { status: r.status(), headers: r.headers(), body: await r.body() }); }
    const c = FONT_CACHE.get(url);
    await route.fulfill({ status: c.status, headers: c.headers, body: c.body });
  });
  page.on('pageerror', (e) => console.log(`  [${build}] pageerror: ${e.message}`));
  page.on('console', (m) => { if (m.type() === 'warning' || m.type() === 'error') console.log(`  [${build}] console.${m.type()}: ${m.text()}`); });
  await page.clock.install({ time: T0 });
  await page.clock.pauseAt(T0);
  await page.addInitScript(INIT, 12345);
  if (process.env.STABLE_CSS) await page.addInitScript((css) => { document.addEventListener('DOMContentLoaded', () => { const st = document.createElement('style'); st.textContent = css; document.head.appendChild(st); }); }, process.env.STABLE_CSS);
  if (process.env.TRACE) await page.addInitScript(() => {
    window.__log = []; const r = Math.random; let n = 0; Math.random = () => { n++; return r(); };
    const st = window.setTimeout, si = window.setInterval;
    window.setTimeout = (f, ms, ...a) => { window.__log.push(`T${Math.round(ms * 1000) / 1000}@${Date.now() % 100000}#${n}`); return st(f, ms, ...a); };
    window.setInterval = (f, ms, ...a) => { window.__log.push(`I${ms}@${Date.now() % 100000}#${n}`); return si(f, ms, ...a); };
  });
  await page.addInitScript((store) => { for (const [k, v] of Object.entries(store)) localStorage.setItem(k, v); }, sc.storage || { 'termindows-setup': 'done' });
  await page.goto(BASE + BUILDS[build] + (sc.hash || ''));
  await page.waitForFunction(() => document.querySelector('#tabs .tab'), null, { timeout: 20000 });
  await page.evaluate(() => document.fonts.ready);
  return { ctx, page };
}

/** Captures until two consecutive frames match, so a half-finished paint never counts. */
async function stable(page, opts) {
  // Full repaint first: partial raster updates can leave sub-pixel AA on curved edges depending on
  // paint history, which says nothing about what the page renders.
  // Hiding the page drops focus, so the focused element is restored afterwards (no scroll).
  await page.evaluate(() => { window.__ae = document.activeElement; document.body.style.visibility = 'hidden'; });
  await page.waitForTimeout(50);
  await page.evaluate(() => { document.body.style.visibility = ''; const a = window.__ae; if (a && a !== document.body && a.isConnected && a.getClientRects().length) a.focus({ preventScroll: true }); });
  await page.waitForTimeout(50);
  let prev = await page.screenshot(opts);
  for (let i = 0; i < 6; i++) {
    await page.waitForTimeout(60);
    const cur = await page.screenshot(opts);
    if (cur.equals(prev)) return cur;
    prev = cur;
  }
  return prev;
}
const shot = (page) => stable(page, { animations: 'disabled', caret: 'hide' });
/** Pauses every CSS animation/transition at `t` ms, for mid-motion frames. */
const freeze = (page, t) => page.evaluate((t) => { for (const a of document.getAnimations()) { a.pause(); a.currentTime = t; } }, t);
const capFrozen = (page) => stable(page, { caret: 'hide' });

// Each scenario is a list of steps; a step is [label, async fn(page)] and a capture follows each step.
// Steps whose label starts with '~' are captured with CSS animations frozen at the given time.
const k = (key) => (p) => p.keyboard.press(key);
const type = (t) => (p) => p.keyboard.type(t);
const run = (ms) => (p) => p.clock.runFor(ms);
const click = (sel) => (p) => p.click(sel);
const SCEN = [
  { name: 'open', steps: [['initial', async () => {}]] },
  { name: 'claude-flow', steps: [
    ['answer-1', k('1')], ...Array.from({ length: 12 }, (_, i) => [`t+${(i + 1) * 120}`, run(120)]),
    ['run-to-bash-perm', run(1200)], ['bash-yes', k('1')], ...Array.from({ length: 30 }, (_, i) => [`b+${(i + 1) * 120}`, run(120)]),
    ['done', run(4000)], ['type-slash', type('/')], ['slash-down', k('ArrowDown')], ['esc-clear', async (p) => { await p.keyboard.press('Backspace'); }],
    ['shift-tab', k('Shift+Tab')], ['ask', async (p) => { await p.keyboard.type('explain this project'); await p.keyboard.press('Enter'); }],
    ...Array.from({ length: 25 }, (_, i) => [`e+${(i + 1) * 120}`, run(120)]), ['explained', run(3000)],
    ['help', async (p) => { await p.keyboard.type('/help'); await p.keyboard.press('Enter'); }], ['exit', async (p) => { await p.keyboard.type('/exit'); await p.keyboard.press('Enter'); }],
    ['git-status', async (p) => { await p.keyboard.type('git status'); await p.keyboard.press('Enter'); }],
  ] },
  { name: 'zsh', steps: [
    ['tab0', click('.tab[data-i="0"]')], ['suggest', type(' -l')], ['accept', k('ArrowRight')], ['run-ls', k('Enter')],
    ['typo', async (p) => { await p.keyboard.type('gti status'); }], ['typo-run', k('Enter')],
    ['tree', async (p) => { await p.keyboard.type('tree'); await p.keyboard.press('Enter'); }],
    ['complete', async (p) => { await p.keyboard.type('cd ~/Do'); await p.keyboard.press('Tab'); }], ['complete-menu', k('Tab')], ['complete-cycle', k('Tab')], ['cd', k('Enter')],
    ['hist-up', k('ArrowUp')], ['hist-up2', k('ArrowUp')], ['ctrl-c', k('Control+c')],
    ['help', async (p) => { await p.keyboard.type('help'); await p.keyboard.press('Enter'); }],
    ['history', async (p) => { await p.keyboard.type('history'); await p.keyboard.press('Enter'); }],
    ['touch', async (p) => { await p.keyboard.type('cd ~/projects/termindows'); await p.keyboard.press('Enter'); await p.keyboard.type('touch a.txt'); await p.keyboard.press('Enter'); await p.keyboard.type('git status'); await p.keyboard.press('Enter'); }],
    ['winget', async (p) => { await p.keyboard.type('winget search zsh'); await p.keyboard.press('Enter'); }],
    ['theme-light', async (p) => { await p.keyboard.type('theme light'); await p.keyboard.press('Enter'); }],
    ['~theme-fade-100', async (p) => freeze(p, 100)],
    ['theme-settled', run(300)],
    ['clear', k('Control+l')],
  ] },
  { name: 'settings', steps: [
    ['open', k('Control+,')], ['interact', click('[data-pg=interact]')], ['appear', click('[data-pg=appear]')], ['tile-light', click('[data-k=theme][data-v=light]')],
    ['schemes', click('[data-pg=schemes]')], ['render', click('[data-pg=render]')], ['actions', click('[data-pg=actions]')],
    ['zsh', click('[data-pg=p-zsh]')], ['cursor-block', click('[data-k=cursor][data-v=block]')], ['font16', click('[data-k=fontSize][data-v="16"]')],
    ['ps', click('[data-pg=p-ps]')], ['json', click('[data-pg=json]')], ['startup', click('[data-pg=startup]')], ['expand', click('[data-exp="Launch size"]')],
    ['search', async (p) => { await p.click('#sq'); await p.keyboard.type('paste'); }],
    ['save', async (p) => { await p.click('[data-sact=save]'); }], ['back-to-tab', click('.tab[data-i="2"]')],
  ] },
  { name: 'palette-menu', steps: [
    ['palette', k('Control+Shift+P')], ['filter', type('split')], ['pal-down', k('ArrowDown')], ['pal-run', k('Enter')],
    ['split-down', k('Alt+Shift+Minus')], ['move-left', k('Alt+ArrowLeft')], ['close-pane', k('Control+Shift+W')],
    ['menu', click('#palbtn')], ['menu-down', k('ArrowDown')], ['menu-close', k('Escape')],
    ['close-window', click('#closebtn')], ['close-cancel', click('#dlgno')],
  ] },
  { name: 'context-paste', steps: [
    ['tab0', click('.tab[data-i="0"]')], ['ctx', async (p) => { const b = await p.$('#out .blk:last-child'); const r = await b.boundingBox(); await p.mouse.click(r.x + 300, r.y + 60, { button: 'right' }); }],
    ['paste', click('#ctx [data-c=paste]')], ['paste-check', click('#pastechk')], ['paste-anyway', click('#pasteok')],
    ['p+350', run(350)], ['p+700', run(350)], ['toast', async (p) => { await p.keyboard.press('Control+Shift+C'); }],
  ] },
  { name: 'setup', storage: {}, steps: [
    ['welcome', async () => {}], ['shell', click('[data-ob=next]')], ['own', click('[data-obk=setup][data-v=own]')], ['minimal', click('[data-obk=setup][data-v=minimal]')],
    ['yours', click('[data-ob=next]')], ['theme-light', click('[data-obk=theme][data-v=light]')], ['~fade-0', async (p) => freeze(p, 0)], ['~fade-100', async (p) => freeze(p, 100)], ['~fade-250', async (p) => freeze(p, 250)], ['fs16', click('[data-obk=fs][data-v="16"]')],
    ['install', click('[data-ob=next]')], ...Array.from({ length: 16 }, (_, i) => [`i+${(i + 1) * 300}`, run(300)]),
    ['~ring-400', async (p) => freeze(p, 400)], ['finish', run(2000)], ['open', click('[data-ob=finish]')],
  ] },
  { name: 'claude-more', steps: [
    ['answer-1', k('1')], ['focus-right', k('Alt+ArrowRight')],
    ...Array.from({ length: 10 }, (_, i) => [`bg+${(i + 1) * 120}`, run(120)]),
    ['back-left', k('Alt+ArrowLeft')], ['to-perm', run(2000)], ['deny', k('Escape')],
    ['bang', async (p) => { await p.keyboard.type('!ls'); await p.keyboard.press('Enter'); }],
    ['init', async (p) => { await p.keyboard.type('/init'); await p.keyboard.press('Enter'); }], ['init-run', run(2600)], ['init-yes', k('1')], ['init-done', run(3000)],
    ['status', async (p) => { await p.keyboard.type('/status'); await p.keyboard.press('Enter'); }],
    ['cost', async (p) => { await p.keyboard.type('/cost'); await p.keyboard.press('Enter'); }],
    ['tests', async (p) => { await p.keyboard.type('run the tests'); await p.keyboard.press('Enter'); }], ['tests-perm', run(2000)], ['tests-yes', k('Enter')], ['tests-done', run(3000)],
    ['plan', async (p) => { await p.keyboard.press('Shift+Tab'); await p.keyboard.press('Shift+Tab'); }], ['plan-ask', async (p) => { await p.keyboard.type('add a flag'); await p.keyboard.press('Enter'); }],
    ['plan-mid', run(600)], ['interrupt', k('Escape')],
    ['drag', async (p) => { const d = await p.$('.pdiv'); const r = await d.boundingBox(); await p.mouse.move(r.x + 0.5, r.y + 200); await p.mouse.down(); await p.mouse.move(r.x - 150, r.y + 220, { steps: 4 }); await p.mouse.up(); }],
    ['ctx-split', async (p) => { await p.mouse.click(1000, 400, { button: 'right' }); }], ['ctx-split-down', click('#ctx [data-c=down]')],
  ] },
  { name: 'settings-discard', steps: [
    ['open', k('Control+,')], ['toggle', click('[data-ty=tog][data-k=startOnLogin]')], ['select', async (p) => { await p.selectOption('select[data-k=launchMode]', 'maximized'); }],
    ['discard', click('[data-sact=discard]')], ['zsh-name', async (p) => { await p.click('[data-pg=p-zsh]'); await p.click('input[data-k=zshName]'); await p.keyboard.type('-dev'); }],
    ['close-settings', async (p) => { await p.click('.tab.on [data-x]'); }],
  ] },
  { name: 'light-desktop', scheme: 'light', steps: [['initial', async () => {}], ['tab0', click('.tab[data-i="0"]')], ['palette', k('Control+Shift+P')]] },
  { name: 'mobile', vp: { width: 390, height: 844 }, scheme: 'light', steps: [
    ['initial', async () => {}], ['settings', k('Control+,')], ['appear', click('[data-pg=appear]')], ['tab0', click('.tab[data-i="0"]')],
  ] },
];

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  // Deterministic raster: software rendering on one thread, no partial raster, scrollers always
  // composited. Without these, Chromium occasionally varies anti-aliasing on curved edges run to run.
  const browser = await chromium.launch({ args: process.env.NO_DET ? [] : [
    '--disable-gpu', '--disable-gpu-compositing', '--disable-partial-raster', '--num-raster-threads=1',
    '--disable-threaded-scrolling', '--disable-threaded-animation', '--enable-prefer-compositing-to-lcd-text',
    '--force-color-profile=srgb',
  ] });
  let frames = 0, bad = 0;
  const only = process.env.ONLY;
  async function play(sc, report) {
    let bad = 0, n = 0;
    const ref = await open(browser, 'ref', sc), rs = await open(browser, 'rust', sc);
    for (const [label, fn] of sc.steps) {
      for (const x of [ref, rs]) await fn(x.page);
      if (process.env.PROBE) {
        const probe = () => { const t = document.querySelector('#term'), ae = document.activeElement; return JSON.stringify([t.scrollTop, t.scrollHeight, t.clientHeight, ae && (ae.id || ae.className), (document.querySelector('.split') || {}).style?.cssText]); };
        const [pa, pb] = await Promise.all([ref, rs].map((x) => x.page.evaluate(probe)));
        console.log(`  probe ${label}: ${pa === pb ? 'same ' + pa : 'ref ' + pa + ' | rust ' + pb}`);
      }
      if (process.env.TRACE) {
        const [la, lb] = await Promise.all([ref, rs].map((x) => x.page.evaluate(() => window.__log.splice(0).join(' '))));
        console.log(`  trace ${label}:\n    ref  ${la}\n    rust ${lb}`);
      }
      const frozen = label.startsWith('~');
      const cap = (x) => (frozen ? capFrozen(x.page) : shot(x.page));
      let [a, b] = await Promise.all([ref, rs].map(cap));
      n++;
      let d = diff(a, b);
      if (d.n !== 0) {
        // A real difference survives a second, independent capture; raster noise does not.
        [a, b] = await Promise.all([ref, rs].map(cap));
        d = diff(a, b);
      }
      const name = `${sc.name}--${label.replace(/[^\w+-]/g, '_')}`;
      if (d.n !== 0) {
        bad++;
        if (report) {
          fs.writeFileSync(path.join(OUT, name + '.ref.png'), a); fs.writeFileSync(path.join(OUT, name + '.rust.png'), b);
          console.log(`✗ ${sc.name} / ${label}: ${d.n < 0 ? d.size : d.n + ' px, box ' + d.box}`);
        }
      } else {
        if (report) console.log(`✓ ${sc.name} / ${label}`);
        if (process.env.SAVE) fs.writeFileSync(path.join(OUT, name + '.png'), b);
      }
    }
    await ref.ctx.close(); await rs.ctx.close();
    return { bad, n };
  }
  // Warm-up: the first page a cold browser paints can carry raster noise, so one of each is thrown away.
  for (const b of ['ref', 'rust']) { const w = await open(browser, b, { name: 'warmup' }); await shot(w.page); await w.ctx.close(); }
  for (const sc of SCEN.filter((s) => !only || only.split(',').includes(s.name))) {
    // Strict by default: every frame must match on the first capture. RETRY=1 replays a failing
    // scenario once from scratch (useful on an overloaded machine).
    let r = await play(sc, !process.env.RETRY);
    if (r.bad && process.env.RETRY) { console.log(`  ${sc.name}: ${r.bad} frame(s) differed, replaying from scratch`); r = await play(sc, true); }
    else console.log(`✓ ${sc.name}: ${r.n} frames`);
    frames += r.n; bad += r.bad;
  }
  await browser.close();
  console.log(`\n${frames - bad}/${frames} frames identical`);
  process.exit(bad ? 1 : 0);
})();
