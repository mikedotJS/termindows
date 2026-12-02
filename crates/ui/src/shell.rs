//! The line editor around the real shell: prompt, highlighting, completion, `submit`, and the
//! two commands Termindows keeps for itself (`theme`, `clear`).

use crate::app::*;
use crate::dom;
use crate::fsys;
use crate::icons::*;
use crate::util::*;

pub struct Meta {
    pub code: i32,
    pub dur: i32,
    pub t: f64,
}

impl App {
    /// `promptHTML(s,body,meta)` for a session snapshot.
    /// The prompt line: the folder, and the git branch the host found there.
    pub fn prompt_html(cwd: &[String], branch: Option<&str>, body: &str, m: &Meta) -> String {
        let shown = fsys::show(cwd);
        let mut parts: Vec<&str> = shown.split('/').collect();
        let leaf = parts.pop().unwrap_or("");
        let dir = format!(
            "<span>{}{}</span>",
            if parts.is_empty() { String::new() } else { format!("<i>{}/</i>", esc(&parts.join("/"))) },
            esc(leaf)
        );
        let git = match branch {
            Some(b) => format!(r#"<span class="seg git">{BR}<span class="br">{}</span></span>"#, esc(b)),
            None => String::new(),
        };
        let code = if m.code != 0 { format!(r#"<span class="ko">✘ {}</span>"#, m.code) } else { r#"<span class="ok">✔</span>"#.to_string() };
        let dur = if m.dur != 0 { format!("<span>{} ms</span>", m.dur) } else { String::new() };
        format!(
            r#"<div class="pl"><span class="segs"><span class="seg os">{WIN}</span><span class="seg dir">{dir}</span>{git}</span><span class="rp">{code}{dur}<span class="t">{}</span></span></div><pre class="line"><span class="chev{}">❯</span> {body}</pre>"#,
            dom::hhmmss(&dom::date_at(m.t)),
            if m.code != 0 { " err" } else { "" }
        )
    }
    pub fn prompt_for(&self, id: u32, body: &str, m: &Meta) -> String {
        let s = self.sess(id);
        App::prompt_html(&s.cwd, s.branch.as_deref(), body, m)
    }

    /// `hl(t)`: syntax highlighting of a command line.
    pub fn hl(&self, t: &str) -> String {
        if !self.cfg.b("highlight") {
            return esc(t);
        }
        hl_raw(t)
    }

    pub fn suggestion(&self, id: u32) -> String {
        if !self.cfg.b("autosuggest") {
            return String::new();
        }
        let s = self.sess(id);
        if s.buf.is_empty() || s.pos != clen(&s.buf) {
            return String::new();
        }
        match s.hist.iter().rev().find(|x| x.starts_with(&s.buf) && **x != s.buf) {
            Some(h) => h[s.buf.len()..].to_string(),
            None => String::new(),
        }
    }

    pub fn block_html(b: &Block) -> String {
        format!(
            r#"<div class="blk{}" data-c="{}">{}{}<div class="acts"><button data-a="copy">{COPY}Copy</button><button data-a="rerun">{RERUN}Rerun</button></div></div>"#,
            if b.code != 0 { " err" } else { "" },
            esc(&b.cmd),
            b.prompt,
            if b.out.is_empty() { String::new() } else { format!(r#"<pre class="out">{}</pre>"#, b.out) }
        )
    }

    pub fn motd() -> String {
        if let Some(m) = crate::host::real_motd() {
            return m;
        }
        r#"<div class="motd">starting shell…</div>"#.into()
    }

    fn o(&mut self, h: String) {
        self.sink.push(h);
    }
    fn err(&mut self, m: String) -> i32 {
        self.o(format!(r#"<span class="r">{}</span>"#, esc(&m)));
        1
    }

    /// `run(s,line)`: executes one command line in session `id`. Returns the exit code, -1 when the pane closed.
    /// Termindows' own commands, which act on the window rather than in the shell: `theme` and
    /// `clear`. Everything else runs in the pane's real shell (`real_exec`).
    pub fn run(&mut self, id: u32, line: &str) -> i32 {
        let t = trim(line).to_string();
        if t.is_empty() {
            return 0;
        }
        let argv: Vec<String> = re_argv()
            .find_iter(&t)
            .map(|m| {
                let a = m.as_str();
                let a = a.strip_prefix(['"', '\'']).unwrap_or(a);
                a.strip_suffix(['"', '\'']).unwrap_or(a).to_string()
            })
            .collect();
        let c = argv[0].clone();
        let a: Vec<String> = argv[1..].to_vec();
        match c.as_str() {
            "theme" => {
                let arg = a.first().map(|x| x.to_lowercase()).unwrap_or_default();
                let m = match arg.as_str() {
                    "light" => Some("light"),
                    "dark" => Some("dark"),
                    "system" | "auto" => Some("system"),
                    _ => None,
                };
                if !a.is_empty() && !a[0].is_empty() && m.is_none() {
                    return self.err(format!("theme: unknown value '{}' (use light, dark or system)", a[0]));
                }
                if let Some(m) = m {
                    self.set_theme(m);
                }
                let lbl = tlbl(&self.mode);
                let flav = if self.eff() == "light" { "Latte" } else { "Mocha" };
                self.o(format!(r#"Theme: <span class="w">{lbl}</span> <span class="m">· Catppuccin {flav}</span>"#));
                0
            }
            "clear" => {
                let s = self.sess_mut(id);
                s.blocks.clear();
                s.motd.clear();
                0
            }
            _ => self.err(format!("{c}: no shell is connected")),
        }
    }

    pub fn insert_at(&mut self, id: u32, t: &str) {
        let s = self.sess_mut(id);
        s.buf = format!("{}{}{}", cslice(&s.buf, 0, s.pos), t, cfrom(&s.buf, s.pos));
        s.pos += clen(t);
    }

    /// `complete(s)`: Tab completion.
    pub fn complete(&mut self, id: u32) {
        let (buf, pos) = {
            let s = self.sess(id);
            (s.buf.clone(), s.pos)
        };
        let b = cslice(&buf, 0, pos);
        let words: Vec<&str> = re_ws().split(&b).collect();
        let w = words.last().copied().unwrap_or("").to_string();
        if words[0] != "theme" && self.zsh_complete(id, &buf, pos) {
            return;
        }
        if self.real.is_some() && words.len() > 1 && words[0] != "theme" {
            // Real shell: the host lists the real folder; the reply comes back to `complete_with`.
            if let Some(rcwd) = self.sess(id).rcwd.clone() {
                crate::dom::ipc(&serde_json::json!({ "t": "complete", "sid": id, "cwd": rcwd, "word": w, "dirs": words[0] == "cd", "buf": buf, "pos": pos }).to_string());
            }
            return;
        }
        if words[0] == "theme" && words.len() == 2 {
            let items = ["dark", "light", "system"].iter().filter(|x| x.starts_with(&w)).map(|x| x.to_string()).collect();
            return self.complete_with(id, &buf, pos, items);
        }
        // Command names: the shell's (no shell yet, nothing to complete from).
        if let Some(real) = crate::host::real_commands(&w).filter(|_| words.len() == 1) {
            self.complete_with(id, &buf, pos, real);
        }
    }

    /// Applies completion candidates for the word before the cursor: inserts a single match or
    /// the common prefix, else opens the menu. `buf`/`pos` are the input they were computed for.
    pub fn complete_with(&mut self, id: u32, buf: &str, pos: usize, items: Vec<String>) {
        if self.sess(id).buf != buf || self.sess(id).pos != pos {
            return;
        }
        let b = cslice(buf, 0, pos);
        let w = re_ws().split(&b).last().unwrap_or("").to_string();
        if items.is_empty() {
            return;
        }
        let wl = clen(&w);
        if items.len() == 1 {
            let add = format!("{}{}", cfrom(&items[0], wl), if items[0].ends_with('/') { "" } else { " " });
            self.insert_at(id, &add);
            return;
        }
        let mut pre = items[0].clone();
        for x in &items {
            while !x.starts_with(&pre) {
                pre.pop();
            }
        }
        if clen(&pre) > wl {
            let add = cfrom(&pre, wl);
            self.insert_at(id, &add);
            return;
        }
        let base = cslice(&b, 0, clen(&b) - wl);
        let tail = cfrom(buf, pos);
        self.sess_mut(id).comp = Some(Comp { full: items, i: -1, base, tail });
    }

    /// `submit(line)`: runs the line in the focused session and records a block.
    pub fn submit(&mut self, line: Option<String>) {
        let id = self.cur_sid().unwrap();
        self.sess_mut(id).comp = None;
        let line = line.unwrap_or_else(|| self.sess(id).buf.clone());
        let (snap_cwd, snap_b) = {
            let s = self.sess(id);
            (s.cwd.clone(), s.branch.clone())
        };
        {
            let s = self.sess_mut(id);
            if !trim(&line).is_empty() && s.hist.last() != Some(&line) {
                s.hist.push(line.clone());
            }
            s.buf.clear();
            s.pos = 0;
            s.hi = -1;
        }
        self.sink.clear();
        if self.real_exec(id, &line, &snap_cwd, snap_b.clone()) {
            return;
        }
        let t0 = dom::perf_now();
        let code = self.run(id, &line);
        if code == -1 {
            return;
        }
        let lt = trim(&line).to_string();
        let dur = js_round(dom::perf_now() - t0).max(1.0) as i32;
        let is_clear = lt == "clear" || (lt.starts_with("clear") && lt[5..].starts_with(|c: char| !c.is_ascii_alphanumeric() && c != '_'));
        if !is_clear {
            let body = self.hl(&line);
            let prompt = App::prompt_html(&snap_cwd, snap_b.as_deref(), &body, &Meta { code, dur: if lt.is_empty() { 0 } else { dur }, t: dom::now() });
            let out = self.sink.join("\n");
            if let Some(s) = self.sessions.get_mut(&id) {
                s.blocks.push(Block { cmd: line.clone(), code, prompt, out, ..Default::default() });
            }
        }
        if !lt.is_empty() {
            if let Some(s) = self.sessions.get_mut(&id) {
                s.last = code;
                s.dur = dur;
            }
        }
        self.render_all();
    }
}

pub fn tlbl(k: &str) -> &'static str {
    match k {
        "system" => "System",
        "light" => "Light",
        _ => "Dark",
    }
}

pub fn hl_raw(t: &str) -> String {
    // /^(\s*)(\S*)([\s\S]*)$/
    let a_end = t.char_indices().find(|(_, c)| !is_ws(*c)).map(|(i, _)| i).unwrap_or(t.len());
    let (a, rest) = t.split_at(a_end);
    let c_end = rest.char_indices().find(|(_, c)| is_ws(*c)).map(|(i, _)| i).unwrap_or(rest.len());
    let (c, r) = rest.split_at(c_end);
    // Known commands: the shell's (none known before it answers).
    let ok = crate::host::real_known(c).unwrap_or(false);
    let rest = esc(r);
    let rest = re_flag().replace_all(&rest, "$1<span class=\"flag\">$2</span>");
    let rest = re_str().replace_all(&rest, "<span class=\"str\">$1</span>");
    let rest = re_path().replace_all(&rest, "$1<span class=\"path\">$2</span>");
    format!(
        "{}{}{}",
        esc(a),
        if c.is_empty() { String::new() } else { format!(r#"<span class="{}">{}</span>"#, if ok { "cmd" } else { "bad" }, esc(c)) },
        rest
    )
}
