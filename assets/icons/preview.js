// Renders preview.png: each proposal large, at its real sizes, and in context
// (Windows 11 taskbar, title bar), on a dark and a light desktop.
// Usage: node assets/icons/preview.js   (needs playwright)
const { chromium } = require('playwright'); const fs = require('fs'); const path = require('path');
const dir = __dirname;
const uri = f => 'data:image/svg+xml;base64,' + fs.readFileSync(path.join(dir, f)).toString('base64');
const icons = [
  ['a-prompt', 'A · Prompt', 'The prompt alone: ❯ and the caret, on a dark tile.'],
  ['b-panes', 'B · Panes', 'Split panes, the active one holds the prompt.'],
  ['c-window', 'C · Window', 'A terminal window with Windows caption buttons, on a mauve-to-blue tile.'],
];
const pick = (n, s) => uri(n + (s <= 32 ? '-32.svg' : '-1024.svg'));
const other = c => `<span style="width:24px;height:24px;border-radius:6px;background:${c};display:inline-block"></span>`;
function col(n, title, note, light) {
  const fg = light ? '#1c1c24' : '#ececf3', sub = light ? '#5c5c6e' : '#9a9aac';
  const bar = light ? 'rgba(243,243,247,.86)' : 'rgba(32,32,40,.86)', bd = light ? 'rgba(0,0,0,.08)' : 'rgba(255,255,255,.07)';
  const muted = light ? '#cfd0da' : '#3a3a48';
  return `<div class="col">
    <div class="t" style="color:${fg}">${title}</div>
    <img src="${pick(n, 1024)}" width="240" height="240">
    <div class="sizes">${[64, 48, 32, 24, 16].map(s => `<div><img src="${pick(n, s)}" width=${s} height=${s}><span style="color:${sub}">${s}</span></div>`).join('')}</div>
    <div class="taskbar" style="background:${bar};border-color:${bd}">
      ${other(muted)}${other(muted)}<span class="tb-on"><img src="${pick(n, 24)}" width=24 height=24><i style="background:${light ? '#5872ec' : '#9fb4ff'}"></i></span>${other(muted)}
    </div>
    <div class="title" style="background:${light ? '#fff' : '#1e1e2b'};border-color:${bd};color:${fg}">
      <img src="${pick(n, 16)}" width=16 height=16><span>Termindows</span><b style="color:${sub}">—&nbsp;&nbsp;▢&nbsp;&nbsp;✕</b></div>
    ${light ? '' : `<div class="n" style="color:${sub}">${note}</div>`}
  </div>`;
}
const row = light => `<section style="background:${light ? 'linear-gradient(160deg,#eef0f8,#dfe3f1)' : 'linear-gradient(160deg,#17171f,#0c0c11)'}">
  ${icons.map(([n, t, d]) => col(n, t, d, light)).join('')}</section>`;
const html = `<html><head><style>
body{margin:0;font-family:Inter,system-ui,sans-serif;-webkit-font-smoothing:antialiased}
section{display:flex;justify-content:center;gap:56px;padding:40px 48px 36px}
.col{width:300px;display:flex;flex-direction:column;align-items:center;gap:18px}
.t{font-weight:600;font-size:16px;letter-spacing:-.01em}
.sizes{display:flex;align-items:flex-end;gap:16px}
.sizes div{display:flex;flex-direction:column;align-items:center;gap:6px}
.sizes span{font-size:10px;font-variant-numeric:tabular-nums}
.taskbar{display:flex;gap:14px;align-items:center;padding:8px 14px;border-radius:10px;border:1px solid;backdrop-filter:blur(20px)}
.tb-on{position:relative;display:inline-flex;padding:4px;border-radius:6px;background:rgba(127,127,160,.16)}
.tb-on i{position:absolute;left:50%;bottom:-3px;width:14px;height:3px;border-radius:2px;transform:translateX(-50%)}
.title{width:260px;display:flex;align-items:center;gap:8px;padding:8px 12px;border-radius:8px 8px 0 0;border:1px solid;font-size:12px}
.title b{margin-left:auto;font-weight:400;font-size:11px}
.n{font-size:12px;text-align:center;line-height:1.5;max-width:260px}
</style></head><body>${row(false)}${row(true)}</body></html>`;
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1120, height: 600 }, deviceScaleFactor: 2 });
  await p.setContent(html); await p.waitForTimeout(400);
  await p.screenshot({ path: path.join(dir, 'preview.png'), fullPage: true }); await b.close();
})();
