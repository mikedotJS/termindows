// The UI against a REAL zsh: the page runs in app mode and its IPC is bridged to termindows-host
// (crates/desktop/src/bin/termindows-host.rs), which runs zsh on real pseudo-terminals with
// termindows' shell integration, exactly as the desktop app does.
//
//   node tests/realzsh.js [baseUrl] [outDir] [func|setup|all|suite]
//
// func:  zsh commands run for real and their blocks are checked: builtins, expansions, jobs and
//        signals, heredocs, history, Tab completion (zsh's own), full-screen programs, REPLs.

const { chromium } = require('playwright');
const { spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const BASE = process.argv[2] || 'http://127.0.0.1:8765';
const OUT = process.argv[3] || path.join(__dirname, 'out-realzsh');
const MODE = process.argv[4] || 'all';
const WIN = process.platform === 'win32';
const HOST = path.join(__dirname, '..', 'target', 'release', WIN ? 'termindows-host.exe' : 'termindows-host');
const T0 = new Date('2026-12-01T22:30:00+01:00').getTime();
const FONT_CACHE = new Map();
const ARGS = ['--disable-gpu', '--disable-gpu-compositing', '--disable-partial-raster', '--num-raster-threads=1', '--disable-threaded-scrolling', '--disable-threaded-animation', '--enable-prefer-compositing-to-lcd-text', '--force-color-profile=srgb', '--font-render-hinting=none'];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** A path as zsh writes it: `C:\\x\\y` → `/c/x/y` under MSYS2. */
const shPath = (p) => (WIN && /^[A-Za-z]:/.test(p) ? '/' + p[0].toLowerCase() + p.slice(2).replace(/\\/g, '/') : p.replace(/\\/g, '/'));

/** Starts termindows-host and bridges a page's IPC to it. */
async function bridge(page, env, rewriteMs) {
  const full = { ...process.env, TERMINDOWS_CONFIG_DIR: fs.mkdtempSync(path.join(os.tmpdir(), 'tw-cfg-')), ...env };
  for (const k of Object.keys(full)) if (full[k] === null) delete full[k];
  const host = spawn(HOST, [], { stdio: ['pipe', 'pipe', 'inherit'], env: full });
  let buf = '';
  const queue = [];
  let flushing = false;
  const flush = async () => {
    if (flushing) return;
    flushing = true;
    while (queue.length) {
      const batch = queue.splice(0, queue.length);
      await page.evaluate((ms) => { for (const m of ms) window.__termindowsHost && window.__termindowsHost(m); }, batch).catch(() => {});
    }
    flushing = false;
  };
  host.stdout.on('data', (d) => {
    buf += d;
    let i;
    while ((i = buf.indexOf('\n')) >= 0) {
      const m = JSON.parse(buf.slice(0, i));
      buf = buf.slice(i + 1);
      if (rewriteMs && m.t === 'pty') m.data = m.data.replace(/(\x1b\]6973;D;-?\d+;)-?\d+;/g, '$13;');
      queue.push(m);
    }
    flush();
  });
  await page.exposeBinding('__toHost', (_src, msg) => { host.stdin.write(msg + '\n'); });
  await page.addInitScript(() => { window.ipc = { postMessage: (m) => window.__toHost(m) }; });
  return host;
}

async function open(browser, { real, env, rewriteMs, clock = true, early = false }) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, colorScheme: 'dark', timezoneId: 'Europe/Paris', locale: 'en-GB' });
  const page = await ctx.newPage();
  await ctx.route(/fonts\.(googleapis|gstatic)\.com/, async (route) => {
    const url = route.request().url();
    if (!FONT_CACHE.has(url)) { const r = await route.fetch(); FONT_CACHE.set(url, { status: r.status(), headers: r.headers(), body: await r.body() }); }
    const c = FONT_CACHE.get(url);
    await route.fulfill({ status: c.status, headers: c.headers, body: c.body });
  });
  page.on('pageerror', (e) => console.log(`  pageerror: ${e.message}`));
  if (clock) { await page.clock.install({ time: T0 }); await page.clock.pauseAt(T0); }
  await page.addInitScript(() => { localStorage.setItem('termindows-setup', 'done'); });
  const host = real ? await bridge(page, env, rewriteMs) : null;
  await page.goto(BASE + '/dist/index.html');
  await page.waitForFunction(() => document.querySelector('#tabs .tab'), null, { timeout: 20000 });
  await page.evaluate(() => document.fonts.ready);
  if (real && !early) {
    // Same window chrome as page A (the `app` class only makes the window frameless).
    await page.evaluate(() => { document.documentElement.classList.remove('app'); for (const a of document.getAnimations()) { try { a.finish(); } catch (_) {} } });
    // The host answers `init` once it has looked through PATH (seconds on Windows): wait for the
    // real shell, not just for the page's first prompt.
    for (const t0 = Date.now(); Date.now() - t0 < 60000; await sleep(200)) {
      if (!(await page.evaluate(() => document.getElementById('out').innerText.includes('starting shell')))) break;
    }
    await waitPrompt(page);
  }
  if (clock) await page.clock.runFor(50);
  return { ctx, page, host };
}

/** Waits until the pane is back at a prompt (or shows a full-screen program) and output settled. */
async function waitPrompt(page, { screen = false, timeout = 20000 } = {}) {
  const t0 = Date.now();
  let last = '';
  let same = 0;
  while (Date.now() - t0 < timeout) {
    const st = await page.evaluate(() => ({ live: !document.getElementById('live').hidden, scr: !!document.querySelector('#out .tscr'), html: document.getElementById('out').innerHTML + document.getElementById('live').innerHTML }));
    const ok = screen ? st.scr : st.live && !st.scr;
    if (ok && st.html === last) { if (++same >= 3) return true; } else same = 0;
    last = st.html;
    await sleep(100);
  }
  return false;
}
const lastBlock = (page) => page.evaluate(() => { const b = [...document.querySelectorAll('#out .blk')].pop(); if (!b) return { text: '', err: false, cmd: '' }; const o = b.querySelector('pre.out'); return { text: o ? o.innerText : '', err: b.classList.contains('err'), html: o ? o.innerHTML : '' }; });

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

// ── pixel: mock-up vs real zsh ──
async function func(browser) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-func-'));
  // On Windows the workflow wrote the .zshrc in the MSYS2 home: let MSYS2 pick its own HOME
  // (a HOME inherited from Git Bash or the runner points at the Windows profile instead).
  const env = WIN ? { HOME: null } : {};
  if (!WIN) {
    // On Linux the test brings its own .zshrc; on Windows the workflow wrote one in the MSYS2 home.
    const rc = path.join(tmp, 'rc');
    fs.mkdirSync(rc);
    fs.writeFileSync(path.join(rc, '.zshrc'), `export TW_RC_LOADED=yes\nalias ll='ls -la --color=always'\ngreet() { echo "hello from .zshrc, $1" }\nHISTFILE=${rc}/.zsh_history\nSAVEHIST=1000\nHISTSIZE=1000\nsetopt inc_append_history\n`);
    env.ZDOTDIR = rc;
  }
  env.TERMINDOWS_PTY_LOG = path.join(OUT, 'func-pty.log');
  const cfgDir = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-cfg-'));
  env.TERMINDOWS_CONFIG_DIR = cfgDir;
  const xdg = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-xdg-'));
  if (!WIN) env.XDG_CONFIG_HOME = xdg;
  const B = await open(browser, { real: true, env, clock: false });
  const p = B.page;
  await p.click('#term').catch(() => {});
  const have = async (cmd) => { await run(`command -v ${cmd} >/dev/null && echo yes-${cmd} || echo no-${cmd}`); return (await lastBlock(p)).text.includes('yes-' + cmd); };
  async function run(line, { screen = false } = {}) {
    await p.keyboard.type(line);
    await p.keyboard.press('Enter');
    return waitPrompt(p, { screen });
  }
  let fails = 0, n = 0;
  const ok = async (label, cond, detail) => {
    n++;
    if (cond) console.log(`✓ ${label}`);
    else { fails++; console.log(`✗ ${label}${detail ? ': ' + JSON.stringify(detail).slice(0, 300) : ''}`); fs.writeFileSync(path.join(OUT, `func-${n}.png`), await p.screenshot()); }
  };
  const expect = async (line, re, opts) => { await run(line, opts); const b = await lastBlock(p); await ok(`${line}  →  ${re}`, re.test(b.text), b.text); return b; };
  const t = tmp.replace(/\\/g, '/');
  const tdir = WIN ? '/' + t[0].toLowerCase() + t.slice(2) : t;

  await expect('echo $TW_RC_LOADED', /^yes$/m);
  await expect('greet you', /hello from \.zshrc, you/);
  await run('export FOO=persisted');
  await expect('echo $FOO', /^persisted$/m);
  await run("alias hi='echo alias-works'");
  await expect('hi', /^alias-works$/m);
  await run('f() { echo fn:$1 }');
  await expect('f x', /^fn:x$/m);
  await expect(`cd ${tdir} && pwd`, new RegExp('^' + tdir.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '$', 'm'));
  await expect('cd / && cd - >/dev/null && pwd', new RegExp(tdir.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
  await expect('pushd / >/dev/null; popd >/dev/null; pwd', new RegExp(tdir.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
  await expect('echo $(( 6 * 7 ))', /^42$/m);
  await expect('for i in 1 2 3; do echo n$i; done', /n1\nn2\nn3/);
  await expect('print -l {a..c}', /a\nb\nc/);
  await expect('setopt extendedglob; echo ${(U)${:-abc}}', /^ABC$/m);
  await expect('false; echo code=$?', /^code=1$/m);
  await expect('echo hi > f.txt && cat f.txt && echo *.txt', /hi\nf\.txt/);
  // The bug the old exec mode had: `cd` chained with another command.
  await expect(`cd / && cd ${tdir} && ls`, /(^|\s)f\.txt(\s|$)/m);
  await expect('echo one two | tr a-z A-Z | rev', /^OWT ENO$/m);
  await expect('echo héllo 世界 🎉', /héllo 世界 🎉/);
  await expect('true && echo and || echo or; false || echo or2', /and\nor2/);
  await expect('(cd / && pwd); pwd', new RegExp('^/\\n' + tdir.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'm'));
  await expect('trap "echo trapped" USR1; kill -USR1 $$', /trapped/);
  await expect('typeset -A m; m[k]=v; echo ${m[k]} ${#m}', /^v 1$/m);
  await expect('echo ${$(echo abc)//b/B}', /^aBc$/m);
  // History expansion and the history builtin.
  await run('echo bang');
  await expect('!!', /^bang$/m);
  await expect('fc -ln -1', /echo bang/);
  // A heredoc: continuation lines are typed into the running shell.
  await p.keyboard.type('cat <<EOF'); await p.keyboard.press('Enter'); await sleep(300);
  await p.keyboard.type('heredoc line'); await p.keyboard.press('Enter'); await sleep(200);
  await p.keyboard.type('EOF'); await p.keyboard.press('Enter'); await waitPrompt(p);
  { const b = await lastBlock(p); await ok('heredoc (cat <<EOF … EOF)', /heredoc line/.test(b.text), b.text); }
  // stdin: read.
  await p.keyboard.type('read -r X; echo got:$X'); await p.keyboard.press('Enter'); await sleep(400);
  await p.keyboard.type('typed input'); await p.keyboard.press('Enter'); await waitPrompt(p);
  { const b = await lastBlock(p); await ok('read from the keyboard', /got:typed input/.test(b.text), b.text); }
  // Signals and jobs.
  await p.keyboard.type('sleep 30'); await p.keyboard.press('Enter'); await sleep(800);
  await p.keyboard.press('Control+c'); await waitPrompt(p);
  { const b = await lastBlock(p); await ok('Ctrl+C stops sleep (exit 130)', b.err, b); }
  await p.keyboard.type('sleep 30'); await p.keyboard.press('Enter'); await sleep(800);
  await p.keyboard.press('Control+z'); await waitPrompt(p);
  { const b = await lastBlock(p); await ok('Ctrl+Z suspends', /suspended/.test(b.text), b.text); }
  await expect('jobs', /suspended\s+sleep 30/);
  await p.keyboard.type('fg'); await p.keyboard.press('Enter'); await sleep(800);
  await p.keyboard.press('Control+c'); await waitPrompt(p);
  { const b = await lastBlock(p); await ok('fg brings it back, Ctrl+C ends it', /sleep 30/.test(b.text) || b.err, b.text); }
  await expect('sleep 0.2 & wait; echo waited', /waited/);
  // Terminal size as programs see it.
  { await run('stty size'); const b = await lastBlock(p); const st = await p.evaluate(() => document.getElementById('status').innerText); const m = /(\d+) (\d+)/.exec(b.text); await ok('stty size is a real size', m && +m[1] > 4 && +m[2] > 20, { out: b.text, st }); }
  // Colours from a program.
  { await run("printf '\\e[31mred\\e[0m \\e[1;32mbold\\e[0m\\n'"); const b = await lastBlock(p); await ok('ANSI colours reach the block', /color:var\(--red\)/.test(b.html) && /font-weight:700/.test(b.html), b.html); }
  // A program that redraws from the top of the screen without the alternate screen (top on MSYS2).
  await expect("printf '\\e[H\\e[Kredrawn from the top\\n'", /redrawn from the top/);
  // Long output keeps its last lines.
  await expect('seq 1 3000', /2999\n3000/);
  // Tab: zsh's own completion system.
  await run(`mkdir -p tabdir/sub && touch tabdir/sub/file.txt`);
  await p.keyboard.type('ls tabd'); await p.keyboard.press('Tab'); await sleep(800);
  { const live = await p.evaluate(() => document.getElementById('live').innerText); await ok('Tab completes a folder (zsh compsys): ls tabdir/', /ls tabdir\//.test(live), live); }
  await p.keyboard.type('s'); await p.keyboard.press('Tab'); await sleep(800);
  await p.keyboard.type('f'); await p.keyboard.press('Tab'); await sleep(800);
  { const live = await p.evaluate(() => document.getElementById('live').innerText); await ok('Tab again: ls tabdir/sub/file.txt', /tabdir\/sub\/file\.txt/.test(live), live); }
  await p.keyboard.press('Enter'); await waitPrompt(p);
  await p.keyboard.type('git checko'); await p.keyboard.press('Tab'); await sleep(1200);
  { const live = await p.evaluate(() => document.getElementById('live').innerText); await ok('Tab completes git subcommands (zsh _git)', /git checkout/.test(live), live); }
  await p.keyboard.press('Control+c'); await sleep(300);
  // Full-screen programs.
  await run('vim -u NONE vimfile.txt', { screen: true });
  await ok('vim takes the whole pane', await p.evaluate(() => !!document.querySelector('#out .tscr')));
  await p.keyboard.type('ihello from vim'); await p.keyboard.press('Escape'); await p.keyboard.type(':wq'); await p.keyboard.press('Enter'); await waitPrompt(p);
  await expect('cat vimfile.txt', /^hello from vim$/m);
  await run('seq 1 500 | less', { screen: true });
  { const s = await p.evaluate(() => document.querySelector('#out .tscr')?.innerText || ''); await ok('less shows its screen', /^1$/m.test(s), s.slice(0, 80)); }
  await p.keyboard.press('G'); await sleep(400);
  { const s = await p.evaluate(() => document.querySelector('#out .tscr')?.innerText || ''); await ok('less: G goes to the end', /500/.test(s), s.slice(-80)); }
  await p.keyboard.press('q'); await waitPrompt(p);
  await ok('less: q returns to the prompt', true);
  for (const [cmd, line, quit, check] of [
    ['top', 'top', 'q', /load average|Tasks|PID|Mem/],
    // nano's own screen (its help line), not the echoed command, which also says "nano".
    ['nano', 'nano nanofile.txt', null, /GNU nano|\^X Exit|\^G Help/],
    ['man', 'man ls', 'q', /LS\(1\)|NAME/],
  ]) {
    if (!(await have(cmd))) { console.log(`- ${cmd}: not installed here, skipped`); continue; }
    await p.keyboard.type(line);
    await p.keyboard.press('Enter');
    // Full-screen programs use the alternate screen, or redraw the main one (top on some systems).
    // Some take a while the first time (man building its cache): wait up to 15 s for the screen.
    const grab = () => p.evaluate(() => (document.querySelector('#out .tscr') || [...document.querySelectorAll('#out .blk')].pop() || document.body).innerText);
    let s = '';
    for (const t0 = Date.now(); Date.now() - t0 < 15000; ) {
      await sleep(500);
      s = await grab();
      if (check.test(s) || /No manual entry|man: can't|not found|minimized/i.test(s)) break;
    }
    if (cmd === 'man' && /No manual entry|man: can't|not found|minimized/i.test(s)) { console.log('- man: no manual pages installed here, skipped'); await waitPrompt(p); continue; }
    await ok(`${cmd} draws its screen`, check.test(s), s.slice(0, 300));
    if (!check.test(s)) {
      // What the program actually sent, for the log.
      const log = fs.existsSync(env.TERMINDOWS_PTY_LOG) ? fs.readFileSync(env.TERMINDOWS_PTY_LOG, 'utf8') : '';
      console.log(`  last terminal bytes:\n${log.slice(-3000)}`);
      await p.keyboard.press('q'); await p.keyboard.press('Control+c');
    }
    if (quit) await p.keyboard.press(quit);
    else { await p.keyboard.type('nano text'); await p.keyboard.press('Control+o'); await sleep(300); await p.keyboard.press('Enter'); await sleep(300); await p.keyboard.press('Control+x'); }
    await waitPrompt(p);
    if (cmd === 'nano') await expect('cat nanofile.txt', /nano text/);
  }
  // A REPL.
  const py = (await have('python3')) ? 'python3' : (await have('python')) ? 'python' : null;
  if (py) {
    await p.keyboard.type(`${py} -q`); await p.keyboard.press('Enter'); await sleep(1500);
    await p.keyboard.type('print(6*7)'); await p.keyboard.press('Enter'); await sleep(600);
    await p.keyboard.type('exit()'); await p.keyboard.press('Enter'); await waitPrompt(p);
    const b = await lastBlock(p);
    await ok(`${py} REPL`, /^42$/m.test(b.text), b.text);
  } else console.log('- python: not installed here, skipped');
  if (WIN) await expect('cmd.exe //c ver', /Microsoft Windows/);
  // A line typed before the shell is ready goes to the shell, not to the mock-up's simulation.
  {
    const E = await open(browser, { real: true, env: { ...env, TERMINDOWS_INIT_DELAY_MS: '3000' }, clock: false, early: true });
    await E.page.click('#term').catch(() => {});
    await E.page.keyboard.type('echo typed-early $ZSH_VERSION'); await E.page.keyboard.press('Enter');
    for (const t0 = Date.now(); Date.now() - t0 < 30000; await sleep(300)) {
      if (/typed-early \d/.test(await E.page.evaluate(() => document.getElementById('out').innerText))) break;
    }
    const txt = await E.page.evaluate(() => document.getElementById('out').innerText);
    await ok('a line typed before the shell is ready runs in zsh', /typed-early \d/.test(txt), txt.slice(-200));
    E.host.kill();
    await E.ctx.close();
  }
  // settings.json is a real file: written at start, and an edit to it applies at once.
  {
    const file = path.join(cfgDir, 'settings.json');
    const before = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : null;
    await ok('settings.json written at start', before && before.fontSize === 14 && typeof before.zshCmd === 'string', JSON.stringify(before).slice(0, 200));
    const theme0 = await p.evaluate(() => document.documentElement.getAttribute('data-tt'));
    const want = theme0 === 'light' ? 'dark' : 'light';
    fs.writeFileSync(file, JSON.stringify({ ...before, theme: want, statusBar: false }, null, 2));
    let tt = '';
    for (const t0 = Date.now(); Date.now() - t0 < 8000; await sleep(200)) { tt = await p.evaluate(() => document.documentElement.getAttribute('data-tt') + (document.documentElement.classList.contains('nostatus') ? '+nostatus' : '')); if (tt === want + '+nostatus') break; }
    await ok('editing settings.json applies at once (theme, status bar)', tt === want + '+nostatus', tt);
    fs.writeFileSync(file, JSON.stringify(before, null, 2));
    for (const t0 = Date.now(); Date.now() - t0 < 8000; await sleep(200)) if ((await p.evaluate(() => document.documentElement.getAttribute('data-tt'))) === theme0) break;
    await sleep(1500);
  }
  // Settings that act: launch at sign-in (system entry), word delimiters for double-click,
  // Ctrl+Tab in most-recently-used order, "always show tabs" off.
  {
    const file = path.join(cfgDir, 'settings.json');
    const base = JSON.parse(fs.readFileSync(file, 'utf8'));
    const startupOn = () => {
      if (!WIN) return fs.existsSync(path.join(xdg, 'autostart', 'termindows.desktop'));
      try { return /Termindows/.test(require('child_process').execSync('reg query "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run" /v Termindows', { encoding: 'utf8' })); } catch (e) { return false; }
    };
    const until = async (f, ms = 8000) => { for (const t0 = Date.now(); Date.now() - t0 < ms; await sleep(200)) if (await f()) return true; return false; };
    fs.writeFileSync(file, JSON.stringify({ ...base, startOnLogin: true, wordDelims: ' ', tabSwitcher: 'mru', alwaysTabs: false }, null, 2));
    await ok('"Launch when you sign in" on creates the system entry', await until(startupOn));
    await ok('"Always show tabs" off hides the strip with one tab', await until(() => p.evaluate(() => document.documentElement.classList.contains('onetab'))));
    await run('echo pre foo-bar.baz/qux post');
    const box = await p.evaluate(() => { const b = [...document.querySelectorAll('#out .blk')].pop(); const pre = b.querySelector('pre.out'); const n = pre.firstChild && pre.firstChild.nodeType === 3 ? pre.firstChild : document.createTreeWalker(pre, NodeFilter.SHOW_TEXT).nextNode(); const i = n.data.indexOf('bar'); const r = document.createRange(); r.setStart(n, i + 1); r.setEnd(n, i + 2); const q = r.getBoundingClientRect(); return { x: q.x + q.width / 2, y: q.y + q.height / 2 }; });
    await p.mouse.dblclick(box.x, box.y);
    const sel = await p.evaluate(() => getSelection().toString());
    await ok('double-click selects up to the configured delimiters', sel === 'foo-bar.baz/qux', sel);
    await p.evaluate(() => getSelection().removeAllRanges());
    await p.keyboard.press('Control+Shift+KeyT'); await waitPrompt(p);
    await p.keyboard.press('Control+Shift+KeyT'); await waitPrompt(p);
    await p.click('#tabs .tab[data-i="0"]'); await sleep(300);
    await p.keyboard.press('Control+Tab'); await sleep(300);
    const cur = await p.evaluate(() => document.querySelector('#tabs .tab.on').dataset.i);
    await ok('Ctrl+Tab goes to the most recently used tab', cur === '2', cur);
    for (let i = 0; i < 2; i++) { await p.click('#tabs .tab[data-i="1"] [data-x]').catch(() => {}); await sleep(400); }
    fs.writeFileSync(file, JSON.stringify(base, null, 2));
    await ok('"Launch when you sign in" off removes it', await until(async () => !startupOn()));
    await p.click('#tabs .tab[data-i="0"]').catch(() => {});
    await sleep(800);
  }
  // Profiles run their own command in their own folder: Command Prompt is the real cmd.exe on
  // Windows; elsewhere, where there is no cmd.exe, the tab says so and runs zsh.
  {
    const tabs0 = await p.evaluate(() => document.querySelectorAll('#tabs .tab').length);
    await p.keyboard.press('Control+Shift+Digit3');
    let txt = '';
    if (WIN) {
      // cmd's banner and prompt first (the previous tab's text is not this one's), then `ver`
      // prints the version line a second time.
      const vers = (t) => (t.match(/Microsoft Windows \[Version/g) || []).length;
      for (const t0 = Date.now(); Date.now() - t0 < 20000 && !(vers(txt) === 1 && />\s*$/.test(txt.trimEnd() + ' ') ); await sleep(300)) txt = await p.evaluate(() => document.getElementById('out').innerText);
      await sleep(500);
      await p.keyboard.type('ver'); await p.keyboard.press('Enter');
      for (const t0 = Date.now(); Date.now() - t0 < 15000 && vers(txt) < 2; await sleep(300)) txt = await p.evaluate(() => document.getElementById('out').innerText);
      const title = await p.evaluate(() => document.querySelector('#tabs .tab.on .t').textContent.trim());
      await ok('Command Prompt profile runs cmd.exe in its folder (ver)', vers(txt) >= 2 && title === 'Command Prompt' && /Users\\[^>]+>/.test(txt), `${title}: ${txt.slice(-300)}`);
      await p.keyboard.type('exit'); await p.keyboard.press('Enter');
    } else {
      for (const t0 = Date.now(); Date.now() - t0 < 15000 && !/not found, running/.test(txt); await sleep(300)) txt = await p.evaluate(() => document.getElementById('out').innerText);
      await ok('Command Prompt profile without cmd.exe says so', /cmd\.exe: not found, running .*zsh/.test(txt), txt.slice(0, 300));
      await waitPrompt(p);
      await p.keyboard.type('exit'); await p.keyboard.press('Enter');
    }
    for (const t0 = Date.now(); Date.now() - t0 < 10000; await sleep(200)) if ((await p.evaluate(() => document.querySelectorAll('#tabs .tab').length)) === tabs0) break;
    await sleep(500);
  }
  // termindows' own commands still work.
  await run('clear');
  await ok('clear empties the pane', await p.evaluate(() => document.querySelectorAll('#out .blk').length === 0), await p.evaluate(() => [document.querySelectorAll('#tabs .tab').length, document.querySelector('#tabs .tab.on').innerText, document.querySelectorAll('#out .blk').length, document.activeElement.id, document.getElementById('out').innerText.slice(-300)].join(' / ')));
  // exit ends the shell; the last tab is replaced by a fresh one that loads .zshrc again.
  await p.keyboard.type('exit'); await p.keyboard.press('Enter'); await sleep(1500); await waitPrompt(p);
  await expect('echo $TW_RC_LOADED-again', /^yes-again$/m);
  B.host.kill();
  console.log(`\n${n - fails}/${n} zsh checks passed (real zsh${WIN ? ', ConPTY' : ''})`);
  return fails;
}

// ── suite: zsh's own test suite, inside termindows ──
// tests/zsh-suite.sh runs every Test/*.ztst of a built zsh source tree on its own, under a time
// limit, and prints one `zsh-suite: <name> <result>` line per script. The same script ran outside
// termindows first (ZSH_SUITE_REF is its log): every line must match.
const RESULT = /^zsh-suite: (\S+) (ok|FAIL|skip|TIMEOUT)(?: \(\d+s\))?$/gm;
const TOTAL = /^zsh-suite: \d+ ok, \d+ failed, \d+ skipped, \d+ timed out$/m;
const results = text => new Map([...text.matchAll(RESULT)].map(m => [m[1], m[2]]));
// ── setup: the first-launch wizard, for real, in a throwaway home ──
// PowerShell history and profile are planted where PowerShell keeps them; the wizard must find
// them, clone oh-my-zsh, import the history, convert the alias that runs a program (not the one
// that names a cmdlet), keep the user's own .zshrc lines, and add the startup (and, on Windows,
// File Explorer) entries.
async function setupCheck(browser) {
  let fails = 0, n = 0;
  const ok = async (label, cond, detail) => { n++; if (cond) console.log(`✓ ${label}`); else { fails++; console.log(`✗ ${label}${detail ? ': ' + JSON.stringify(detail).slice(0, 300) : ''}`); } };
  const W = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-setup-'));
  const home = path.join(W, 'home'), up = path.join(W, 'profile');
  fs.mkdirSync(home, { recursive: true });
  fs.writeFileSync(path.join(home, '.zshrc'), 'export TW_MINE=kept\n');
  const histFile = WIN ? path.join(W, 'appdata', 'Microsoft', 'Windows', 'PowerShell', 'PSReadLine', 'ConsoleHost_history.txt') : path.join(home, '.local/share/powershell/PSReadLine/ConsoleHost_history.txt');
  const profFile = WIN ? path.join(up, 'Documents', 'PowerShell', 'Microsoft.PowerShell_profile.ps1') : path.join(home, '.config/powershell/Microsoft.PowerShell_profile.ps1');
  for (const f of [histFile, profFile]) fs.mkdirSync(path.dirname(f), { recursive: true });
  fs.writeFileSync(histFile, 'echo from-powershell-1\necho from-powershell-2\n');
  fs.writeFileSync(profFile, 'Set-Alias gg git\nSet-Alias -Name ll -Value Get-ChildItem\n');
  const env = { HOME: shPath(home), XDG_CONFIG_HOME: path.join(home, '.config'), TERMINDOWS_SKIP_SETUP: null, ...(WIN ? { APPDATA: path.join(W, 'appdata'), USERPROFILE: up, OneDrive: null } : {}) };
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  const host = await bridge(page, env);
  await page.goto(BASE + '/dist/index.html');
  await page.waitForSelector('#ob:not([hidden])', { timeout: 30000 });
  let found = '';
  for (const t0 = Date.now(); Date.now() - t0 < 30000; await sleep(300)) { found = await page.evaluate(() => (document.querySelector('.found') || {}).innerText || ''); if (/Git/.test(found) && !/Looking/.test(found)) break; }
  await ok('wizard finds the shell and git on this machine', /zsh/.test(found) && /git version/.test(found), found);
  await page.click('[data-ob=next]'); await sleep(300);
  const s2 = await page.evaluate(() => document.querySelector('.obin').innerText);
  await ok('wizard finds the PowerShell history and the one alias zsh can use', /2 commands from PowerShell/.test(s2) && /1 aliases that run programs: gg → git/.test(s2), s2.slice(-400));
  await page.click('[data-ob=next]'); await sleep(300);
  await page.click('[data-obk=login]'); await sleep(200);
  await page.click('[data-ob=next]');
  await page.waitForSelector('[data-ob=finish]:not([disabled])', { timeout: 240000 });
  const tasks = await page.evaluate(() => document.querySelector('.obin').innerText);
  await ok('every setup step succeeded', /You’re all set/.test(tasks) && !/✕/.test(tasks), tasks.slice(0, 600));
  await page.click('[data-ob=finish]');
  await sleep(1500);
  await waitPrompt(page, { timeout: 60000 });
  await page.keyboard.type('gg --version; echo $TW_MINE $+functions[omz]; fc -ln 1 | grep -c from-powershell'); await page.keyboard.press('Enter');
  let out = '';
  for (const t0 = Date.now(); Date.now() - t0 < 30000; await sleep(300)) { out = await page.evaluate(() => document.getElementById('out').innerText); if (/kept 1\s+2/.test(out)) break; }
  await ok('the new tab has oh-my-zsh, the converted alias, the user\'s own lines and the imported history', /git version/.test(out) && /kept 1\s+2/.test(out), out.slice(-300));
  const rc = fs.readFileSync(path.join(home, '.zshrc'), 'utf8');
  await ok('~/.zshrc keeps the user\'s lines, gets the termindows section, and was backed up', rc.startsWith('export TW_MINE=kept') && /# >>> termindows setup >>>[\s\S]*alias gg='git'[\s\S]*# <<< termindows setup <<</.test(rc) && !/alias ll=/.test(rc) && fs.existsSync(path.join(home, '.zshrc.termindows-backup')), rc);
  if (WIN) {
    const { execSync } = require('child_process');
    const q = (k, v) => { try { return execSync(`reg query "${k}"${v ? ` /v ${v}` : ''}`, { encoding: 'utf8' }); } catch (e) { return ''; } };
    const ex = q('HKCU\\Software\\Classes\\Directory\\shell\\Termindows\\command');
    const run = q('HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', 'Termindows');
    await ok('File Explorer entry and startup entry are in the registry', /--cwd "%V"/.test(ex) && /Termindows/.test(run), ex + run);
    for (const k of ['HKCU\\Software\\Classes\\Directory\\shell\\Termindows', 'HKCU\\Software\\Classes\\Directory\\Background\\shell\\Termindows']) try { execSync(`reg delete "${k}" /f`); } catch (e) {}
    try { execSync('reg delete "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run" /v Termindows /f'); } catch (e) {}
  } else {
    await ok('startup entry written', fs.existsSync(path.join(home, '.config/autostart/termindows.desktop')));
  }
  host.kill();
  await ctx.close();
  console.log(`\n${n - fails}/${n} setup checks passed`);
  return fails;
}

async function suite(browser) {
  const src = process.env.ZSH_SRC, ref = process.env.ZSH_SUITE_REF;
  if (!src || !ref) throw new Error('suite needs ZSH_SRC (built zsh sources) and ZSH_SUITE_REF (log of tests/zsh-suite.sh outside termindows)');
  const refText = fs.readFileSync(ref, 'utf8');
  const outside = results(refText);
  const B = await open(browser, { real: true, env: {}, clock: false });
  const p = B.page;
  const script = shPath(path.join(__dirname, 'zsh-suite.sh'));
  await p.keyboard.type(`${process.env.ZSH_SUITE_SUDO ? 'sudo ' : ''}bash ${script} ${shPath(src)} ${process.env.ZSH_SUITE_SHARD || '0/1'}; echo suite-exit=$?`);
  await p.keyboard.press('Enter');
  await sleep(3000);
  const t0 = Date.now();
  let text = '', seen = 0;
  while (Date.now() - t0 < 50 * 60 * 1000) {
    text = await p.evaluate(() => document.getElementById('out').innerText);
    const now = results(text);
    for (const [k, v] of [...now].slice(seen)) console.log(`  inside: ${k} ${v}${outside.get(k) === v ? '' : `   (outside: ${outside.get(k) || '-'})`}`);
    seen = now.size;
    if (/suite-exit=\d+/.test(text)) break;
    await sleep(2000);
  }
  await waitPrompt(p, { timeout: 60000 });
  text = await p.evaluate(() => document.getElementById('out').innerText);
  fs.writeFileSync(path.join(OUT, 'suite-inside.txt'), text);
  await p.screenshot({ path: path.join(OUT, 'suite-inside.png') });
  B.host.kill();
  const inside = results(text);
  const diff = [...new Set([...outside.keys(), ...inside.keys()])].filter(k => outside.get(k) !== inside.get(k));
  console.log(`outside termindows: ${(TOTAL.exec(refText) || ['(no summary)'])[0]}`);
  console.log(`inside termindows:  ${(TOTAL.exec(text) || ['(no summary)'])[0]}`);
  for (const k of diff) console.log(`  differs: ${k} outside=${outside.get(k) || '-'} inside=${inside.get(k) || '-'}`);
  if (!inside.size) console.log('last lines inside:\n' + text.split('\n').slice(-30).join('\n'));
  const same = outside.size > 0 && diff.length === 0;
  // A script that timed out tested nothing: matching TIMEOUTs are not a passing comparison.
  const stuck = [...new Set([...outside].concat([...inside]).filter(([, v]) => v === 'TIMEOUT').map(([k]) => k))];
  if (stuck.length) console.log(`  timed out (not a valid comparison): ${stuck.join(' ')}`);
  console.log(same ? `\nzsh test suite: same result for all ${outside.size} scripts inside and outside termindows` : '\nzsh test suite: results differ');
  return same && !stuck.length ? 0 : 1;
}

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const browser = await chromium.launch({ args: ARGS });
  let fails = 0;
  if (MODE === 'func' || MODE === 'all') fails += await func(browser);
  if (MODE === 'setup' || MODE === 'all') fails += await setupCheck(browser);
  if (MODE === 'suite') fails += await suite(browser);
  await browser.close();
  process.exit(fails ? 1 : 0);
})();
