//! Claude Code running inside a tab: a scripted TUI with a step engine, spinner and permission prompts.
//! Timers and `Math.random` calls happen in the same order as the reference so motion matches frame for frame.

use crate::app::*;
use crate::dom::{self, id};
use crate::fsys::{self, FNode};
use crate::util::*;
use std::collections::VecDeque;
use std::rc::Rc;

pub const GLYPHS: [&str; 10] = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];
const VERBS: [&str; 8] = ["Pondering", "Clauding", "Noodling", "Percolating", "Reticulating", "Spelunking", "Simmering", "Musing"];
const SLASH: [(&str, &str); 7] = [
    ("/clear", "Clear conversation history and free up context"),
    ("/compact", "Clear history but keep a summary in context"),
    ("/cost", "Show the total cost and duration of this session"),
    ("/exit", "Exit Claude Code and return to zsh"),
    ("/help", "Show help and available commands"),
    ("/init", "Create a CLAUDE.md file with codebase documentation"),
    ("/status", "Show the working directory and permission mode"),
];
const MAIN_OLD: &str = "fn main() {\n    let pty = conpty::spawn(\"zsh.exe -l\").unwrap();\n    termindows::run(pty);\n}";
const MAIN_NEW: &str = "fn main() {\n    if std::env::args().any(|a| a == \"--version\") {\n        println!(\"termindows {}\", env!(\"CARGO_PKG_VERSION\"));\n        return;\n    }\n    let pty = conpty::spawn(\"zsh.exe -l\").unwrap();\n    termindows::run(pty);\n}";
const EDIT_OPTS: [&str; 3] = ["Yes", "Yes, and don't ask again this session (shift+tab)", "No, and tell Claude what to do differently (esc)"];

fn step(wait: Option<f64>, f: impl Fn(&mut App, u32) -> bool + 'static) -> Step {
    Step { wait, f: Rc::new(f) }
}
fn say(t: &str) -> Step {
    let t = t.to_string();
    step(None, move |a, s| {
        a.cc_mut(s).log.push(CcItem::Say(t.clone()));
        false
    })
}
fn tool(name: &str, arg: &str, res: &[&str]) -> Step {
    let (name, arg) = (name.to_string(), arg.to_string());
    let res: Vec<String> = res.iter().map(|x| x.to_string()).collect();
    step(None, move |a, s| {
        a.cc_mut(s).log.push(CcItem::Tool { name: name.clone(), arg: Some(arg.clone()), res: res.clone(), st: String::new() });
        false
    })
}
fn todos(items: &[(bool, &str)]) -> Step {
    let items: Vec<(bool, String)> = items.iter().map(|(d, t)| (*d, t.to_string())).collect();
    step(Some(500.0), move |a, s| {
        a.cc_mut(s).log.push(CcItem::Todos(items.clone()));
        false
    })
}
fn ask(p: Perm) -> Step {
    step(Some(600.0), move |a, s| {
        if p.kind == "edit" && a.cc_mut(s).mode == 1 {
            (p.yes)(a, s, false);
            return false;
        }
        let mut pp = p.clone();
        pp.sel = 0;
        a.cc_mut(s).perm = Some(pp);
        true
    })
}

/// One-hunk prefix/suffix diff, as in the reference.
fn diff_html(old_t: &str, new_t: &str) -> (usize, String) {
    let a: Vec<&str> = old_t.split('\n').collect();
    let b: Vec<&str> = new_t.split('\n').collect();
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        p += 1;
    }
    let mut q = 0;
    while q < a.len() - p && q < b.len() - p && a[a.len() - 1 - q] == b[b.len() - 1 - q] {
        q += 1;
    }
    let mut rows: Vec<(&str, usize, &str)> = vec![];
    let ctx = 2;
    for i in p.saturating_sub(ctx)..p {
        rows.push(("", 1 + i, a[i]));
    }
    for i in p..a.len() - q {
        rows.push(("del", 1 + i, a[i]));
    }
    for i in p..b.len() - q {
        rows.push(("add", 1 + i, b[i]));
    }
    for i in b.len() - q..(b.len() - q + ctx).min(b.len()) {
        rows.push(("", 1 + i, b[i]));
    }
    let adds = b.len() - q - p;
    let html = format!(
        r#"<div class="df">{}</div>"#,
        rows.iter()
            .map(|(c, n, t)| format!(r#"<div class="dl {c}"><span class="n">{n}</span><span class="s">{}</span><span>{}</span></div>"#, match *c { "add" => "+", "del" => "-", _ => " " }, esc(t)))
            .collect::<String>()
    );
    (adds, html)
}

fn item_html(it: &CcItem) -> String {
    match it {
        CcItem::Welcome(cwd) => format!(
            "<div class=\"cc-w\"><span class=\"st\">✻</span> Welcome to <b>Claude Code</b>!\n\n  <span class=\"m\">/help for help, /status for your current setup</span>\n\n  <span class=\"m\">cwd: {}</span></div><div class=\"cc-tips\">Tips for getting started:\n\n 1. Ask Claude to create a new app or clone a repository\n 2. Use Claude to help with file analysis, editing, bash commands and git\n 3. Be as specific as you would with another engineer for the best results</div>",
            esc(cwd)
        ),
        CcItem::User(t) => format!(r#"<div class="cu">&gt; {}</div>"#, esc(t)),
        CcItem::Say(t) => format!(r#"<div class="ca"><span class="dt">⏺</span><div>{}</div></div>"#, md(t)),
        CcItem::Sys { t, h, c } => format!(
            r#"<div class="cr"><span>  ⎿  </span><div class="{c}">{}</div></div>"#,
            match (h, t) {
                (Some(h), _) if !h.is_empty() => h.clone(),
                (_, Some(t)) => esc(t),
                _ => String::new(),
            }
        ),
        CcItem::Tool { name, arg, res, st } => format!(
            r#"<div class="ca"><span class="dt {}">⏺</span><div><b>{}</b>{}</div></div>{}"#,
            if st.is_empty() { "ok" } else { st },
            esc(name),
            match arg {
                Some(a) => format!("({})", esc(a)),
                None => String::new(),
            },
            res.iter().enumerate().map(|(i, r)| format!(r#"<div class="cr"><span>{}</span><div>{r}</div></div>"#, if i > 0 { "     " } else { "  ⎿  " })).collect::<String>()
        ),
        CcItem::Todos(items) => {
            let first_open = items.iter().position(|x| !x.0);
            format!(
                r#"<div class="ca"><span class="dt ok">⏺</span><div><b>Update Todos</b></div></div>{}"#,
                items
                    .iter()
                    .enumerate()
                    .map(|(i, (d, t))| {
                        let cur = !d && first_open == Some(i);
                        format!(
                            r#"<div class="cr"><span>{}</span><div class="td{}{}">{} {}</div></div>"#,
                            if i > 0 { "     " } else { "  ⎿  " },
                            if *d { " done" } else { "" },
                            if cur { " cur" } else { "" },
                            if *d { "☒" } else { "☐" },
                            esc(t)
                        )
                    })
                    .collect::<String>()
            )
        }
    }
}

fn slash_matches(buf: &str) -> Vec<(&'static str, &'static str)> {
    if !buf.starts_with('/') || buf.contains(' ') {
        return vec![];
    }
    SLASH.iter().filter(|(n, _)| n.starts_with(buf)).copied().collect()
}

impl App {
    pub fn cc_mut(&mut self, s: u32) -> &mut Cc {
        self.sess_mut(s).cc.as_mut().expect("cc")
    }
    pub fn new_cc(&self, s: u32) -> Cc {
        Cc {
            log: vec![CcItem::Welcome(self.sess(s).rcwd.clone().unwrap_or_else(|| fsys::win_path(&self.sess(s).cwd)))],
            buf: String::new(),
            pos: 0,
            busy: false,
            verb: String::new(),
            t0: 0.0,
            tok: 0.0,
            q: VecDeque::new(),
            perm: None,
            mode: 0,
            title: "Claude Code".into(),
            sl: 0,
            glyph: 0,
            timer: None,
            ctrlc: 0.0,
            cost: 0.0,
            started: dom::now(),
            stopped: false,
            last_esc: 0.0,
            run_gen: 0,
        }
    }
    pub fn cc_title(&self, s: u32) -> String {
        let c = self.sess(s).cc.as_ref().unwrap();
        format!("{}{}", if c.busy { format!("{} ", GLYPHS[c.glyph as usize % 10]) } else { String::new() }, c.title)
    }

    pub fn cc_html(&self, s: u32) -> String {
        let c = self.sess(s).cc.as_ref().unwrap();
        let mut h: String = c.log.iter().map(item_html).collect();
        if c.busy {
            h += &format!(
                r#"<div class="spin">{} {}… <span class="m">({}s · ↑ {}k tokens · esc to interrupt)</span></div>"#,
                GLYPHS[c.glyph as usize % 10],
                c.verb,
                ((dom::now() - c.t0) / 1000.0).floor(),
                fixed(c.tok / 1000.0, 1)
            );
        }
        if let Some(p) = &c.perm {
            h += &format!(
                "<div class=\"perm\"><div class=\"pt\">{}</div><div class=\"pbox\">{}</div>{}\n{}</div>",
                esc(&p.title),
                p.body,
                esc(&p.q),
                p.opts.iter().enumerate().map(|(i, o)| format!(r#"<button class="opt" data-po="{i}" aria-selected="{}">{} {}. {}</button>"#, p.sel == i, if p.sel == i { "❯" } else { " " }, i + 1, esc(o))).collect::<String>()
            );
        } else {
            let b = &c.buf;
            let bash = b.starts_with('!');
            let shown = if bash { cfrom(b, 1) } else { b.clone() };
            let off = if bash { 1 } else { 0 };
            let pos = c.pos.saturating_sub(off);
            let mut inner = esc(&cslice(&shown, 0, pos));
            if pos < clen(&shown) {
                inner += &format!(r#"<span class="cur">{}</span>{}"#, esc(&cat(&shown, pos).unwrap().to_string()), esc(&cfrom(&shown, pos + 1)));
            } else {
                inner += r#"<span class="cur end"></span>"#;
                if b.is_empty() {
                    inner += r#"<span class="ph">Try "write a test for shell.rs"</span>"#;
                }
            }
            h += &format!(r#"<div class="cin{}"><span class="pc">{}</span><div>{inner}</div></div>"#, if bash { " bash" } else { "" }, if bash { "!" } else { "&gt;" });
            let sl = slash_matches(b);
            if !sl.is_empty() {
                h += &format!(r#"<div class="slash">{}</div>"#, sl.iter().enumerate().map(|(i, (n, d))| format!(r#"<div class="{}"><span>{n}</span><span>{}</span></div>"#, if i == c.sl { "sel" } else { "" }, esc(d))).collect::<String>());
            } else if b == "?" {
                h += &format!(
                    r#"<div class="sc">{}</div>"#,
                    ["! for bash mode", "/ for commands", "@ for file paths", "# to memorize", "double tap esc to clear input", "shift + tab to cycle modes", "ctrl + c to exit", "\\⏎ for newline", "esc to interrupt"]
                        .iter()
                        .map(|x| format!("<span>{x}</span>"))
                        .collect::<String>()
                );
            } else {
                let left = if bash {
                    r#"<span class="bm">! for bash mode</span>"#.to_string()
                } else if c.ctrlc != 0.0 && dom::now() - c.ctrlc < 2000.0 {
                    "Press Ctrl-C again to exit".to_string()
                } else {
                    match c.mode {
                        1 => r#"<span class="md1">⏵⏵ accept edits on</span> <span>(shift+tab to cycle)</span>"#.to_string(),
                        2 => r#"<span class="md2">⏸ plan mode on</span> <span>(shift+tab to cycle)</span>"#.to_string(),
                        _ => "? for shortcuts".to_string(),
                    }
                };
                h += &format!(r#"<div class="cfoot"><span>{left}</span><span>{}</span></div>"#, if c.busy { "" } else { "✓ auto-update ready" });
            }
        }
        h
    }
    pub fn render_cc(&mut self) {
        let Some(s) = self.cur_sid() else { return };
        if self.sess(s).cc.is_none() {
            return;
        }
        dom::set_html(&id("ccv"), &self.cc_html(s));
        let term = id("term");
        term.set_scroll_top(term.scroll_height());
    }

    // ── step engine ──
    pub fn cc_run(&mut self, s: u32, steps: Vec<Step>) {
        {
            let c = self.cc_mut(s);
            c.q.extend(steps);
            if c.busy || c.perm.is_some() {
                return;
            }
            c.busy = true;
            c.t0 = dom::now();
            c.tok = 0.0;
            c.verb = VERBS[(dom::random() * VERBS.len() as f64).floor() as usize].to_string();
            if let Some(h) = c.timer.take() {
                dom::clear_interval(h);
            }
            c.run_gen += 1;
        }
        let h = dom::set_interval(120, move || {
            with(|a| {
                let Some(c) = a.sessions.get_mut(&s).and_then(|x| x.cc.as_mut()) else { return };
                c.glyph += 1;
                c.tok += 37.0 + (dom::random() * 60.0).floor();
                let g = c.glyph;
                if a.cur_sid() == Some(s) {
                    a.render_cc();
                } else {
                    a.paint_static(s);
                }
                if g % 5 == 0 {
                    a.render_tabs();
                }
            })
        });
        self.cc_mut(s).timer = Some(h);
        self.cc_next(s);
    }
    fn cc_next(&mut self, s: u32) {
        let Some(c) = self.sessions.get_mut(&s).and_then(|x| x.cc.as_mut()) else { return };
        let Some(st) = c.q.pop_front() else {
            self.cc_idle(s);
            return;
        };
        let wait = match st.wait {
            Some(w) if w != 0.0 => w,
            _ => 700.0 + dom::random() * 500.0,
        };
        dom::set_timeout_f(wait, move || {
            with(|a| {
                let alive = a.sessions.get(&s).map(|x| x.cc.is_some()).unwrap_or(false);
                if !alive {
                    return;
                }
                if a.cc_mut(s).stopped {
                    a.cc_mut(s).stopped = false;
                    return;
                }
                let perm = (st.f)(a, s);
                a.refresh_session(s);
                if perm {
                    let c = a.cc_mut(s);
                    c.busy = false;
                    if let Some(h) = c.timer.take() {
                        dom::clear_interval(h);
                    }
                    a.refresh_session(s);
                    return;
                }
                a.cc_next(s);
            })
        });
    }
    fn cc_idle(&mut self, s: u32) {
        let c = self.cc_mut(s);
        c.busy = false;
        if let Some(h) = c.timer.take() {
            dom::clear_interval(h);
        }
        c.cost += 0.0123 + dom::random() * 0.02;
        self.refresh_session(s);
    }
    pub fn cc_interrupt(&mut self, s: u32) {
        let c = self.cc_mut(s);
        if !c.busy {
            return;
        }
        c.q.clear();
        c.stopped = true;
        c.busy = false;
        if let Some(h) = c.timer.take() {
            dom::clear_interval(h);
        }
        c.log.push(CcItem::Sys { t: Some("Interrupted by user".into()), h: None, c: "bad".into() });
        self.render_all();
    }
    pub fn answer(&mut self, s: u32, i: usize) {
        let Some(p) = self.cc_mut(s).perm.take() else { return };
        if i == 2 {
            let c = self.cc_mut(s);
            c.log.push(CcItem::Tool {
                name: p.tool.clone(),
                arg: Some(p.arg.clone()),
                res: vec![format!(r#"<span class="bad">User rejected {}</span>"#, if p.kind == "edit" { format!("update to {}", esc(&p.arg)) } else { "the command".into() })],
                st: "err".into(),
            });
            c.q.clear();
            c.log.push(CcItem::Sys { t: Some("What should Claude do instead?".into()), h: None, c: String::new() });
            self.render_all();
            self.focus_kb();
            return;
        }
        if i == 1 && p.kind == "edit" {
            self.cc_mut(s).mode = 1;
        }
        (p.yes)(self, s, i == 1);
        self.cc_run(s, vec![]);
        self.focus_kb();
    }

    fn edit_main(&self) -> Step {
        let (adds, html) = diff_html(MAIN_OLD, MAIN_NEW);
        let h2 = html.clone();
        ask(Perm {
            kind: "edit",
            tool: "Update".into(),
            arg: "src/main.rs".into(),
            title: "Edit file".into(),
            body: format!("<b>src/main.rs</b>\n{html}"),
            q: "Do you want to make this edit to main.rs?".into(),
            opts: EDIT_OPTS.iter().map(|s| s.to_string()).collect(),
            sel: 0,
            yes: Rc::new(move |a: &mut App, s: u32, _| {
                let p = fsys::path(&["~", "projects", "termindows", "src"]);
                if let Some(src) = fsys::node_mut(&mut a.fs, &p) {
                    src.set("main.rs", FNode::File(MAIN_NEW.into()));
                }
                let sess = a.sess_mut(s);
                if !sess.modified.iter().any(|x| x == "src/main.rs") {
                    sess.modified.push("src/main.rs".into());
                }
                a.cc_mut(s).log.push(CcItem::Tool {
                    name: "Update".into(),
                    arg: Some("src/main.rs".into()),
                    res: vec![format!(r#"<span class="ok">Updated <b>src/main.rs</b> with {adds} additions</span>"#), h2.clone()],
                    st: String::new(),
                });
            }),
        })
    }
    fn bash_ask(cmd: &str, desc: &str, out: &[&str]) -> Step {
        let cmd_s = cmd.to_string();
        let out: Vec<String> = out.iter().map(|x| x.to_string()).collect();
        let first2 = cmd.split(' ').take(2).collect::<Vec<_>>().join(" ");
        ask(Perm {
            kind: "bash",
            tool: "Bash".into(),
            arg: cmd.into(),
            title: "Bash command".into(),
            body: format!("{}\n<span class=\"m\">{}</span>", esc(cmd), esc(desc)),
            q: "Do you want to proceed?".into(),
            opts: vec![
                "Yes".into(),
                format!("Yes, and don't ask again for {first2} commands in {}", fsys::win_path(&fsys::path(&["~", "projects", "termindows"]))),
                "No, and tell Claude what to do differently (esc)".into(),
            ],
            sel: 0,
            yes: Rc::new(move |a: &mut App, s: u32, _| {
                a.cc_mut(s).log.push(CcItem::Tool { name: "Bash".into(), arg: Some(cmd_s.clone()), res: out.clone(), st: String::new() });
            }),
        })
    }

    pub fn seed_version_flow(&mut self, s: u32) {
        let edit = self.edit_main();
        let build = [
            r#"<span class="ok">   Compiling termindows v0.1.0 (C:\Users\user\projects\termindows)</span>"#,
            r#"<span class="ok">    Finished `release` profile [optimized] target(s) in 4.21s</span>"#,
        ];
        let c = self.cc_mut(s);
        c.title = "Add --version flag".into();
        c.log.push(CcItem::User("add a --version flag to the CLI".into()));
        c.log.push(CcItem::Say("I'll add a `--version` flag that prints the crate version and exits before the shell is spawned. Let me look at the entry point first.".into()));
        c.log.push(CcItem::Tool { name: "Read".into(), arg: Some("src/main.rs".into()), res: vec!["Read <b>4</b> lines (ctrl+r to expand)".into()], st: String::new() });
        c.log.push(CcItem::Todos(vec![(true, "Read src/main.rs".into()), (false, "Handle --version before spawning zsh".into()), (false, "Build and check the binary".into())]));
        c.q = VecDeque::from(vec![
            todos(&[(true, "Read src/main.rs"), (true, "Handle --version before spawning zsh"), (false, "Build and check the binary")]),
            App::bash_ask("cargo build --release", "Build the release binary", &build),
            tool("Bash", ".\\target\\release\\termindows.exe --version", &[r#"<span class="ok">termindows 0.1.0</span>"#]),
            todos(&[(true, "Read src/main.rs"), (true, "Handle --version before spawning zsh"), (true, "Build and check the binary")]),
            say("Done. `termindows --version` now prints `termindows 0.1.0` and exits before ConPTY starts zsh. The version comes from `Cargo.toml` through `CARGO_PKG_VERSION`, so it stays in sync on the next bump."),
        ]);
        (edit.f)(self, s);
    }

    pub fn cc_send(&mut self, s: u32, text: &str) {
        let t = trim(text).to_string();
        if t.is_empty() {
            return;
        }
        if let Some(rest) = t.strip_prefix('!') {
            let cmd = trim(rest).to_string();
            self.sink.clear();
            let code = self.run(s, &cmd);
            let outp = self.sink.join("\n");
            let c = self.cc_mut(s);
            c.log.push(CcItem::User(format!("! {cmd}")));
            c.log.push(CcItem::Sys { t: None, h: Some(if outp.is_empty() { r#"<span class="m">(no output)</span>"#.into() } else { outp }), c: if code != 0 { "bad".into() } else { String::new() } });
            self.render_all();
            self.focus_kb();
            return;
        }
        if t.starts_with('/') {
            self.cc_slash(s, &t);
            return;
        }
        {
            let c = self.cc_mut(s);
            c.log.push(CcItem::User(t.clone()));
            let words: Vec<&str> = re_ws().split(&t).take(4).collect();
            let title = words.join(" ");
            let mut ch = title.chars();
            c.title = match ch.next() {
                Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            };
        }
        let plan = self.cc_mut(s).mode == 2;
        let l = t.to_lowercase();
        if plan {
            self.cc_run(s, vec![tool("Read", "README.md", &["Read <b>9</b> lines"]), say("Here is my plan (plan mode, nothing will be changed):\n\n1. Read `src/main.rs` and `src/shell.rs` to find where this belongs\n2. Make the smallest change that does it, with a test in `tests/`\n3. Run `cargo test` and `cargo build --release`\n\nPress shift+tab to leave plan mode when you want me to go ahead.")]);
            return;
        }
        if l.contains("test") {
            self.cc_run(
                s,
                vec![
                    tool("Read", "src/shell.rs", &["Read <b>1</b> line"]),
                    App::bash_ask("cargo test", "Run the test suite", &[
                        r#"<span class="ok">running 3 tests</span>"#,
                        r#"<span class="ok">test shell::tests::maps_c_drive ... ok</span>"#,
                        r#"<span class="ok">test shell::tests::utf8_roundtrip ... ok</span>"#,
                        r#"<span class="ok">test tests::version_flag ... ok</span>"#,
                        r#"<span class="ok">test result: ok. 3 passed; 0 failed</span>"#,
                    ]),
                    say("All 3 tests pass. `src/shell.rs` is only a stub for now, so the next useful test would cover the ConPTY resize path once it exists."),
                ],
            );
            return;
        }
        if ["readme", "explain", "what", "how", "why"].iter().any(|w| l.contains(w)) {
            self.cc_run(s, vec![tool("Read", "README.md", &["Read <b>9</b> lines"]), tool("Read", "Cargo.toml", &["Read <b>8</b> lines"]), say("**termindows** is a small Rust app that runs `zsh.exe -l` behind ConPTY so zsh feels native on Windows:\n\n- `src/main.rs` spawns the shell and hands the PTY to `termindows::run`\n- `src/shell.rs` will hold the ConPTY ↔ zsh bridge (a stub today)\n- dependencies are `conpty` and `crossterm`")]);
            return;
        }
        let first = re_ws().split(&t).next().unwrap_or("").to_string();
        self.cc_run(s, vec![tool("List", ".", &["Listed <b>6</b> paths"]), tool("Search", &format!("pattern: \"{first}\""), &["Found <b>0</b> files"]), say("I looked through the project but this mock-up only has scripted answers. Try asking me to **explain** the project, **run the tests**, or type `/` for commands.")]);
    }

    fn cc_slash(&mut self, s: u32, t: &str) {
        let cmd = re_ws().split(t).next().unwrap_or("").to_string();
        if cmd == "/clear" {
            let c = self.cc_mut(s);
            c.log.clear();
            c.title = "Claude Code".into();
            self.render_all();
            return;
        }
        if cmd == "/exit" {
            self.cc_exit(s);
            return;
        }
        self.cc_mut(s).log.push(CcItem::User(t.to_string()));
        match cmd.as_str() {
            "/help" => {
                let h = format!(
                    "<b>Claude Code</b> (mock-up)\n\nAlways review Claude's responses, especially when running code.\n\n{}\n\nshift+tab cycles modes · esc interrupts · ! runs a zsh command",
                    SLASH.iter().map(|(n, d)| format!("<b>{n}</b> - {}", esc(d))).collect::<Vec<_>>().join("\n")
                );
                self.cc_mut(s).log.push(CcItem::Sys { t: None, h: Some(h), c: String::new() });
            }
            "/cost" => {
                let modified = !self.sess(s).modified.is_empty();
                let c = self.cc_mut(s);
                let t = format!(
                    "Total cost: ${}\nTotal duration (wall): {}s\nTotal code changes: {}",
                    fixed(c.cost, 4),
                    js_round((dom::now() - c.started) / 1000.0),
                    if modified { "4 lines added, 0 lines removed" } else { "0 lines added, 0 lines removed" }
                );
                c.log.push(CcItem::Sys { t: Some(t), h: None, c: String::new() });
            }
            "/status" => {
                let cwd = self.sess(s).rcwd.clone().unwrap_or_else(|| fsys::win_path(&self.sess(s).cwd));
                let mem = fsys::node(&self.fs, &fsys::path(&["~", "projects", "termindows", "CLAUDE.md"])).is_some();
                let c = self.cc_mut(s);
                let h = format!(
                    "<b>Working directory</b>  {}\n<b>Permission mode</b>    {}\n<b>Memory</b>             {}",
                    esc(&cwd),
                    ["Default", "Accept edits", "Plan mode"][c.mode],
                    if mem { "CLAUDE.md" } else { "none (run /init)" }
                );
                c.log.push(CcItem::Sys { t: None, h: Some(h), c: String::new() });
            }
            "/compact" => {
                self.cc_mut(s).log = vec![CcItem::Sys { t: None, h: Some(r#"<span class="m">Compacted. ctrl+r to see full summary</span>"#.into()), c: String::new() }];
            }
            "/init" => {
                let body = "# CLAUDE.md\n\n## Build\n- cargo build --release\n- cargo test\n\n## Layout\n- src/main.rs: entry point, spawns zsh through ConPTY\n- src/shell.rs: ConPTY <-> zsh bridge";
                let write = ask(Perm {
                    kind: "edit",
                    tool: "Write".into(),
                    arg: "CLAUDE.md".into(),
                    title: "Create file".into(),
                    body: format!("<b>CLAUDE.md</b>\n{}", esc(body)),
                    q: "Do you want to create CLAUDE.md?".into(),
                    opts: EDIT_OPTS.iter().map(|s| s.to_string()).collect(),
                    sel: 0,
                    yes: Rc::new(move |a: &mut App, s: u32, _| {
                        if let Some(dir) = fsys::node_mut(&mut a.fs, &fsys::path(&["~", "projects", "termindows"])) {
                            dir.set("CLAUDE.md", FNode::File(body.into()));
                        }
                        let sess = a.sess_mut(s);
                        if !sess.untracked.iter().any(|x| x == "CLAUDE.md") {
                            sess.untracked.push("CLAUDE.md".into());
                        }
                        a.cc_mut(s).log.push(CcItem::Tool { name: "Write".into(), arg: Some("CLAUDE.md".into()), res: vec![r#"<span class="ok">Wrote <b>10</b> lines to <b>CLAUDE.md</b></span>"#.into()], st: String::new() });
                    }),
                });
                self.cc_run(s, vec![tool("List", ".", &["Listed <b>6</b> paths"]), tool("Read", "Cargo.toml", &["Read <b>8</b> lines"]), write, say("Created `CLAUDE.md` with the build commands and the layout. I will read it at the start of every session in this folder.")]);
                return;
            }
            _ => self.cc_mut(s).log.push(CcItem::Sys { t: Some(format!("Unknown command: {cmd}")), h: None, c: "bad".into() }),
        }
        self.render_all();
    }

    pub fn cc_exit(&mut self, s: u32) {
        let (cost, started) = {
            let c = self.cc_mut(s);
            if let Some(h) = c.timer.take() {
                dom::clear_interval(h);
            }
            (c.cost, c.started)
        };
        let out = format!(r#"<span class="m">Total cost: ${} · Total duration (wall): {}s</span>"#, fixed(cost, 4), js_round((dom::now() - started) / 1000.0));
        let sess = self.sess_mut(s);
        if let Some(b) = sess.blocks.iter_mut().rev().find(|b| trim(&b.cmd) == "claude") {
            b.out = out;
        }
        sess.cc = None;
        self.render_all();
        self.focus_kb();
    }

    /// Keyboard inside Claude Code. Returns true when the default action must be prevented.
    pub fn cc_key(&mut self, k: &str, ctrl: bool, shift: bool) -> bool {
        let s = self.cur_sid().unwrap();
        if let Some(p) = self.cc_mut(s).perm.as_mut() {
            match k {
                "ArrowDown" | "ArrowUp" => {
                    p.sel = (p.sel + if k == "ArrowDown" { 1 } else { 2 }) % 3;
                    self.render_cc();
                    return true;
                }
                "Enter" => {
                    let sel = p.sel;
                    self.answer(s, sel);
                    return true;
                }
                "1" | "2" | "3" => {
                    self.answer(s, k.parse::<usize>().unwrap() - 1);
                    return true;
                }
                "Escape" => {
                    self.answer(s, 2);
                    return true;
                }
                "Tab" if shift => {
                    self.answer(s, 1);
                    return true;
                }
                _ => return false,
            }
        }
        if k == "Tab" && shift {
            let c = self.cc_mut(s);
            c.mode = (c.mode + 1) % 3;
            self.render_cc();
            return true;
        }
        if k == "Escape" {
            let busy = self.cc_mut(s).busy;
            if busy {
                self.cc_interrupt(s);
            } else {
                let c = self.cc_mut(s);
                if c.last_esc != 0.0 && dom::now() - c.last_esc < 500.0 {
                    c.buf.clear();
                    c.pos = 0;
                    self.render_cc();
                } else {
                    c.last_esc = dom::now();
                }
            }
            return true;
        }
        if ctrl && k.to_lowercase() == "c" && dom::selection_text().is_empty() {
            let c = self.cc_mut(s);
            if c.busy {
                self.cc_interrupt(s);
                return true;
            }
            if !c.buf.is_empty() {
                c.buf.clear();
                c.pos = 0;
                self.render_cc();
                return true;
            }
            if c.ctrlc != 0.0 && dom::now() - c.ctrlc < 2000.0 {
                self.cc_exit(s);
                return true;
            }
            c.ctrlc = dom::now();
            self.render_cc();
            dom::set_timeout(2100.0, move || {
                with(|a| {
                    if a.cur_sid() == Some(s) && a.sess(s).cc.is_some() {
                        a.render_cc();
                    }
                })
            });
            return true;
        }
        let sl = slash_matches(&self.cc_mut(s).buf);
        let c = self.cc_mut(s);
        if !sl.is_empty() && (k == "ArrowDown" || k == "ArrowUp") {
            c.sl = (c.sl + if k == "ArrowDown" { 1 } else { sl.len() - 1 }) % sl.len();
            self.render_cc();
            return true;
        }
        if !sl.is_empty() && k == "Tab" {
            c.buf = format!("{} ", sl[c.sl].0);
            c.pos = clen(&c.buf);
            c.sl = 0;
            self.render_cc();
            return true;
        }
        if k == "Tab" {
            return true;
        }
        if k == "Enter" {
            if c.busy {
                return true;
            }
            let mut v = c.buf.clone();
            if !sl.is_empty() && !v.contains(' ') {
                v = sl[c.sl].0.to_string();
            }
            c.buf.clear();
            c.pos = 0;
            c.sl = 0;
            self.cc_send(s, &v);
            return true;
        }
        let len = clen(&c.buf);
        let mv = match k {
            "ArrowRight" => Some((c.pos + 1).min(len)),
            "ArrowLeft" => Some(c.pos.saturating_sub(1)),
            "Home" => Some(0),
            "End" => Some(len),
            _ => None,
        };
        if let Some(p) = mv {
            c.pos = p;
            self.render_cc();
            return true;
        }
        if k == "Backspace" {
            if c.pos > 0 {
                c.buf = format!("{}{}", cslice(&c.buf, 0, c.pos - 1), cfrom(&c.buf, c.pos));
                c.pos -= 1;
                c.sl = 0;
            }
            self.render_cc();
            return true;
        }
        if k == "Delete" {
            c.buf = format!("{}{}", cslice(&c.buf, 0, c.pos), cfrom(&c.buf, c.pos + 1));
            self.render_cc();
            return true;
        }
        false
    }
    pub fn cc_input(&mut self, v: &str) {
        let s = self.cur_sid().unwrap();
        if self.cc_mut(s).perm.is_some() {
            if v == "1" || v == "2" || v == "3" {
                self.answer(s, v.parse::<usize>().unwrap() - 1);
            }
            return;
        }
        let t = v.replace("\r\n", "").replace('\n', "");
        let busy = {
            let c = self.cc_mut(s);
            c.buf = format!("{}{}{}", cslice(&c.buf, 0, c.pos), t, cfrom(&c.buf, c.pos));
            c.pos += clen(&t);
            c.sl = 0;
            c.busy
        };
        self.render_cc();
        if v.contains('\n') && !busy {
            let x = std::mem::take(&mut self.cc_mut(s).buf);
            self.cc_mut(s).pos = 0;
            self.cc_send(s, &x);
        }
    }
}
