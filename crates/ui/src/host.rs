//! The real terminal, in the desktop app. Each terminal pane owns a pseudo-terminal on the host
//! (`crates/desktop`) running an interactive zsh that loaded the user's `.zshrc`, and a
//! [`termindows_vt::Terminal`] here that interprets everything it prints.
//!
//! The shell integration installed by the host marks each command with private OSC sequences
//! (`6973;C` when it starts, `6973;D;code;ms;home;pwd` when the next prompt is due), so the output
//! of every command lands in the same blocks the mock-up draws, under the same prompt; the shell's
//! own prompt and line editor stay hidden. While a command runs, keys go straight to the
//! terminal; full-screen programs (vim, less, htop) get the whole pane; a shell without the
//! integration (`cmd.exe`) is shown as a plain terminal screen.
//!
//! Without a host (a page opened without termindows-serve's token) `real` stays `None` and the
//! page says that no shell is connected.

use crate::app::*;
use crate::dom;
use crate::shell::Meta;
use crate::util::esc;
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use termindows_vt::{Cell, Color, Event, KeyMods, Line, Screen, Terminal, BOLD, DIM, HIDDEN, INVERSE, ITALIC, STRIKE, UNDERLINE};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsValue;

/// Commands the UI keeps for itself even with a real shell behind it.
// Handled by the UI itself. Everything else, `claude` included (the real Claude Code), runs in the
// pane's shell.
const UI_BUILTINS: &[&str] = &["theme", "clear"];
const SCROLLBACK: usize = 5000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// The shell is loading its startup files.
    Starting,
    /// At the prompt: the UI's own line editor has the keyboard.
    Prompt,
    /// A line was sent; waiting for the shell to start it.
    Sent,
    /// A command runs; keys go to the terminal.
    Running,
}

/// Where a finished command's output lies, kept until the next command: a terminal that paints
/// late (ConPTY) can still fill it in.
#[derive(Clone, Copy)]
pub struct Done {
    run: u64,
    from: usize,
}

pub struct TermState {
    pub vt: Terminal,
    pub phase: Phase,
    /// The running command's block (`Block::run_id`).
    pub run: Option<u64>,
    /// Absolute line where the running command's output starts.
    pub start: usize,
    /// Lines typed or pasted while a command runs, in order.
    pub queue: VecDeque<String>,
    pub size: (usize, usize),
    /// No shell integration: the pane shows the terminal screen itself.
    pub raw: bool,
    pub exited: Option<i32>,
    /// Host-side path of the working directory (completion, new panes).
    pub native_cwd: Option<String>,
    paint_due: bool,
    done: Option<Done>,
    /// The line sent to the shell, which its line editor echoes before the output.
    echo: String,
    /// A Tab waiting for zsh's matches: the input it was asked for.
    comp_req: Option<(String, usize)>,
    /// The shell is taking long to start (a question from a startup file?): show its screen.
    pub slow_start: bool,
    /// zsh's line editor is waiting for input (it switched bracketed paste on, or time passed).
    zle_ready: bool,
}

impl TermState {
    /// Where the running command's output starts: where the shell said, or higher when the
    /// program drew above it (full redraws on the main screen, like top or watch).
    fn out_start(&self) -> usize {
        // A clear since the command started: before its start, ConPTY repainting the screen; after
        // it, the program clearing its own screen to draw the next one (Claude Code's steps). Either
        // way the block shows what is on the screen from there, as a terminal would.
        match self.vt.primary().cleared() {
            Some(t) => t,
            None => self.skip_echo(self.start),
        }
    }
    /// ConPTY can paint the line editor's echo of the command after the start mark: when the
    /// output begins with exactly the line that was sent, that is the echo, not output.
    fn skip_echo(&self, from: usize) -> usize {
        let want = self.echo.trim();
        if want.is_empty() {
            return from;
        }
        let sc = self.vt.primary();
        let (mut text, mut end) = (String::new(), from);
        while let Some(l) = sc.line_abs(end) {
            for c in &l.cells {
                if c.wide != 2 {
                    text.push(c.ch);
                }
            }
            end += 1;
            if !l.wrapped {
                break;
            }
        }
        if text.trim() == want { end } else { from }
    }
    /// The finished command's output: from its start to where the cursor was when the shell
    /// reported the end (the prompt is drawn from there).
    fn done_html(&self, d: &Done) -> String {
        // The shell's own prompt is empty, so the line editor's cursor marks where the output ends:
        // the lines above it, and the start of its own line when output ended without a newline.
        let sc = self.vt.primary();
        // A redraw from the top can also arrive after the end mark (ConPTY).
        let from = match sc.cleared() {
            Some(c) if c < d.from => c,
            _ if d.from == self.start => self.skip_echo(d.from),
            _ => d.from,
        };
        let (row, col) = (sc.cursor_abs(), sc.cursor().1);
        if col == 0 {
            lines_html(sc, from, row, None, None)
        } else {
            lines_html(sc, from, row + 1, None, Some(col))
        }
    }
}

thread_local! {
    /// Lines typed in the desktop app before the host answered `init`.
    static EARLY: std::cell::RefCell<Vec<(u32, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    static MOTD: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static CMDS: std::cell::RefCell<Option<HashSet<String>>> = const { std::cell::RefCell::new(None) };
}

/// With a real shell: whether `c` is a command it can run (a path, or a name the shell knows).
/// `None` before the shell has answered.
pub fn real_known(c: &str) -> Option<bool> {
    CMDS.with(|k| k.borrow().as_ref().map(|set| set.contains(c) || c.contains('/') || c.contains('\\') || c.contains('=') || c.starts_with('$') || c.starts_with('(')))
}

/// The welcome line once the real shell is known.
/// A message for the desktop app's host.
pub fn send_pub(v: Value) {
    send(v);
}

/// Desktop app: writes the settings to settings.json (the host does; nothing in the browser).
pub fn save_settings_file(json: &str) {
    if dom::is_app() {
        if let Ok(v) = serde_json::from_str::<Value>(json) {

            send(json!({ "t": "cfg-save", "settings": v }));
        }
    }
}

thread_local! {
    static INITED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The tabs of this window (profile and folder of each), for "open tabs from the previous session".
pub const TABS_KEY: &str = "termindows-tabs";

impl App {
    /// Remembers the open tabs: profile and real folder of each tab's focused pane.
    pub fn save_tabs(&self) {
        if self.real.is_none() {
            return;
        }
        let list: Vec<Value> = (0..self.tabs.len())
            .filter_map(|i| match &self.tabs[i] {
                Tab::Term { sid, fp, .. } => {
                    let s = self.sess(fp.unwrap_or(*sid));
                    Some(json!({ "p": s.profile, "d": s.rcwd }))
                }
                _ => None,
            })
            .collect();
        dom::storage_set(TABS_KEY, &Value::Array(list).to_string());
    }
    /// The launch size (columns × rows of the terminal) and centering, measured in the page: the
    /// window grows or shrinks by the difference.
    pub fn fit_launch_size(&mut self) {
        if self.cfg.s("launchMode") != "default" || self.tabs.is_empty() || self.is_set() {
            return;
        }
        let term = dom::id("term");
        let (w, h) = (term.client_width() as f64, term.client_height() as f64);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let cw = self.char_w();
        let rowh = if self.cfg.n("fontSize") >= 16.0 { 24.0 } else { 20.0 };
        // Inverse of pane_size(): cols = (w - 12 - 32) / cw, rows = (h - 8) / rowh.
        let want_w = self.cfg.n("cols").clamp(10.0, 300.0) * cw + 44.0 + 0.5;
        let want_h = self.cfg.n("rows").clamp(5.0, 120.0) * rowh + 8.0 + 0.5;
        dom::ipc(&json!({ "t": "win-fit", "dw": (want_w - w).round(), "dh": (want_h - h).round(), "center": self.cfg.b("center") }).to_string());
    }
}

pub fn real_motd() -> Option<String> {
    MOTD.with(|m| m.borrow().clone())
}

/// With a real shell: the command names starting with `w`, for Tab on the first word.
pub fn real_commands(w: &str) -> Option<Vec<String>> {
    CMDS.with(|k| {
        k.borrow().as_ref().map(|set| {
            let mut v: Vec<String> = set.iter().filter(|c| c.starts_with(w)).cloned().collect();
            v.sort();
            v.truncate(200);
            v
        })
    })
}

pub fn install_listener() {
    let cb = Closure::<dyn FnMut(JsValue)>::new(|v: JsValue| {
        let text = js_sys::JSON::stringify(&v).ok().and_then(|s| s.as_string()).unwrap_or_default();
        if let Ok(msg) = serde_json::from_str::<Value>(&text) {
            with(|a| a.host_msg(&msg));
        }
    });
    js_sys::Reflect::set(&dom::win(), &"__termindowsHost".into(), cb.as_ref()).unwrap();
    cb.forget();
    send(json!({ "t": "init" }));
}

fn send(v: Value) {
    dom::ipc(&v.to_string());
}

/// `/home/me/x` under `home` → `["~","x"]`; elsewhere `["/","c","Windows"]`.
pub fn disp_path(pwd: &str, home: &str) -> Vec<String> {
    let home = home.trim_end_matches('/');
    let rest = if !home.is_empty() && pwd == home {
        Some("")
    } else if !home.is_empty() {
        pwd.strip_prefix(home).and_then(|r| r.strip_prefix('/'))
    } else {
        None
    };
    match rest {
        Some(r) => std::iter::once("~".to_string()).chain(r.split('/').filter(|x| !x.is_empty()).map(str::to_string)).collect(),
        None => std::iter::once("/".to_string()).chain(pwd.split('/').filter(|x| !x.is_empty()).map(str::to_string)).collect(),
    }
}

// ── Screen → HTML, with the mock-up's colours ──

fn ansi_var(i: u8) -> &'static str {
    ["var(--s1)", "var(--red)", "var(--green)", "var(--yellow)", "var(--blue)", "var(--pink)", "var(--teal)", "var(--sub1)", "var(--o1)", "var(--red)", "var(--green)", "var(--yellow)", "var(--blue)", "var(--pink)", "var(--teal)", "var(--text)"][i as usize & 15]
}
fn css_color(c: Color) -> Option<String> {
    match c {
        Color::Default => None,
        Color::Idx(n) if n < 16 => Some(ansi_var(n).to_string()),
        Color::Idx(n) if n < 232 => {
            let n = n - 16;
            let v = |x: u8| if x == 0 { 0 } else { 55 + x as u32 * 40 };
            Some(format!("rgb({},{},{})", v(n / 36), v((n / 6) % 6), v(n % 6)))
        }
        Color::Idx(n) => {
            let g = 8 + (n as u32 - 232) * 10;
            Some(format!("rgb({g},{g},{g})"))
        }
        Color::Rgb(r, g, b) => Some(format!("rgb({r},{g},{b})")),
    }
}
fn cell_css(c: &Cell) -> String {
    let st = c.style;
    let (mut fg, mut bg) = (css_color(st.fg), css_color(st.bg));
    if st.flags & INVERSE != 0 {
        let f = fg.take().unwrap_or_else(|| "var(--text)".into());
        let b = bg.take().unwrap_or_else(|| "var(--base)".into());
        fg = Some(b);
        bg = Some(f);
    }
    let mut s = String::new();
    if st.flags & HIDDEN != 0 {
        s += "color:transparent;";
    } else if let Some(f) = fg {
        s += &format!("color:{f};");
    }
    if let Some(b) = bg {
        s += &format!("background:{b};");
    }
    if st.flags & BOLD != 0 {
        s += "font-weight:700;";
    }
    if st.flags & DIM != 0 {
        s += "opacity:.6;";
    }
    if st.flags & ITALIC != 0 {
        s += "font-style:italic;";
    }
    match (st.flags & UNDERLINE != 0, st.flags & STRIKE != 0) {
        (true, true) => s += "text-decoration:underline line-through;",
        (true, false) => s += "text-decoration:underline;",
        (false, true) => s += "text-decoration:line-through;",
        _ => {}
    }
    s
}

/// One line as HTML; `cursor` is the cursor's column when it sits on this line.
fn line_html(l: &Line, cursor: Option<usize>, pad_to: usize) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let mut run_css = String::new();
    let flush = |out: &mut String, run: &mut String, css: &str| {
        if run.is_empty() {
            return;
        }
        if css.is_empty() {
            out.push_str(&esc(run));
        } else {
            out.push_str(&format!(r#"<span style="{css}">{}</span>"#, esc(run)));
        }
        run.clear();
    };
    // Trailing blank cells are not drawn (except up to the cursor or `pad_to`).
    let mut end = l.cells.len();
    while end > 0 && l.cells[end - 1].is_blank() {
        end -= 1;
    }
    let end = end.max(pad_to).max(cursor.map(|c| c + 1).unwrap_or(0));
    let blank = Cell::default();
    for col in 0..end {
        let c = l.cells.get(col).unwrap_or(&blank);
        if c.wide == 2 {
            continue;
        }
        let mut text = c.ch.to_string();
        if let Some(m) = &c.comb {
            text.push_str(m);
        }
        if cursor == Some(col) {
            flush(&mut out, &mut run, &run_css);
            if col >= l.cells.len() || c.ch == ' ' && c.is_blank() {
                out.push_str(r#"<span class="cur end"></span>"#);
            } else {
                out.push_str(&format!(r#"<span class="cur">{}</span>"#, esc(&text)));
            }
            continue;
        }
        let css = cell_css(c);
        if css != run_css {
            flush(&mut out, &mut run, &run_css);
            run_css = css;
        }
        run.push_str(&text);
    }
    flush(&mut out, &mut run, &run_css);
    out
}

/// Lines `from..to` (absolute) of a screen, trailing empty lines dropped. Lines the terminal
/// wrapped itself are joined again, so the page wraps them at word boundaries like the mock-up's
/// blocks (and copying gives the original line).
fn lines_html(sc: &Screen, from: usize, to: usize, cursor: Option<(usize, usize)>, last_cols: Option<usize>) -> String {
    let mut lines: Vec<String> = vec![];
    let mut last_non_empty = 0;
    let mut joining = false;
    for abs in from..to {
        let Some(l) = sc.line_abs(abs) else { continue };
        // The last line may end where the next prompt begins.
        let cut;
        let l = match last_cols {
            Some(c) if abs + 1 == to => {
                let mut x = l.clone();
                x.cells.truncate(c);
                x.wrapped = false;
                cut = x;
                &cut
            }
            _ => l,
        };
        let cur = cursor.filter(|(r, _)| *r == abs).map(|(_, c)| c);
        let h = line_html(l, cur, if l.wrapped { sc.cols() } else { 0 });
        if joining {
            lines.last_mut().unwrap().push_str(&h);
        } else {
            lines.push(h);
        }
        if !lines.last().unwrap().is_empty() {
            last_non_empty = lines.len();
        }
        joining = l.wrapped;
    }
    lines.truncate(last_non_empty);
    lines.join("\n")
}

/// The visible screen, every row, for full-screen programs and plain terminals.
fn screen_html(t: &Terminal, with_scrollback: bool) -> String {
    let sc = t.screen();
    let (crow, ccol) = sc.cursor();
    let top = if with_scrollback { sc.end_abs() - sc.rows() - (sc.end_abs() - sc.rows()).min(SCROLLBACK) } else { sc.end_abs() - sc.rows() };
    let cur_abs = sc.end_abs() - sc.rows() + crow;
    let mut rows = vec![];
    for abs in top..sc.end_abs() {
        let Some(l) = sc.line_abs(abs) else { continue };
        let cur = (t.cursor_visible && abs == cur_abs).then_some(ccol);
        rows.push(line_html(l, cur, 0));
    }
    rows.join("\n")
}

impl App {
    fn term(&self, sid: u32) -> Option<&TermState> {
        self.sessions.get(&sid).and_then(|s| s.term.as_deref())
    }
    fn term_mut(&mut self, sid: u32) -> Option<&mut TermState> {
        self.sessions.get_mut(&sid).and_then(|s| s.term.as_deref_mut())
    }

    /// The pane shows the terminal screen rather than blocks (full-screen program, plain shell).
    pub fn screen_mode(&self, sid: u32) -> bool {
        self.term(sid).map(|t| t.raw || t.vt.alt_screen() || (t.slow_start && t.phase == Phase::Starting)).unwrap_or(false)
    }
    /// Keys go to the terminal rather than the UI's line editor.
    pub fn raw_keys(&self, sid: u32) -> bool {
        self.term(sid).map(|t| t.exited.is_none() && (t.raw || matches!(t.phase, Phase::Sent | Phase::Running) || t.vt.alt_screen() || (t.slow_start && t.phase == Phase::Starting))).unwrap_or(false)
    }
    /// A command is running in this pane (the UI prompt is hidden).
    pub fn busy(&self, sid: u32) -> bool {
        self.term(sid).map(|t| t.raw || matches!(t.phase, Phase::Sent | Phase::Running | Phase::Starting) && t.exited.is_none()).unwrap_or(false)
    }
    pub fn screen_html(&self, sid: u32) -> String {
        match self.term(sid) {
            Some(t) => format!(r#"<pre class="out tscr">{}</pre>"#, screen_html(&t.vt, t.raw)),
            None => String::new(),
        }
    }

    /// Opens the pseudo-terminal for a new pane (desktop app only).
    pub fn open_term(&mut self, sid: u32, cwd: Option<String>) {
        if self.real.is_none() || self.term(sid).is_some() {
            return;
        }
        // zsh's profile runs the detected shell (integrated when it is zsh or bash); the others
        // (PowerShell, cmd) show their own screen. The host's `opened` settles it.
        let prof = self.sess(sid).profile.clone();
        let raw = prof != "zsh" || !self.real.as_ref().unwrap().integrated;
        let (rows, cols) = self.pane_size(sid).unwrap_or((24, 80));
        self.sess_mut(sid).term = Some(Box::new(TermState {
            vt: Terminal::new(rows, cols, SCROLLBACK),
            phase: Phase::Starting,
            run: None,
            start: 0,
            queue: VecDeque::new(),
            size: (rows, cols),
            raw,
            exited: None,
            native_cwd: cwd.clone(),
            paint_due: false,
            done: None,
            echo: String::new(),
            comp_req: None,
            zle_ready: false,
            slow_start: false,
        }));
        let (cmd, dir) = (self.cfg.s(&format!("{prof}Cmd")), self.cfg.s(&format!("{prof}Dir")));
        send(json!({ "t": "open", "sid": sid, "rows": rows, "cols": cols, "cwd": cwd, "cmd": cmd, "dir": dir }));
        dom::set_timeout(2500.0, move || {
            with(|a| {
                if let Some(t) = a.term_mut(sid) {
                    if t.phase == Phase::Starting {
                        t.slow_start = true;
                        a.refresh_session(sid);
                    }
                }
            })
        });
    }
    pub fn close_term(&mut self, sid: u32) {
        if let Some(s) = self.sessions.get_mut(&sid) {
            if s.term.take().is_some() {
                send(json!({ "t": "close", "sid": sid }));
            }
        }
    }

    /// Rows and columns that fit the pane, measured like the status bar does.
    fn pane_size(&mut self, sid: u32) -> Option<(usize, usize)> {
        let el = if self.cur_sid() == Some(sid) { Some(dom::id("term")) } else { dom::q_in(&dom::id("panes"), &format!(r#"[data-pane="{sid}"]"#)) }?;
        // Both sizes ignore the scrollbars, shown or not: a size that flips when one appears (a
        // line a hair too wide under display scaling brings the horizontal one) makes the shell
        // reflow and repaint, which can bring it back, and so on.
        let (w, h) = (el.offset_width() as f64 - 12.0, el.offset_height() as f64);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let cw = self.char_w();
        let rowh = if self.cfg.n("fontSize") >= 16.0 { 24.0 } else { 20.0 };
        let cols = ((w - 32.0) / cw).floor().max(20.0) as usize;
        let rows = ((h - 8.0) / rowh).floor().max(5.0) as usize;
        Some((rows, cols))
    }
    /// Tells every visible terminal its size after a layout change.
    pub fn sync_term_sizes(&mut self) {
        if self.real.is_none() || self.tabs.is_empty() || self.is_set() {
            return;
        }
        for sid in self.tab_leaves(self.cur) {
            let Some(size) = self.pane_size(sid) else { continue };
            let Some(t) = self.term_mut(sid) else { continue };
            if t.size != size {
                t.size = size;
                // The shell may repaint its whole screen after a resize: the last block is final.
                t.done = None;
                t.vt.resize(size.0, size.1);
                send(json!({ "t": "resize", "sid": sid, "rows": size.0, "cols": size.1 }));
            }
        }
    }

    /// Runs `line` in the pane's real shell. Returns false for Termindows' own commands.
    pub fn real_exec(&mut self, id: u32, line: &str, snap_cwd: &[String], snap_branch: Option<String>) -> bool {
        if self.term(id).is_none() {
            // Shell not started yet: the line waits for it.
            if self.real.is_none() {
                let t = crate::util::trim(line);
                let first = t.split_whitespace().next().unwrap_or("");
                if !t.is_empty() && !UI_BUILTINS.contains(&first) {
                    EARLY.with(|e| e.borrow_mut().push((id, line.to_string())));
                    return true;
                }
            }
            return false;
        }
        let t = crate::util::trim(line);
        let first = t.split_whitespace().next().unwrap_or("");
        if t.is_empty() || UI_BUILTINS.contains(&first) {
            return false;
        }
        let ready = self.term(id).map(|t| t.phase == Phase::Prompt && t.zle_ready && t.queue.is_empty()).unwrap_or(false);
        if !ready {
            self.term_mut(id).unwrap().queue.push_back(line.to_string());
            return true;
        }
        self.start_command(id, line, snap_cwd.to_vec(), snap_branch);
        true
    }

    fn start_command(&mut self, id: u32, line: &str, snap_cwd: Vec<String>, snap_branch: Option<String>) {
        self.push_block(id, line, snap_cwd, snap_branch);
        let t = self.term_mut(id).unwrap();
        // As a paste, so zle takes the line as text (no completion on tabs, no keymaps).
        let data = if t.vt.bracketed_paste { format!("\x1b[200~{line}\x1b[201~\r") } else { format!("{line}\r") };
        send(json!({ "t": "write", "sid": id, "data": data }));
        self.refresh_session(id);
    }

    /// A block for a command about to run, under the prompt as it is now.
    fn push_block(&mut self, id: u32, line: &str, snap_cwd: Vec<String>, snap_branch: Option<String>) {
        self.exec_id += 1;
        let run_id = self.exec_id;
        let now = dom::now();
        let body = self.hl(line);
        let prompt = App::prompt_html(&snap_cwd, snap_branch.as_deref(), &body, &Meta { code: 0, dur: 0, t: now });
        self.sess_mut(id).blocks.push(Block {
            cmd: line.to_string(),
            code: 0,
            prompt,
            out: String::new(),
            run_id: Some(run_id),
            real_id: run_id,
            snap: Some(Snap { cwd: snap_cwd, branch: snap_branch, t: now }),
        });
        let t = self.term_mut(id).unwrap();
        t.phase = Phase::Sent;
        t.run = Some(run_id);
        t.echo = line.to_string();
        t.zle_ready = false;
        // The previous block is final now; what scrolled away is in the blocks already.
        t.done = None;
        let keep = t.vt.primary().cursor_abs();
        t.vt.primary_mut().trim_before(keep);
        // Until the shell says where the output starts, assume the line after the prompt
        // (a parse error or a continuation prompt shows there).
        t.start = t.vt.primary().cursor_abs() + 1;
    }

    /// Tab with a real zsh: asks zsh's completion system for the matches of the word before the
    /// cursor (they come back in an `M` mark). False when the shell cannot be asked now.
    pub fn zsh_complete(&mut self, id: u32, buf: &str, pos: usize) -> bool {
        let Some(t) = self.term(id) else { return false };
        if t.raw || t.phase != Phase::Prompt || !t.zle_ready || !t.queue.is_empty() {
            return false;
        }
        let before = crate::util::cslice(buf, 0, pos);
        let t = self.term_mut(id).unwrap();
        // The previous block is final: the line editor is about to draw on its own line.
        t.done = None;
        t.comp_req = Some((buf.to_string(), pos));
        send(json!({ "t": "write", "sid": id, "data": format!("\x1b[200~{before}\x1b[201~\x1b[6973~") }));
        true
    }

    /// Keyboard input for a running program.
    pub fn term_key(&mut self, sid: u32, key: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        let Some(t) = self.term(sid) else { return false };
        let Some(data) = termindows_vt::encode_key(key, KeyMods { ctrl, alt, shift }, t.vt.app_cursor) else { return false };
        send(json!({ "t": "write", "sid": sid, "data": data }));
        true
    }
    pub fn term_text(&mut self, sid: u32, text: &str, paste: bool) {
        let Some(t) = self.term(sid) else { return };
        let data = if paste && t.vt.bracketed_paste { format!("\x1b[200~{text}\x1b[201~") } else { text.replace("\r\n", "\r").replace('\n', "\r") };
        send(json!({ "t": "write", "sid": sid, "data": data }));
    }

    pub fn host_msg(&mut self, m: &Value) {
        let sid = m["sid"].as_u64().unwrap_or(0) as u32;
        match m["t"].as_str() {
            Some("init") => self.host_init(m),
            Some("comp") => {
                if !self.sessions.contains_key(&sid) {
                    return;
                }
                let items = m["items"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                self.complete_with(sid, m["buf"].as_str().unwrap_or(""), m["pos"].as_u64().unwrap_or(0) as usize, items);
                if self.cur_sid() == Some(sid) {
                    self.render_live();
                }
            }
            Some("hist") => {
                let lines: Vec<String> = m["lines"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                if let Some(s) = self.sessions.get_mut(&sid) {
                    let typed = std::mem::take(&mut s.hist);
                    s.hist = lines;
                    s.hist.extend(typed);
                }
            }
            Some("clip") => {
                let t = m["text"].as_str().unwrap_or("").to_string();
                if !t.is_empty() {
                    self.paste_text(&t);
                }
            }
            Some("setup-found") => {
                self.setup_found = Some(m.clone());
                if self.ob.is_some() {
                    self.ob_render();
                }
            }
            Some("setup-task") => {
                let Some(o) = self.ob.as_mut() else { return };
                let i = m["i"].as_u64().unwrap_or(0) as usize;
                if let Some(t) = o.tasks.get_mut(i) {
                    t.st = match m["st"].as_str() {
                        Some("run") => "run",
                        Some("done") => "done",
                        _ => "fail",
                    };
                    if let Some(ms) = m["ms"].as_f64() {
                        t.ms = ms;
                    }
                    if let Some(msg) = m["msg"].as_str().filter(|x| !x.is_empty()) {
                        t.d = msg.to_string();
                    }
                }
                self.ob_render();
            }
            Some("setup-done") => {
                if let Some(o) = self.ob.as_mut() {
                    o.done = true;
                }
                self.ob_render();
                if let Some(b) = dom::q_in(&dom::id("ob"), "[data-ob=finish]") {
                    dom::focus(&b);
                }
            }
            Some("cfg-file") => {
                // settings.json changed on disk (an editor): it is the settings now.
                if let Some(e) = m["error"].as_str() {
                    self.toast(e);
                    return;
                }
                let dirty = self.is_dirty();
                let was = self.cfg.b("startOnLogin");
                self.cfg = crate::cfg::Cfg::from_value(&m["settings"]);
                self.sync_startup(was);
                dom::storage_set(crate::cfg::KEY, &self.cfg.to_json());
                if self.draft.is_some() && !dirty {
                    self.draft = Some(self.cfg.clone());
                }
                self.apply_cfg();
                self.render_all();
                self.toast("Settings reloaded from settings.json");
            }
            Some("opened") => {
                let integrated = m["integrated"].as_bool().unwrap_or(false);
                let Some(s) = self.sessions.get_mut(&sid) else { return };
                s.shell_name = m["name"].as_str().map(str::to_string);
                // Where it started (an integrated shell then reports each folder it moves to).
                if s.rcwd.is_none() {
                    s.rcwd = m["cwd"].as_str().map(str::to_string);
                }
                if let Some(n) = m["note"].as_str() {
                    s.motd += &format!(r#"<div class="motd">{}</div>"#, crate::util::esc(n));
                }
                if let Some(t) = s.term.as_deref_mut() {
                    t.raw = !integrated;
                }
                self.refresh_session(sid);
            }
            Some("pty") => self.pty_output(sid, m["data"].as_str().unwrap_or("")),
            Some("report-saved") => {
                let path = m["path"].as_str().unwrap_or("");
                if let Some(sid) = self.cur_sid() {
                    self.sess_mut(sid).motd += &format!(r#"<div class="motd">Diagnostic report saved: {}</div>"#, crate::util::esc(path));
                    self.refresh_session(sid);
                }
            }
            Some("update") => {
                self.update = m["version"].as_str().map(str::to_string);
                self.render_status();
            }
            Some("place") => {
                let Some(s) = self.sessions.get_mut(&sid) else { return };
                s.branch = m["branch"].as_str().map(str::to_string);
                s.rcwd = m["native"].as_str().map(str::to_string);
                if let Some(t) = s.term.as_deref_mut() {
                    t.native_cwd = s.rcwd.clone();
                }
                if self.term(sid).map(|t| t.phase == Phase::Prompt).unwrap_or(false) {
                    self.refresh_session(sid);
                }
            }
            Some("exit") => {
                let code = m["code"].as_i64().unwrap_or(0) as i32;
                let Some(t) = self.term_mut(sid) else { return };
                t.exited = Some(code);
                // `exit` (or the shell dying) closes the pane.
                self.finish_command(sid, code, None);
                if self.cur_sid() == Some(sid) {
                    self.sess_mut(sid).term = None;
                    self.close_pane();
                } else {
                    self.sess_mut(sid).motd += &format!(r#"<div class="motd">[process exited with code {code}]</div>"#);
                    self.refresh_session(sid);
                }
            }
            _ => {}
        }
    }

    /// "Save a diagnostic report": the UI's view of each terminal goes to the host, which writes
    /// it with the terminals' recent traffic to the logs folder.
    pub fn diag_report(&mut self) {
        let mut r = format!("current tab's terminal: {:?}\n", self.cur_sid());
        let mut sids: Vec<u32> = self.sessions.keys().copied().collect();
        sids.sort();
        for sid in sids {
            let Some(t) = self.term(sid) else { continue };
            let v = &t.vt;
            let s = v.screen();
            r += &format!(
                "\n=== terminal {sid}: phase {:?}, raw {}, exited {:?}, size {:?}, alt screen {}, cursor visible {}, bracketed paste {}, mouse {} (sgr {}), app cursor {}, app keypad {}, zle ready {}, queued {}\n",
                t.phase, t.raw, t.exited, v.size(), v.alt_screen(), v.cursor_visible, v.bracketed_paste, v.mouse, v.mouse_sgr, v.app_cursor, v.app_keypad, t.zle_ready, t.queue.len()
            );
            r += &format!("cursor {:?}; screen:\n", s.cursor());
            for row in 0..s.rows() {
                r += &format!("|{}\n", s.row(row).text());
            }
        }
        send(json!({ "t": "report", "ui": r }));
    }

    fn pty_output(&mut self, sid: u32, mut data: &str) {
        if self.term(sid).is_none() {
            return;
        }
        while !data.is_empty() {
            let t = self.term_mut(sid).unwrap();
            let (n, ev) = t.vt.feed_until_event(data);
            data = &data[n..];
            let replies = t.vt.take_replies();
            if !replies.is_empty() {
                send(json!({ "t": "write", "sid": sid, "data": String::from_utf8_lossy(&replies) }));
            }
            match ev {
                Some(Event::Osc(o)) => {
                    if let Some(rest) = o.strip_prefix("6973;") {
                        self.shell_mark(sid, rest);
                    }
                }
                Some(Event::Title(_)) | Some(Event::Bell) | None => {}
            }
        }
        if let Some(t) = self.term_mut(sid) {
            if t.phase == Phase::Prompt && t.vt.bracketed_paste {
                t.zle_ready = true;
            }
        }
        self.repaint_done(sid);
        self.flush_queue(sid);
        self.schedule_paint(sid);
    }

    /// Sends the next queued line once the line editor is ready for it.
    fn flush_queue(&mut self, sid: u32) {
        let ready = self.term(sid).map(|t| t.phase == Phase::Prompt && t.zle_ready && !t.queue.is_empty()).unwrap_or(false);
        if ready {
            let next = self.term_mut(sid).unwrap().queue.pop_front().unwrap();
            let (cwd, b) = (self.sess(sid).cwd.clone(), self.sess(sid).branch.clone());
            self.start_command(sid, &next, cwd, b);
        }
    }

    /// Output that lands in a finished block after the fact (a terminal painting late).
    fn repaint_done(&mut self, sid: u32) {
        let Some(t) = self.term(sid) else { return };
        let Some(d) = t.done.filter(|_| t.phase == Phase::Prompt) else { return };
        let out = t.done_html(&d);
        let s = self.sess_mut(sid);
        if let Some(b) = s.blocks.iter_mut().find(|b| b.real_id == d.run) {
            if b.out != out {
                b.out = out;
                self.refresh_session(sid);
            }
        }
    }

    /// Marks from the shell integration.
    fn shell_mark(&mut self, sid: u32, mark: &str) {
        let mut f = mark.splitn(5, ';');
        match f.next() {
            Some("C") => {
                let t = self.term_mut(sid).unwrap();
                if t.phase == Phase::Prompt {
                    // A line the shell read by itself (typed ahead while the previous command
                    // ran): zle just echoed it on the line the cursor is on.
                    let p = t.vt.primary();
                    let (row, col) = (p.cursor_abs(), p.cursor().1);
                    let echo = if col > 0 { row } else { row.saturating_sub(1) };
                    let cmd = p.line_abs(echo).map(|l| l.text()).unwrap_or_default();
                    if let Some(d) = t.done.take() {
                        let out = lines_html(p, d.from, echo, None, None);
                        if let Some(b) = self.sess_mut(sid).blocks.iter_mut().find(|b| b.real_id == d.run) {
                            b.out = out;
                        }
                    }
                    let (cwd, b) = (self.sess(sid).cwd.clone(), self.sess(sid).branch.clone());
                    self.push_block(sid, &cmd, cwd, b);
                    let t = self.term_mut(sid).unwrap();
                    t.phase = Phase::Running;
                    t.start = echo + 1;
                    t.vt.primary_mut().reset_marks();
                    self.refresh_session(sid);
                } else if t.phase == Phase::Sent {
                    t.phase = Phase::Running;
                    // After the echoed line: the editor's newline may come after the mark (ConPTY).
                    let p = t.vt.primary();
                    t.start = p.cursor_abs() + usize::from(p.cursor().1 > 0);
                    t.vt.primary_mut().reset_marks();
                }
            }
            Some("D") => {
                let code: i32 = f.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                let ms: i64 = f.next().and_then(|x| x.parse().ok()).unwrap_or(-1);
                let home = f.next().unwrap_or("").to_string();
                let pwd = f.next().unwrap_or("").to_string();
                let was = self.term(sid).unwrap().phase;
                if matches!(was, Phase::Sent | Phase::Running) {
                    self.finish_command(sid, code, (ms >= 0).then_some(ms as i32));
                }
                let s = self.sess_mut(sid);
                if !pwd.is_empty() {
                    s.cwd = disp_path(&pwd, &home);
                }
                if matches!(was, Phase::Sent | Phase::Running | Phase::Starting) {
                    s.last = code;
                }
                let t = self.term_mut(sid).unwrap();
                t.phase = Phase::Prompt;
                send(json!({ "t": "place", "sid": sid, "pwd": pwd }));
                // A shell without bracketed paste never says it is ready: go ahead after a moment.
                dom::set_timeout(400.0, move || {
                    with(|a| {
                        if let Some(t) = a.term_mut(sid) {
                            if t.phase == Phase::Prompt {
                                t.zle_ready = true;
                            }
                        }
                        a.flush_queue(sid);
                    })
                });
                self.refresh_session(sid);
                if self.cur_sid() == Some(sid) {
                    self.focus_kb();
                }
            }
            Some("M") => {
                let raw = f.collect::<Vec<_>>().join(";");
                let Some((buf, pos)) = self.term_mut(sid).and_then(|t| t.comp_req.take()) else { return };
                let before = crate::util::cslice(&buf, 0, pos);
                let w = before.rsplit(|c: char| c == ' ' || c == '\t').next().unwrap_or("").to_string();
                let mut items: Vec<String> = vec![];
                for m in raw.split('\u{1f}') {
                    if !m.is_empty() && m.starts_with(&w) && !items.iter().any(|x| x == m) {
                        items.push(m.to_string());
                    }
                }
                items.truncate(200);
                self.complete_with(sid, &buf, pos, items);
                if self.cur_sid() == Some(sid) {
                    self.render_live();
                }
            }
            Some("H") => {
                // The shell's history file: earlier commands for ↑ and autosuggestions.
                let path = f.collect::<Vec<_>>().join(";");
                if !path.is_empty() {
                    send(json!({ "t": "hist", "sid": sid, "path": path }));
                }
            }
            Some("N") => {
                // Aliases and functions the shell knows, for highlighting and completion.
                let names = f.collect::<Vec<_>>().join(";");
                CMDS.with(|k| {
                    if let Some(set) = k.borrow_mut().as_mut() {
                        set.extend(names.split(' ').filter(|x| !x.is_empty() && !x.starts_with('_')).map(str::to_string));
                    }
                });
                if self.cur_sid() == Some(sid) {
                    self.render_live();
                }
            }
            _ => {}
        }
    }

    /// Freezes the running command's block: its output, exit code and duration.
    fn finish_command(&mut self, sid: u32, code: i32, ms: Option<i32>) {
        let Some(t) = self.term_mut(sid) else { return };
        let Some(run) = t.run.take() else { return };
        let done = Done { run, from: t.vt.primary().cleared().map(|c| t.start.min(c)).unwrap_or(t.start) };
        t.done = Some(done);
        let out = t.done_html(&done);
        let Some(bi) = self.sess(sid).blocks.iter().position(|b| b.run_id == Some(run)) else { return };
        let (cmd, snap) = {
            let b = &self.sess(sid).blocks[bi];
            (b.cmd.clone(), b.snap.clone().unwrap_or_default())
        };
        let dur = ms.unwrap_or_else(|| (dom::now() - snap.t).round() as i32).max(1);
        let body = self.hl(&cmd);
        let prompt = App::prompt_html(&snap.cwd, snap.branch.as_deref(), &body, &Meta { code, dur, t: snap.t });
        let s = self.sess_mut(sid);
        let b = &mut s.blocks[bi];
        b.code = code;
        b.prompt = prompt;
        b.out = out;
        b.run_id = None;
        s.dur = dur;
    }

    fn schedule_paint(&mut self, sid: u32) {
        let Some(t) = self.term_mut(sid) else { return };
        if t.paint_due {
            return;
        }
        t.paint_due = true;
        dom::set_timeout(16.0, move || with(|a| a.paint_term(sid)));
    }
    /// Redraws a running command's output (batched: at most once per frame).
    fn paint_term(&mut self, sid: u32) {
        let Some(t) = self.term_mut(sid) else { return };
        t.paint_due = false;
        if matches!(t.phase, Phase::Running | Phase::Sent) && !t.vt.alt_screen() && !t.raw {
            let (row, col) = t.vt.primary().cursor();
            let cur_abs = t.vt.primary().cursor_abs();
            let _ = row;
            let cursor = t.vt.cursor_visible.then_some((cur_abs, col));
            let out = lines_html(t.vt.primary(), t.out_start(), t.vt.primary().end_abs(), cursor, None);
            if let Some(run) = t.run {
                if let Some(b) = self.sess_mut(sid).blocks.iter_mut().find(|b| b.run_id == Some(run)) {
                    b.out = out;
                }
            }
        }
        let alt = self.term(sid).map(|t| t.raw || t.vt.alt_screen() || matches!(t.phase, Phase::Running | Phase::Sent) || (t.slow_start && t.phase == Phase::Starting)).unwrap_or(false);
        if alt {
            self.refresh_session(sid);
        }
    }

    fn host_init(&mut self, m: &Value) {
        let real = Real {
            shell: m["shell"].as_str().unwrap_or("sh").to_string(),
            home: m["home"].as_str().unwrap_or("").to_string(),
            home_disp: vec!["~".to_string()],
            integrated: m["integrated"].as_bool().unwrap_or(false),
            settings_path: m["settingsPath"].as_str().unwrap_or("").to_string(),
        };
        // settings.json is the settings; the first time, it starts from what the app had.
        let mut cfg_err = None;
        match (&m["settings"], m["settingsError"].as_str()) {
            (v @ Value::Object(_), _) => {
                self.cfg = crate::cfg::Cfg::from_value(v);
                dom::storage_set(crate::cfg::KEY, &self.cfg.to_json());
                self.apply_cfg();
            }
            (_, Some(e)) => cfg_err = Some(e.to_string()),
            _ => save_settings_file(&self.cfg.to_json()),
        }
        let motd = format!(
            r#"<div class="motd">{} · {}<br><b>{}</b> · <b>Ctrl+Shift+P</b> for the palette</div>"#,
            esc(&dom::date_time(&dom::date_at(dom::now()))),
            esc(&real.home),
            esc(m["version"].as_str().unwrap_or(&real.shell))
        );
        MOTD.with(|x| *x.borrow_mut() = Some(motd.clone()));
        let cmds: HashSet<String> = m["cmds"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).chain(UI_BUILTINS.iter().map(|s| s.to_string())).collect()).unwrap_or_default();
        CMDS.with(|k| *k.borrow_mut() = Some(cmds));
        if m["skipSetup"].as_bool() == Some(true) && !dom::hidden(&dom::id("ob")) {
            dom::set_hidden(&dom::id("ob"), true);
        }
        self.real = Some(real);
        let first = !INITED.with(|i| i.replace(true));
        // "Open tabs from the previous session": the tabs saved last time (profile and folder of
        // each) replace the default tab, whose shell has not started yet.
        let saved: Vec<Value> = if first && self.cfg.s("firstWindow") == "persistedWindowLayout" && EARLY.with(|e| e.borrow().is_empty()) {
            dom::storage_get(TABS_KEY).and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok()).unwrap_or_default()
        } else {
            vec![]
        };
        if !saved.is_empty() {
            self.tabs.clear();
            self.sessions.clear();
            for t in &saved {
                self.next_term_profile = t["p"].as_str().filter(|p| crate::settings::PROFS.contains(p)).map(str::to_string);
                self.next_term_cwd = t["d"].as_str().map(str::to_string);
                self.new_session(None);
            }
            self.cur = 0;
        } else {
            let ids: Vec<u32> = self.sessions.keys().copied().collect();
            for sid in ids {
                let profile = self.default_profile();
                let s = self.sess_mut(sid);
                s.hist.clear();
                s.motd = motd.clone();
                s.cwd = vec!["~".to_string()];
                s.profile = profile;
                self.open_term(sid, None);
            }
        }
        if first {
            self.fit_launch_size();
        }
        for (sid, line) in EARLY.with(|e| std::mem::take(&mut *e.borrow_mut())) {
            if let Some(t) = self.term_mut(sid) {
                t.queue.push_back(line);
            }
        }
        if !self.tabs.is_empty() {
            self.render_all();
            self.focus_kb();
        }
        if let Some(e) = cfg_err {
            self.toast(&e);
        }
    }
}
