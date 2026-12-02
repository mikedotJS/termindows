// The real terminal against the mock-up, pixel for pixel.
//
// Page A is the web build: the simulated zsh draws each command's block. Page B is the same build in
// desktop-app mode (`window.ipc` present), where every pane is a real terminal: a fake host answers
// the app's IPC exactly like crates/desktop does, and plays the bytes a zsh with termindows' shell
// integration writes to its pseudo-terminal (bracketed paste, line echo, the 6973 marks, a prompt,
// ANSI colours). Everything B shows therefore went through the from-scratch emulator
// (crates/vt) and the block renderer; the two panes must be identical after every command.
//
// Usage: node tests/terminal.js [baseUrl] [outDir]

const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

const BASE = process.argv[2] || 'http://127.0.0.1:8765';
const OUT = process.argv[3] || path.join(__dirname, 'out-terminal');
const T0 = new Date('2026-12-01T22:30:00+01:00').getTime();
const FONT_CACHE = new Map();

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

// The simulated shell's command list, so both builds highlight the same words.
const CMDS = (() => {
  const src = fs.readFileSync(path.join(__dirname, '../crates/ui/src/app.rs'), 'utf8');
  const m = src.match(/pub const CMDS: &\[&str\] = &\[([\s\S]*?)\];/);
  return [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]);
})();

// The simulated shell's starting history: the fake shell's history file holds the same lines,
// so ↑ and autosuggestions agree.
const HIST0 = (() => {
  const src = fs.readFileSync(path.join(__dirname, '../crates/ui/src/app.rs'), 'utf8');
  const m = src.match(/const HIST0: &\[&str\] = &\[([\s\S]*?)\];/);
  return [...m[1].matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((x) => JSON.parse('"' + x[1] + '"'));
})();

/** Fake desktop host + fake zsh, installed before the app starts (page B only). */
const FAKE_HOST = ([cmds, hist, conpty]) => {
  const HOME = '/c/Users/user';
  const mark = (s) => `\x1b]6973;${s}\x07`;
  const reply = (o) => Promise.resolve().then(() => window.__termindowsHost && window.__termindowsHost(o));
  const sh = {};
  // termindows' integration empties zsh's own prompt; zle only switches bracketed paste on.
  const prompt = () => '\x1b[?2004h';
  window.__next = { out: '', code: 0, ms: 3 };
  window.ipc = {
    postMessage(m) {
      let msg;
      try { msg = JSON.parse(m); } catch (_) { return; }
      const sid = msg.sid;
      switch (msg.t) {
        case 'init':
          reply({ t: 'init', shell: 'zsh', version: 'zsh 5.9', home: 'C:\\Users\\user', integrated: true, cmds });
          break;
        case 'open':
          sh[sid] = { cwd: HOME + '/projects/termindows' };
          reply({ t: 'pty', sid, data: mark('H;' + HOME + '/.zsh_history') + mark('N;ll la g') + mark(`D;0;-1;${HOME};${sh[sid].cwd}`) + prompt(sid) });
          break;
        case 'write': {
          const d = msg.data;
          const m = /^\x1b\[200~([\s\S]*)\x1b\[201~\r$/.exec(d);
          if (!m) break;
          const line = m[1];
          let out = '', code = 0, ms = 3;
          const cd = /^cd\s*(.*)$/.exec(line.trim());
          if (cd) {
            const a = cd[1] || '~';
            sh[sid].cwd = a === '~' ? HOME : a.startsWith('~/') ? HOME + a.slice(1) : a;
          } else {
            ({ out, code, ms } = window.__next);
          }
          // zle echoes the line, leaves bracketed paste, then the command runs between the marks.
          // CONPTY=1 plays the order ConPTY delivers in: the marks overtake the text before them
          // (even the line editor's echo of the command).
          const end = mark(`D;${code};${ms};${HOME};${sh[sid].cwd}`);
          const data = conpty
            ? '\x1b[?2004l' + mark('C') + end + line + '\r\n' + out + prompt(sid)
            : line + '\r\n\x1b[?2004l\r' + mark('C') + out + end + prompt(sid);
          // Delivered in small chunks, as a pseudo-terminal does.
          for (let i = 0; i < data.length; i += 7) reply({ t: 'pty', sid, data: data.slice(i, i + 7) });
          break;
        }
        case 'place': reply({ t: 'place', sid, native: 'C:\\Users\\user', branch: /\/projects\/termindows(\/|$)/.test(sh[sid].cwd) ? 'main' : null }); break;
        case 'hist': reply({ t: 'hist', sid, lines: hist }); break;
      }
    },
  };
};

/** The simulated block's output as the bytes a program would print: classes → SGR, entities → text. */
const SGR = { r: 31, g: 32, y: 33, b: 34, c: 36 };
function toAnsi(html) {
  const un = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&');
  let out = html.replace(/<span class="([a-z])">([^<]*)<\/span>/g, (all, c, t) => {
    if (!(c in SGR)) throw new Error('no SGR for class ' + c + ' in ' + all);
    return `\x1b[${SGR[c]}m${t}\x1b[39m`;
  });
  if (/<[a-z]/.test(out)) throw new Error('unconverted markup: ' + out);
  return un(out).replace(/\n/g, '\r\n') + (out ? '\r\n' : '');
}

async function open(browser, fake, viewport) {
  const ctx = await browser.newContext({ viewport, deviceScaleFactor: 1, colorScheme: 'dark', timezoneId: 'Europe/Paris', locale: 'en-GB' });
  const page = await ctx.newPage();
  await ctx.route(/fonts\.(googleapis|gstatic)\.com/, async (route) => {
    const url = route.request().url();
    if (!FONT_CACHE.has(url)) { const r = await route.fetch(); FONT_CACHE.set(url, { status: r.status(), headers: r.headers(), body: await r.body() }); }
    const c = FONT_CACHE.get(url);
    await route.fulfill({ status: c.status, headers: c.headers, body: c.body });
  });
  page.on('pageerror', (e) => console.log(`  pageerror: ${e.message}`));
  await page.clock.install({ time: T0 });
  await page.clock.pauseAt(T0);
  await page.addInitScript(() => { localStorage.setItem('termindows-setup', 'done'); });
  if (fake) await page.addInitScript(FAKE_HOST, [CMDS, HIST0, !!process.env.CONPTY]);
  // The scripted mock-up (page A) is the mock-up build; the terminal (page B) the shipped UI.
  await page.goto(BASE + (fake ? '/dist/index.html' : '/dist-mockup/index.html'));
  await page.waitForFunction(() => document.querySelector('#tabs .tab'), null, { timeout: 20000 });
  await page.evaluate(() => document.fonts.ready);
  // The `app` class only changes the window chrome (frameless, full window). Without it page B lays
  // out and composites exactly like page A, while the app logic (real terminals) stays on.
  if (fake) await page.evaluate(() => { document.documentElement.classList.remove('app'); for (const a of document.getAnimations()) { try { a.finish(); } catch (_) {} } });
  await page.clock.runFor(50);
  return { ctx, page };
}

async function stable(page, el, frozen) {
  await page.evaluate(() => { window.__ae = document.activeElement; document.body.style.visibility = 'hidden'; });
  await page.waitForTimeout(50);
  await page.evaluate(() => { document.body.style.visibility = ''; const a = window.__ae; if (a && a !== document.body && a.isConnected) a.focus({ preventScroll: true }); });
  await page.waitForTimeout(50);
  const opts = frozen ? { caret: 'hide' } : { animations: 'disabled', caret: 'hide' };
  let prev = await el.screenshot(opts);
  for (let i = 0; i < 6; i++) {
    await page.waitForTimeout(60);
    const cur = await el.screenshot(opts);
    if (cur.equals(prev)) return cur;
    prev = cur;
  }
  return prev;
}

// A string is a command line run in both panes; an object is a key sequence (`keys`) or a command
// captured mid-motion (`frames`: CSS animations frozen at those times, in ms).
const STEPS = [
  // The welcome line differs by design (it names the real shell), so the comparison starts clean.
  'clear',
  'cd ~',
  'echo hello world',
  { cmd: 'echo motion', frames: [0, 30, 60, 90, 120, 150] },
  'pwd',
  'whoami',
  'cat Documents/notes.md',
  'cat nope',
  'alias',
  'uname -a',
  'cat .zshrc',
  'echo ' + 'a long line that the terminal has to wrap at its right edge, exactly where the page wraps it '.repeat(2),
  'cd ~/projects/termindows',
  'git branch',
  { label: 'typing with autosuggestion', keys: async (p) => { await p.keyboard.type('git st'); } },
  { label: 'accept suggestion', keys: async (p) => { await p.keyboard.press('ArrowRight'); } },
  { enter: 'git status' },
  { label: 'history ↑', keys: async (p) => { await p.keyboard.press('ArrowUp'); await p.keyboard.press('ArrowUp'); } },
  { label: 'Ctrl+C on a typed line', keys: async (p) => { await p.keyboard.press('Control+c'); } },
  'theme light',
  'cat Desktop/todo.txt',
  'theme dark',
];


(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const browser = await chromium.launch({ args: ['--disable-gpu', '--disable-gpu-compositing', '--disable-partial-raster', '--num-raster-threads=1', '--disable-threaded-scrolling', '--disable-threaded-animation', '--enable-prefer-compositing-to-lcd-text', '--force-color-profile=srgb', '--font-render-hinting=none'] });
  const warm = await open(browser, false, { width: 1440, height: 900 });
  await warm.ctx.close();
  const A = await open(browser, false, { width: 1440, height: 900 });
  const B = await open(browser, true, { width: 1440, height: 900 });
  // Page A opens on Claude Code; the zsh tab is the first one.
  await A.page.click('.tab[data-i="0"]');
  // That tab opens with `ls` already typed.
  for (let i = 0; i < 2; i++) await A.page.keyboard.press('Backspace');
  // Both clocks stay in step: each page gets exactly the same fake time.
  await Promise.all([A.page.clock.runFor(50), B.page.clock.runFor(50)]);
  const sizes = await Promise.all([A, B].map(({ page }) => page.evaluate(() => { const r = document.getElementById('term').getBoundingClientRect(); return `${r.width}x${r.height}`; })));
  console.log(`terminal area: sim ${sizes[0]}, real ${sizes[1]}`);
  if (sizes[0] !== sizes[1]) throw new Error('terminal areas differ');
  let fails = 0, n = 0;
  // The sample is the newest block's entrance; every other animation is finished first (a re-render
  // restarts them all, and how far they got in real time differs between the two pages).
  const freeze = (page, t) => page.evaluate((t) => {
    const last = [...document.querySelectorAll('#out .blk')].pop();
    for (const a of document.getAnimations()) {
      if (a.effect && a.effect.target === last) { a.pause(); a.currentTime = t; } else { try { a.finish(); } catch (_) { a.pause(); a.currentTime = 0; } }
    }
  }, t);
  const check = async (label, frozen) => {
    const [a, b] = await Promise.all([stable(A.page, A.page.locator('#term'), frozen), stable(B.page, B.page.locator('#term'), frozen)]);
    const d = diff(a, b);
    n++;
    const tag = String(n).padStart(2, '0') + '-' + label.replace(/[^a-z0-9]+/gi, '_').slice(0, 30);
    if (d.n === 0) console.log(`✓ ${label.slice(0, 70)}`);
    else {
      fails++;
      console.log(`✗ ${label.slice(0, 70)}: ${d.n === -1 ? d.size : d.n + ' px, box ' + d.box.join(',')}`);
    }
    if (d.n !== 0 || process.env.SAVE) { fs.writeFileSync(path.join(OUT, tag + '-sim.png'), a); fs.writeFileSync(path.join(OUT, tag + '-real.png'), b); }
  };
  const command = async (line, frames, typed) => {
    // Run in the simulation first; its output becomes what the fake zsh prints.
    if (!typed) await A.page.keyboard.type(line);
    await A.page.keyboard.press('Enter');
    if (!frames) await A.page.clock.runFor(50);
    const last = await A.page.evaluate(() => { const b = [...document.querySelectorAll('#out .blk')].pop(); const o = b && b.querySelector('pre.out'); return { out: o ? o.innerHTML : '', code: b ? +(b.classList.contains('err')) : 0 }; });
    const t = line.trim();
    const ansi = t === 'clear' || t.startsWith('cd ') || t.startsWith('theme ') ? '' : toAnsi(last.out);
    await B.page.evaluate(([out, code]) => { window.__next = { out, code, ms: 3 }; }, [ansi, last.code]);
    if (!typed) await B.page.keyboard.type(line);
    await B.page.keyboard.press('Enter');
    if (frames) {
      for (const f of frames) {
        await Promise.all([freeze(A.page, f), freeze(B.page, f)]);
        await check(`${line} @${f}ms`, true);
      }
      await Promise.all([A.page.clock.runFor(50), B.page.clock.runFor(50)]);
      for (const { page } of [A, B]) await page.evaluate(() => { for (const a of document.getAnimations()) { try { a.finish(); } catch (_) { a.play(); } } });
    } else {
      await B.page.clock.runFor(50);
    }
    await check(line);
  };
  for (const st of STEPS) {
    if (typeof st === 'string') await command(st);
    else if (st.cmd) await command(st.cmd, st.frames);
    else if (st.enter) await command(st.enter, null, true);
    else {
      await st.keys(A.page);
      await st.keys(B.page);
      await Promise.all([A.page.clock.runFor(50), B.page.clock.runFor(50)]);
      await check(st.label);
    }
  }
  await browser.close();
  console.log(`\n${n - fails}/${n} steps identical (real terminal vs mock-up${process.env.CONPTY ? ', ConPTY byte order' : ''})`);
  process.exit(fails ? 1 : 0);
})();
