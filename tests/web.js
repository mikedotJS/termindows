// The web build on a real shell: termindows-serve with its token connects each browser tab to a
// real zsh (through termindows-host), and nothing else may reach that shell.
//
//   node tests/web.js
//
// Starts its own termindows-serve (target/release) on a free port with a known token.

const { chromium } = require('playwright');
const { spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const WIN = process.platform === 'win32';
const ROOT = path.join(__dirname, '..');
const SERVE = path.join(ROOT, 'target', 'release', WIN ? 'termindows-serve.exe' : 'termindows-serve');
const PORT = 8790 + Math.floor(Math.random() * 100);
const TOKEN = 'test-' + Math.random().toString(36).slice(2);
const BASE = `http://127.0.0.1:${PORT}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  let fails = 0, n = 0;
  const ok = (label, cond, detail) => { n++; if (cond) console.log(`✓ ${label}`); else { fails++; console.log(`✗ ${label}${detail ? ': ' + JSON.stringify(detail).slice(0, 300) : ''}`); } };
  const cfg = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-web-cfg-'));
  const serve = spawn(SERVE, [ROOT, String(PORT)], { stdio: ['ignore', 'ignore', 'pipe'], env: { ...process.env, TERMINDOWS_TOKEN: TOKEN, TERMINDOWS_SKIP_SETUP: '1', TERMINDOWS_CONFIG_DIR: cfg } });
  let banner = '';
  serve.stderr.on('data', (d) => { banner += d; });
  for (let i = 0; i < 50 && !banner.includes('token='); i++) await sleep(100);
  ok('termindows-serve prints the address with its token', banner.includes(`/?token=${TOKEN}`), banner);

  // Without the token, or from another site, the shell is out of reach.
  const st = async (url, opts) => (await fetch(url, opts).catch(() => ({ status: 0 }))).status;
  ok('POST /host without the token is refused', (await st(`${BASE}/host?c=x`, { method: 'POST', body: '{"t":"init"}' })) === 403);
  ok('POST /host with the token but from another site is refused', (await st(`${BASE}/host?token=${TOKEN}&c=x`, { method: 'POST', body: '{"t":"init"}', headers: { Origin: 'https://example.com' } })) === 403);

  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript(() => { localStorage.setItem('termindows-setup', 'done'); });
  const page = await ctx.newPage();
  page.on('pageerror', (e) => console.log(`  pageerror: ${e.message}`));

  // The shipped page without the token: no shell, and it says so (no simulated session).
  await page.goto(`${BASE}/dist/index.html`);
  await page.waitForSelector('#tabs .tab');
  const plain = await page.evaluate(() => document.getElementById('out').innerText);
  ok('without the token the page says no shell is connected (nothing simulated)', /No shell is connected/.test(plain), plain.slice(0, 200));

  // With the token: a real zsh.
  await page.goto(`${BASE}/dist/index.html?token=${TOKEN}`);
  let out = '';
  for (let i = 0; i < 150 && !/zsh \d/.test(out); i++) { await sleep(200); out = await page.evaluate(() => document.getElementById('out').innerText); }
  ok('with the token the tab starts a real shell', /zsh \d/.test(out), out.slice(0, 200));
  await sleep(1500);
  await page.keyboard.type('echo web-$((6*7)) $$ $ZSH_VERSION'); await page.keyboard.press('Enter');
  for (let i = 0; i < 60 && !/web-42 \d+ \d/.test(out); i++) { await sleep(200); out = await page.evaluate(() => document.getElementById('out').innerText); }
  ok('a command typed in the browser runs in that shell', /web-42 \d+ \d/.test(out), out.slice(-300));
  await page.keyboard.type('cd / && pwd'); await page.keyboard.press('Enter');
  for (let i = 0; i < 60 && !/^\/$/m.test(out); i++) { await sleep(200); out = await page.evaluate(() => document.getElementById('out').innerText); }
  ok('cd && pwd', /^\/$/m.test(out), out.slice(-200));

  await browser.close();
  serve.kill();
  console.log(`\n${n - fails}/${n} web checks passed`);
  process.exit(fails ? 1 : 0);
})();
