// The real Claude Code CLI inside termindows (browser + termindows-serve + a real shell on a real
// pseudo-terminal), talking to a fake Anthropic API served by this script: a prompt is typed, and
// the streamed reply must show up in the tab. This is the path that froze on Windows with colours.
//
//   node tests/claude.js [label]
//
// CLAUDE_TEST_NO_COLOR=1 runs `NO_COLOR=1 claude` instead (the known-good control).
// Writes tests/out-claude/<label>-pty.log (every byte both ways), -screen.txt and -mock.log.
// No real account is used: every Claude/Anthropic variable of the caller is dropped.

const { chromium } = require('playwright');
const { spawn } = require('child_process');
const http = require('http');
const fs = require('fs');
const os = require('os');
const path = require('path');

const WIN = process.platform === 'win32';
const ROOT = path.join(__dirname, '..');
const SERVE = path.join(ROOT, 'target', 'release', WIN ? 'termindows-serve.exe' : 'termindows-serve');
const LABEL = process.argv[2] || 'claude';
const OUT = path.join(ROOT, 'tests', 'out-claude');
const PORT = 8890 + Math.floor(Math.random() * 50);
const API = PORT + 60;
const TOKEN = 'cc-' + Math.random().toString(36).slice(2);
const KEY = 'sk-ant-api03-termindows-test-key-' + 'x'.repeat(60) + '-AAAAAA';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
fs.mkdirSync(OUT, { recursive: true });
const mockLog = [];
const log = (s) => { mockLog.push(`${new Date().toISOString().slice(11, 23)} ${s}`); };

// The fake API: every streamed /v1/messages call answers a short markdown reply.
const REPLY = '**Hello** from the mock API. Some `code` and a list:\n\n- one\n- two\n\n```js\nconsole.log(1)\n```\n';
const api = http.createServer((req, res) => {
  let body = '';
  req.on('data', (d) => (body += d));
  req.on('end', () => {
    log(`${req.method} ${req.url} (${body.length} bytes)`);
    if (!req.url.startsWith('/v1/messages') || req.url.includes('count_tokens')) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(req.url.includes('count_tokens') ? '{"input_tokens":10}' : '{}');
      return;
    }
    let j = {};
    try { j = JSON.parse(body); } catch {}
    if (!j.stream) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ id: 'msg_0', type: 'message', role: 'assistant', model: j.model, content: [{ type: 'text', text: 'ok' }], stop_reason: 'end_turn', stop_sequence: null, usage: { input_tokens: 5, output_tokens: 2 } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    const ev = (t, d) => res.write(`event: ${t}\ndata: ${JSON.stringify(d)}\n\n`);
    // Like the real API: a while before the first token (Claude Code animates its spinner), then
    // some thinking, then the text.
    ev('message_start', { type: 'message_start', message: { id: 'msg_1', type: 'message', role: 'assistant', model: j.model, content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 5, output_tokens: 1 } } });
    const parts = REPLY.match(/[\s\S]{1,8}/g);
    let i = 0;
    const think = () => {
      ev('content_block_start', { type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '', signature: '' } });
      let k = 0;
      const step = () => {
        if (k++ < 30) { ev('content_block_delta', { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'Thinking about it some more. ' } }); setTimeout(step, 100); return; }
        ev('content_block_delta', { type: 'content_block_delta', index: 0, delta: { type: 'signature_delta', signature: 'c2lnbmF0dXJl' } });
        ev('content_block_stop', { type: 'content_block_stop', index: 0 });
        ev('content_block_start', { type: 'content_block_start', index: 1, content_block: { type: 'text', text: '' } });
        tick();
      };
      step();
    };
    const tick = () => {
      if (i < parts.length) {
        ev('content_block_delta', { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: parts[i++] } });
        setTimeout(tick, 50);
        return;
      }
      ev('content_block_stop', { type: 'content_block_stop', index: 1 });
      ev('message_delta', { type: 'message_delta', delta: { stop_reason: 'end_turn', stop_sequence: null }, usage: { output_tokens: 30 } });
      ev('message_stop', { type: 'message_stop' });
      res.end();
      log('reply streamed');
    };
    setTimeout(think, +(process.env.CLAUDE_TEST_DELAY_MS || 6000));
  });
});

(async () => {
  await new Promise((r) => api.listen(API, '127.0.0.1', r));
  const cfgDir = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-claude-'));
  const claudeDir = path.join(cfgDir, 'claude');
  fs.mkdirSync(claudeDir);
  fs.writeFileSync(path.join(claudeDir, '.claude.json'), JSON.stringify({ hasCompletedOnboarding: true, theme: 'auto', projects: {}, customApiKeyResponses: { approved: [KEY.slice(-20)], rejected: [] } }));
  const ptyLog = path.join(OUT, `${LABEL}-pty.log`);
  try { fs.unlinkSync(ptyLog); } catch {}

  const env = {};
  for (const [k, v] of Object.entries(process.env)) if (!/^(CLAUDE|ANTHROPIC)/i.test(k)) env[k] = v;
  Object.assign(env, {
    TERMINDOWS_TOKEN: TOKEN, TERMINDOWS_SKIP_SETUP: '1', TERMINDOWS_CONFIG_DIR: path.join(cfgDir, 'tw'), TERMINDOWS_PTY_LOG: ptyLog,
    CLAUDE_CONFIG_DIR: claudeDir, ANTHROPIC_API_KEY: KEY, ANTHROPIC_BASE_URL: `http://127.0.0.1:${API}`,
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1', DISABLE_AUTOUPDATER: '1',
    NO_PROXY: '127.0.0.1,localhost', no_proxy: '127.0.0.1,localhost',
  });
  delete env.NO_COLOR;
  const serve = spawn(SERVE, [ROOT, String(PORT)], { stdio: ['ignore', 'ignore', 'pipe'], env });
  let banner = '';
  serve.stderr.on('data', (d) => (banner += d));
  for (let i = 0; i < 50 && !banner.includes('token='); i++) await sleep(100);

  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 800 } });
  await ctx.addInitScript(() => { localStorage.setItem('termindows-setup', 'done'); });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => { errors.push(e.message); console.log(`  pageerror: ${e.message}`); });
  page.on('console', (m) => { const t = m.text(); if (/panicked|re-entrant|RuntimeError|unreachable/i.test(t)) { errors.push(t); console.log(`  console: ${t.slice(0, 2000)}`); } });
  await page.goto(`http://127.0.0.1:${PORT}/dist/index.html?token=${TOKEN}`);
  const screen = async () => page.evaluate(() => document.getElementById('out').innerText);
  let out = '';
  for (let i = 0; i < 150 && !/zsh \d/.test(out); i++) { await sleep(200); out = await screen(); }
  await sleep(1500);

  const cmd = process.env.CLAUDE_TEST_NO_COLOR ? 'NO_COLOR=1 claude' : 'claude';
  console.log(`[${LABEL}] typing: ${cmd}`);
  await page.keyboard.type(cmd);
  await page.keyboard.press('Enter');
  let ready = false;
  for (let i = 0; i < 60 && !ready; i++) {
    await sleep(1000);
    const t = (await screen()).slice(-2500);
    if (/trust (this|the files in this) folder/i.test(t)) {
      // Move to "Yes" and press Enter only once the dialog shows it selected (a key sent before
      // Claude Code listens is lost, and Enter would then pick "No, exit").
      await page.keyboard.press('ArrowDown'); await sleep(500);
      const sel = (await screen()).slice(-2500);
      if (/❯\s*(\d\.\s*)?Yes, I trust/.test(sel)) { await page.keyboard.press('Enter'); await sleep(1500); }
      else await page.keyboard.press('ArrowUp');
      continue;
    }
    if (/use this API key/i.test(t)) { await page.keyboard.press('ArrowUp'); await sleep(200); await page.keyboard.press('Enter'); await sleep(1500); continue; }
    if (/Press Enter to continue/i.test(t)) { await page.keyboard.press('Enter'); await sleep(1500); continue; }
    ready = /─{10,}\s*\n\s*❯/.test(t) && !/❯ \d\./.test(t);
  }
  console.log(`[${LABEL}] Claude Code's prompt ${ready ? 'is up' : 'never came up'}`);

  let replied = false;
  if (ready) {
    await page.keyboard.type('hello');
    await sleep(500);
    await page.keyboard.press('Enter');
    for (let i = 0; i < 60 && !replied; i++) {
      await sleep(1000);
      let alive = true;
      try { await Promise.race([page.evaluate(() => 1), new Promise((_, r) => setTimeout(() => r(new Error('stuck')), 5000))]); } catch { alive = false; }
      if (!alive) { console.log(`[${LABEL}] the page stopped responding`); break; }
      replied = /Hello from the mock API/.test(await screen());
    }
  }
  let final = '';
  try { final = await screen(); } catch {}
  fs.writeFileSync(path.join(OUT, `${LABEL}-screen.txt`), final);
  fs.writeFileSync(path.join(OUT, `${LABEL}-mock.log`), mockLog.join('\n') + '\n');
  try { await page.screenshot({ path: path.join(OUT, `${LABEL}.png`) }); } catch {}
  console.log(`--- [${LABEL}] last lines on screen\n` + final.split('\n').slice(-25).join('\n'));
  console.log(`--- [${LABEL}] fake API\n` + mockLog.join('\n'));
  console.log(`${replied ? '✓' : '✗'} [${LABEL}] the reply to a prompt shows up in the tab`);
  console.log(`${errors.length ? '✗' : '✓'} [${LABEL}] no error in the page${errors.length ? ': ' + errors[0].slice(0, 500) : ''}`);

  // Closing the tab while Claude Code runs ends it and everything it started (Windows: the tab's
  // job object), and the window goes on working.
  let closed = null;
  const procs = () => {
    if (!WIN) return [];
    const r = require('child_process').spawnSync('powershell.exe', ['-NoProfile', '-Command', "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'claude' -and $_.CommandLine -notmatch 'claude\\.js' -and $_.Name -notmatch 'powershell' } | ForEach-Object { \"$($_.ProcessId) $($_.Name)\" }"], { encoding: 'utf8' });
    return (r.stdout || '').split(/\r?\n/).filter(Boolean);
  };
  try {
    const before = procs();
    await page.keyboard.press('Control+Shift+T'); await sleep(2500);
    await page.keyboard.press('Control+Tab'); await sleep(800);
    await page.keyboard.press('Control+Shift+W'); await sleep(4000);
    const after = procs();
    const alive = await page.evaluate(() => window.__termindowsAlive());
    await page.keyboard.type('echo after-close-$((3*3))'); await page.keyboard.press('Enter'); await sleep(1500);
    const typed = /after-close-9/.test(await screen());
    closed = alive && typed && (!WIN || after.length === 0);
    console.log(`[${LABEL}] Claude Code processes before closing the tab: ${before.length}, after: ${after.length}${after.length ? ' (' + after.join(', ') + ')' : ''}; window alive ${alive}, typing works ${typed}`);
  } catch (e) { console.log(`[${LABEL}] closing the tab: ${e.message}`); closed = false; }
  if (replied) console.log(`${closed ? '✓' : '✗'} [${LABEL}] closing the tab ends Claude Code, the window goes on`);
  await browser.close();
  serve.kill();
  api.close();
  process.exit(replied && !errors.length && closed !== false ? 0 : 1);
})();
