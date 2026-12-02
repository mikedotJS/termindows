//! The simulated zsh: prompt, highlighting, commands, completion and `submit`.

use crate::app::*;
use crate::dom;
use crate::fsys::{self, FNode};
use crate::icons::*;
use crate::util::*;

pub struct Meta {
    pub code: i32,
    pub dur: i32,
    pub t: f64,
}

impl App {
    /// `promptHTML(s,body,meta)` for a session snapshot.
    pub fn prompt_html(cwd: &[String], branch: Option<&str>, untracked: usize, modified: usize, body: &str, m: &Meta) -> String {
        // Simulated shell: the mock repo is on `main`. Real shell: whatever branch the host found.
        let repo = branch.is_some() || fsys::in_repo(cwd);
        let bname = esc(branch.unwrap_or("main"));
        let (unt, md, dirty) = (untracked, modified, untracked + modified);
        let shown = fsys::show(cwd);
        let mut parts: Vec<&str> = shown.split('/').collect();
        let leaf = parts.pop().unwrap_or("");
        let dir = format!(
            "<span>{}{}</span>",
            if parts.is_empty() { String::new() } else { format!("<i>{}/</i>", esc(&parts.join("/"))) },
            esc(leaf)
        );
        let git = if repo {
            format!(
                r#"<span class="seg git{}">{BR}<span class="br">{bname}</span>{}{}</span>"#,
                if dirty > 0 { " dirty" } else { "" },
                if md > 0 { format!(" !{md}") } else { String::new() },
                if unt > 0 { format!(" ?{unt}") } else { String::new() }
            )
        } else {
            String::new()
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
        App::prompt_html(&s.cwd, s.branch.as_deref(), s.untracked.len(), s.modified.len(), body, m)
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
        if !crate::MOCKUP {
            return r#"<div class="motd">starting shell…</div>"#.into();
        }
        format!(
            r#"<div class="motd">Last login: {} on conpty0<br><b>zsh 5.9</b> · oh-my-zsh · powerlevel10k · <b>help</b> to get started, <b>Ctrl+Shift+P</b> for the palette</div>"#,
            esc(&dom::date_time(&dom::date_at(dom::now() - 864e5)))
        )
    }

    fn o(&mut self, h: String) {
        self.sink.push(h);
    }
    fn err(&mut self, m: String) -> i32 {
        self.o(format!(r#"<span class="r">{}</span>"#, esc(&m)));
        1
    }

    /// `run(s,line)`: executes one command line in session `id`. Returns the exit code, -1 when the pane closed.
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
        let mut c = argv[0].clone();
        let mut a: Vec<String> = argv[1..].to_vec();
        // The shipped UI runs commands in a real shell only; here it keeps its own two (theme,
        // clear). The rest of this interpreter is the mock-up build's.
        if !crate::MOCKUP && c != "theme" && c != "clear" {
            return self.err(format!("{c}: no shell is connected"));
        }
        if c == "ll" {
            c = "ls".into();
            a.insert(0, "-l".into());
        }
        if c == "la" {
            c = "ls".into();
            a.insert(0, "-la".into());
        }
        if c == "z" {
            c = "cd".into();
            if !a.is_empty() {
                let k = cslice(&a[0], 0, 3);
                let z = match k.as_str() {
                    "ter" => Some("~/projects/termindows"),
                    "doc" => Some("~/Documents"),
                    "dot" => Some("~/projects/dotfiles"),
                    "dow" => Some("~/Downloads"),
                    "des" => Some("~/Desktop"),
                    _ => None,
                };
                if let Some(z) = z {
                    a = vec![z.to_string()];
                } else {
                    a = vec![a[0].clone()];
                }
            }
        }
        let cwd = self.sess(id).cwd.clone();
        match c.as_str() {
            "help" => {
                self.o("<span class=\"w\">termindows</span> <span class=\"m\">· zsh 5.9 for Windows · mock-up</span>\n\n<span class=\"m\">files    </span> <span class=\"g\">ls</span> -la  <span class=\"g\">cd</span>  <span class=\"g\">cat</span>  <span class=\"g\">tree</span>  <span class=\"g\">pwd</span>  <span class=\"g\">mkdir</span>  <span class=\"g\">touch</span>  <span class=\"g\">rm</span>\n<span class=\"m\">git      </span> <span class=\"g\">git</span> status · log · branch · add · commit -m · push\n<span class=\"m\">windows  </span> <span class=\"g\">explorer.exe</span> .  <span class=\"g\">code</span> .  <span class=\"g\">winget</span> search  <span class=\"g\">cmd.exe</span>\n<span class=\"m\">theme    </span> <span class=\"g\">theme</span> light · dark · system\n<span class=\"m\">ai       </span> <span class=\"g\">claude</span> [prompt]  opens Claude Code in this tab\n<span class=\"m\">misc     </span> <span class=\"g\">fastfetch</span>  <span class=\"g\">history</span>  <span class=\"g\">which</span>  <span class=\"g\">z</span> doc  <span class=\"g\">clear</span>  <span class=\"g\">exit</span>\n\n<span class=\"m\">Tab complete · → accept suggestion · ↑↓ history · Ctrl+L clear · Ctrl+Shift+P palette</span>".into());
                0
            }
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
            "claude" => {
                let cc = self.new_cc(id);
                self.sess_mut(id).cc = Some(cc);
                if !a.is_empty() && !a[0].is_empty() {
                    let msg = a.join(" ");
                    dom::set_timeout(300.0, move || {
                        with(|app| {
                            if app.sessions.get(&id).map(|s| s.cc.is_some()).unwrap_or(false) {
                                app.cc_send(id, &msg);
                            }
                        })
                    });
                }
                0
            }
            "clear" => {
                let s = self.sess_mut(id);
                s.blocks.clear();
                s.motd.clear();
                0
            }
            "pwd" => {
                let p = format!("/c/Users/user{}", cfrom(&fsys::show(&cwd), 1));
                self.o(esc(&p));
                0
            }
            "whoami" => {
                self.o("desktop-termindows\\user".into());
                0
            }
            "uname" => {
                self.o(if a.iter().any(|x| x == "-a") { "MSYS_NT-10.0-26100 DESKTOP-TERMINDOWS 3.5.4 x86_64 Msys" } else { "MSYS_NT-10.0-26100" }.into());
                0
            }
            "date" => {
                self.o(esc(&dom::date_full(&dom::date_at(dom::now()))));
                0
            }
            "echo" => {
                let s = a.join(" ").replace("$HOME", "/c/Users/user").replace("$SHELL", "/usr/bin/zsh").replace("$USER", "user");
                self.o(esc(&s));
                0
            }
            "alias" => {
                self.o("<span class=\"b\">explorer</span>='explorer.exe'\n<span class=\"b\">g</span>='git'\n<span class=\"b\">la</span>='ls -la'\n<span class=\"b\">ll</span>='ls -l'\n<span class=\"b\">open</span>='start'".into());
                0
            }
            "which" => {
                let Some(w) = a.first().cloned().filter(|w| !w.is_empty()) else { return 1 };
                if !CMDS.contains(&w.as_str()) {
                    return self.err(format!("{w} not found"));
                }
                let p = if w.ends_with(".exe") {
                    format!("/c/Windows/System32/{w}")
                } else if ["ls", "cat", "mkdir", "touch", "rm", "tree", "date", "uname", "whoami", "vim", "pwd"].contains(&w.as_str()) {
                    format!("/usr/bin/{w}")
                } else if w == "git" {
                    "/c/Program Files/Git/cmd/git".into()
                } else if w == "code" {
                    "/c/Users/user/AppData/Local/Programs/Microsoft VS Code/bin/code".into()
                } else if w == "cargo" {
                    "/c/Users/user/.cargo/bin/cargo".into()
                } else {
                    format!("{w}: shell built-in command")
                };
                self.o(esc(&p));
                0
            }
            "history" => {
                let hist = self.sess(id).hist.clone();
                let h = hist.iter().enumerate().map(|(i, h)| format!(r#"<span class="m">{}</span>  {}"#, pad_start(&(i + 1).to_string(), 4), self.hl(h))).collect::<Vec<_>>().join("\n");
                self.o(h);
                0
            }
            "fastfetch" | "neofetch" => {
                self.o(fastfetch());
                0
            }
            "cd" => {
                let arg = a.first().cloned().unwrap_or_else(|| "~".into());
                let arg = if arg.is_empty() { "~".to_string() } else { arg };
                let p = fsys::resolve(&cwd, &arg);
                let a0 = a.first().cloned().unwrap_or_else(|| "undefined".into());
                match fsys::node(&self.fs, &p) {
                    None => self.err(format!("cd: no such file or directory: {a0}")),
                    Some(n) if !n.is_dir() => self.err(format!("cd: not a directory: {a0}")),
                    Some(_) => {
                        self.sess_mut(id).cwd = p;
                        0
                    }
                }
            }
            "ls" => {
                let fl: String = a.iter().filter(|x| x.starts_with('-')).cloned().collect::<Vec<_>>().join("");
                let tg = a.iter().find(|x| !x.starts_with('-')).cloned();
                let p = match &tg {
                    Some(t) if !t.is_empty() => fsys::resolve(&cwd, t),
                    _ => cwd.clone(),
                };
                let out = match fsys::node(&self.fs, &p) {
                    None => Err(format!("ls: cannot access '{}': No such file or directory", tg.unwrap_or_default())),
                    Some(n @ FNode::File(_)) => Ok(fmt_name(p.last().unwrap(), Some(n))),
                    Some(n) => Ok(ls_fmt(n, fl.contains('a'), fl.contains('l'))),
                };
                match out {
                    Err(e) => self.err(e),
                    Ok(r) => {
                        if !r.is_empty() {
                            self.o(r);
                        }
                        0
                    }
                }
            }
            "tree" => {
                let p = match a.first() {
                    Some(t) if !t.is_empty() => fsys::resolve(&cwd, t),
                    _ => cwd.clone(),
                };
                match fsys::node(&self.fs, &p) {
                    Some(n) if n.is_dir() => {
                        let (mut dn, mut fnn) = (0, 0);
                        fn walk(x: &FNode, dn: &mut u32, fnn: &mut u32) {
                            for (k, c) in x.entries() {
                                if k.starts_with('.') {
                                    continue;
                                }
                                if c.is_dir() {
                                    *dn += 1;
                                    walk(c, dn, fnn);
                                } else {
                                    *fnn += 1;
                                }
                            }
                        }
                        walk(n, &mut dn, &mut fnn);
                        let h = format!("<span class=\"d\">.</span>\n{}\n\n<span class=\"m\">{dn} directories, {fnn} files</span>", tree(n, ""));
                        self.o(h);
                        0
                    }
                    _ => self.err("tree: invalid directory".into()),
                }
            }
            "cat" => {
                let Some(a0) = a.first().cloned().filter(|x| !x.is_empty()) else { return 1 };
                match fsys::node(&self.fs, &fsys::resolve(&cwd, &a0)) {
                    None => self.err(format!("cat: {a0}: No such file or directory")),
                    Some(FNode::Dir(_)) => self.err(format!("cat: {a0}: Is a directory")),
                    Some(FNode::File(f)) => {
                        let h = esc(f);
                        self.o(h);
                        0
                    }
                }
            }
            "vim" => {
                self.o(r#"<span class="m">vim would open full screen here · :q to quit</span>"#.into());
                0
            }
            "mkdir" | "touch" => {
                if a.first().map(|x| x.is_empty()).unwrap_or(true) {
                    return self.err(format!("{c}: missing operand"));
                }
                let last = a.last().unwrap().clone();
                let p = fsys::resolve(&cwd, &last);
                let name = p.last().unwrap().clone();
                let parent = p[..p.len() - 1].to_vec();
                let ok = matches!(fsys::node(&self.fs, &parent), Some(n) if n.is_dir());
                if !ok {
                    return self.err(format!("{c}: cannot create '{last}': No such file or directory"));
                }
                let par = fsys::node_mut(&mut self.fs, &parent).unwrap();
                if par.get(&name).is_none() {
                    par.set(&name, if c == "mkdir" { FNode::Dir(vec![]) } else { FNode::File(String::new()) });
                    if fsys::in_repo(&p) {
                        let rel = format!("{}{}", p[3..].join("/"), if c == "mkdir" { "/" } else { "" });
                        self.sess_mut(id).untracked.push(rel);
                    }
                }
                0
            }
            "rm" => {
                let Some(tg) = a.iter().find(|x| !x.starts_with('-')).cloned().filter(|x| !x.is_empty()) else {
                    return self.err("rm: missing operand".into());
                };
                let p = fsys::resolve(&cwd, &tg);
                let name = p.last().unwrap().clone();
                let parent = p[..p.len() - 1].to_vec();
                let target = fsys::node(&self.fs, &parent).filter(|n| n.is_dir()).and_then(|n| n.get(&name));
                let Some(target) = target else {
                    return self.err(format!("rm: cannot remove '{tg}': No such file or directory"));
                };
                if target.is_dir() && !a.join("").contains('r') {
                    return self.err(format!("rm: cannot remove '{tg}': Is a directory"));
                }
                fsys::node_mut(&mut self.fs, &parent).unwrap().remove(&name);
                let rel = if p.len() > 3 { p[3..].join("/") } else { String::new() };
                self.sess_mut(id).untracked.retain(|u| u.trim_end_matches('/') != rel);
                0
            }
            "git" => {
                if !fsys::in_repo(&cwd) {
                    return self.err("fatal: not a git repository (or any of the parent directories): .git".into());
                }
                let sub = a.first().cloned().unwrap_or_default();
                let (unt, md) = (self.sess(id).untracked.clone(), self.sess(id).modified.clone());
                match sub.as_str() {
                    "status" => {
                        let mut h = String::from("On branch <span class=\"g\">main</span>\nYour branch is up to date with '<span class=\"r\">origin/main</span>'.\n\n");
                        if !md.is_empty() {
                            h += "Changes not staged for commit:\n  <span class=\"m\">(use \"git add &lt;file&gt;...\" to update what will be committed)</span>\n";
                            h += &md.iter().map(|u| format!("        <span class=\"r\">modified:   {}</span>", esc(u))).collect::<Vec<_>>().join("\n");
                            h += "\n\n";
                        }
                        if !unt.is_empty() {
                            h += "Untracked files:\n  <span class=\"m\">(use \"git add &lt;file&gt;...\" to include in what will be committed)</span>\n";
                            h += &unt.iter().map(|u| format!("        <span class=\"r\">{}</span>", esc(u))).collect::<Vec<_>>().join("\n");
                            h += "\n\nnothing added to commit but untracked files present";
                        } else if !md.is_empty() {
                            h += "no changes added to commit";
                        } else {
                            h += "nothing to commit, working tree clean";
                        }
                        self.o(h);
                        0
                    }
                    "log" => {
                        let rows = [
                            ("a1f3c9e", "HEAD -> main, origin/main", "feat: Warp-style command blocks", "2 hours ago"),
                            ("7be20d4", "", "feat: rounded powerline prompt", "5 hours ago"),
                            ("3c88e1b", "", "fix: C:\\ ↔ /c/ paths in cd", "yesterday"),
                            ("9ef4b87", "", "Initial commit", "3 days ago"),
                        ];
                        let h = rows
                            .iter()
                            .map(|(h, r, m, d)| {
                                let refs = if r.is_empty() { String::new() } else { format!(r#" <span class="y">(</span><span class="c w">{}</span><span class="y">)</span>"#, esc(r)) };
                                format!(r#"<span class="y">{h}</span>{refs} {} <span class="m">· {d}</span>"#, esc(m))
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        self.o(h);
                        0
                    }
                    "branch" => {
                        self.o("* <span class=\"g\">main</span>\n  feat/conpty\n  fix/unicode-width".into());
                        0
                    }
                    "add" => 0,
                    "commit" => {
                        if unt.is_empty() && md.is_empty() {
                            self.o("On branch main\nnothing to commit, working tree clean".into());
                            return 1;
                        }
                        let n = unt.len() + md.len();
                        let s = self.sess_mut(id);
                        s.untracked.clear();
                        s.modified.clear();
                        let msg = re_commit_msg().captures(&t).map(|c| c[1].to_string()).unwrap_or_else(|| "wip".into());
                        self.o(format!("[main <span class=\"y\">4d2e7aa</span>] {}\n {n} file{} changed, 0 insertions(+), 0 deletions(-)", esc(&msg), if n > 1 { "s" } else { "" }));
                        0
                    }
                    "push" => {
                        self.o("Enumerating objects: 5, done.\nWriting objects: 100% (3/3), 312 bytes | 312.00 KiB/s, done.\nTo github.com:user/termindows.git\n   a1f3c9e..4d2e7aa  main -> main".into());
                        0
                    }
                    _ => self.err(format!("git: '{sub}' is not a git command. See 'git --help'.")),
                }
            }
            "cargo" => {
                self.o(format!("   <span class=\"g w\">Compiling</span> termindows v0.1.0 ({})\n    <span class=\"g w\">Finished</span> `release` profile [optimized] target(s) in 4.21s", esc(&fsys::win_path(&cwd))));
                0
            }
            "explorer.exe" | "open" => {
                let p = match a.first() {
                    Some(x) if !x.is_empty() => fsys::resolve(&cwd, x),
                    _ => cwd.clone(),
                };
                self.o(format!(r#"<span class="m">↗ File Explorer ·</span> {}"#, esc(&fsys::win_path(&p))));
                0
            }
            "code" => {
                self.o(format!(r#"<span class="m">↗ Visual Studio Code ·</span> {}"#, esc(&fsys::win_path(&cwd))));
                0
            }
            "notepad.exe" => {
                self.o(r#"<span class="m">↗ Notepad</span>"#.into());
                0
            }
            "cmd.exe" => {
                self.o("Microsoft Windows [Version 10.0.26100.2454]\n(c) Microsoft Corporation. All rights reserved.\n\n<span class=\"m\">back to zsh</span>".into());
                0
            }
            "powershell.exe" => {
                self.o(r#"<span class="m">↗ PowerShell would open in a new tab</span>"#.into());
                0
            }
            "winget" => {
                if a.first().map(|x| x != "search").unwrap_or(true) || a.get(1).map(|x| x.is_empty()).unwrap_or(true) {
                    return self.err("usage: winget search <query>".into());
                }
                let q = a[1].clone();
                self.o(format!(
                    "<span class=\"w\">Name                 Id                          Version  Source</span>\n<span class=\"m\">{}</span>\n{}{}5.9      winget\nOh My Posh           JanDeDobbeleer.OhMyPosh     24.11.4  winget",
                    "─".repeat(64),
                    esc(&pad_end(&q, 21)),
                    esc(&pad_end(&format!("{q}.{q}"), 28))
                ));
                0
            }
            "exit" => {
                self.close_pane();
                -1
            }
            _ => self.err(format!("zsh: command not found: {c}")),
        }
    }

    pub fn insert_at(&mut self, id: u32, t: &str) {
        let s = self.sess_mut(id);
        s.buf = format!("{}{}{}", cslice(&s.buf, 0, s.pos), t, cfrom(&s.buf, s.pos));
        s.pos += clen(t);
    }

    /// `complete(s)`: Tab completion.
    pub fn complete(&mut self, id: u32) {
        let (buf, pos, cwd) = {
            let s = self.sess(id);
            (s.buf.clone(), s.pos, s.cwd.clone())
        };
        let b = cslice(&buf, 0, pos);
        let words: Vec<&str> = re_ws().split(&b).collect();
        let w = words.last().copied().unwrap_or("").to_string();
        let mut items: Vec<String>;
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
        if !crate::MOCKUP && words[0] != "theme" {
            // No shell yet: nothing to complete from (no made-up names).
            if let Some(real) = crate::host::real_commands(&w).filter(|_| words.len() == 1) {
                return self.complete_with(id, &buf, pos, real);
            }
            return;
        }
        if words.len() == 1 {
            if let Some(real) = crate::host::real_commands(&w) {
                return self.complete_with(id, &buf, pos, real);
            }
            items = CMDS.iter().filter(|x| x.starts_with(&w)).map(|x| x.to_string()).collect();
        } else if words[0] == "theme" && words.len() == 2 {
            items = ["dark", "light", "system"].iter().filter(|x| x.starts_with(&w)).map(|x| x.to_string()).collect();
        } else if words[0] == "git" && words.len() == 2 {
            items = ["add", "branch", "commit", "log", "push", "status"].iter().filter(|x| x.starts_with(&w)).map(|x| x.to_string()).collect();
        } else {
            let dir = match w.rfind('/') {
                Some(i) => w[..=i].to_string(),
                None => String::new(),
            };
            let base = w[dir.len()..].to_string();
            let p = if dir.is_empty() { cwd.clone() } else { fsys::resolve(&cwd, &dir) };
            let Some(n) = fsys::node(&self.fs, &p).filter(|n| n.is_dir()) else { return };
            let mut keys: Vec<&(String, FNode)> = n.entries().iter().filter(|(k, _)| k.starts_with(&base) && (base.starts_with('.') || !k.starts_with('.'))).collect();
            keys.sort_by(|x, y| x.0.encode_utf16().cmp(y.0.encode_utf16()));
            items = keys.iter().map(|(k, c)| format!("{dir}{k}{}", if c.is_dir() { "/" } else { "" })).collect();
            if words[0] == "cd" {
                items.retain(|x| x.ends_with('/'));
            }
        }
        self.complete_with(id, &buf, pos, items);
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
        let (snap_cwd, snap_u, snap_m, snap_b) = {
            let s = self.sess(id);
            (s.cwd.clone(), s.untracked.len(), s.modified.len(), s.branch.clone())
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
        let extra = if lt.starts_with("cargo") { 4210.0 } else if lt.starts_with("git push") { 612.0 } else if lt.starts_with("winget") { 1380.0 } else { 3.0 };
        let dur = js_round(dom::perf_now() - t0 + extra).max(1.0) as i32;
        let is_clear = lt == "clear" || (lt.starts_with("clear") && lt[5..].starts_with(|c: char| !c.is_ascii_alphanumeric() && c != '_'));
        if !is_clear {
            let body = self.hl(&line);
            let prompt = App::prompt_html(&snap_cwd, snap_b.as_deref(), snap_u, snap_m, &body, &Meta { code, dur: if lt.is_empty() { 0 } else { dur }, t: dom::now() });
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
    // Known commands: the shell's; the mock-up build's own list only there.
    let ok = crate::host::real_known(c).unwrap_or_else(|| crate::MOCKUP && CMDS.contains(&c));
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

pub fn fmt_name(k: &str, c: Option<&FNode>) -> String {
    let e = esc(k);
    match c {
        None | Some(FNode::Dir(_)) => format!(r#"<span class="d">{e}</span>"#),
        _ => {
            let ext = |xs: &[&str]| xs.iter().any(|x| k.ends_with(&format!(".{x}")));
            if ext(&["exe", "ps1", "lnk"]) {
                format!(r#"<span class="x">{e}</span>"#)
            } else if ext(&["jpg", "png"]) {
                format!(r#"<span class="p">{e}</span>"#)
            } else if ext(&["pdf"]) {
                format!(r#"<span class="pe">{e}</span>"#)
            } else if ext(&["md", "toml"]) {
                format!(r#"<span class="y">{e}</span>"#)
            } else {
                e
            }
        }
    }
}

/// `localeCompare` (ICU root collation) for the file names here: punctuation < digits < letters,
/// letters compared case-insensitively first, then lowercase before uppercase.
fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let primary = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii_alphabetic() { (2u8, c.to_ascii_lowercase()) } else if c.is_ascii_digit() { (1, c) } else { (0, c) })
            .collect::<Vec<_>>()
    };
    let tertiary = |s: &str| s.chars().map(|c| c.is_ascii_uppercase()).collect::<Vec<_>>();
    primary(a).cmp(&primary(b)).then_with(|| tertiary(a).cmp(&tertiary(b)))
}

pub fn ls_fmt(n: &FNode, all: bool, long: bool) -> String {
    let mut names: Vec<&String> = n.entries().iter().map(|(k, _)| k).collect();
    names.sort_by(|a, b| locale_cmp(a.trim_start_matches('.'), b.trim_start_matches('.')));
    if !all {
        names.retain(|k| !k.starts_with('.'));
    }
    if !long {
        return names.iter().map(|k| fmt_name(k, n.get(k))).collect::<Vec<_>>().join("  ");
    }
    let mut keys: Vec<String> = if all { vec![".".into(), "..".into()] } else { vec![] };
    keys.extend(names.iter().map(|s| s.to_string()));
    let rows: Vec<String> = keys
        .iter()
        .map(|k| {
            let c = n.get(k);
            let dir = c.map(|c| c.is_dir()).unwrap_or(true);
            let sz = match c {
                Some(FNode::File(f)) if !f.is_empty() => (f.encode_utf16().count() * 37) as f64,
                _ => 4096.0,
            };
            format!(
                r#"<span class="{}">{}rwxr-xr-x</span>  <span class="y">user</span>  <span class="g">{}k</span>  <span class="m">Dec  1 14:0{}</span>  {}"#,
                if dir { "b" } else { "m" },
                if dir { "d" } else { "-" },
                pad_start(&fixed(sz / 1024.0, 1), 4),
                k.encode_utf16().count() % 10,
                fmt_name(k, c)
            )
        })
        .collect();
    format!("<span class=\"m\">total {}</span>\n{}", names.len() * 8, rows.join("\n"))
}

pub fn tree(n: &FNode, pre: &str) -> String {
    let ks: Vec<&(String, FNode)> = n.entries().iter().filter(|(k, _)| !k.starts_with('.')).collect();
    let len = ks.len();
    ks.iter()
        .enumerate()
        .map(|(i, (k, c))| {
            let last = i == len - 1;
            let mut s = format!(r#"<span class="m">{pre}{}</span>{}"#, if last { "└── " } else { "├── " }, fmt_name(k, Some(c)));
            if c.is_dir() && !c.entries().is_empty() {
                s += "\n";
                s += &tree(c, &format!("{pre}{}", if last { "    " } else { "│   " }));
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn fastfetch() -> String {
    let info = [
        ("OS", "Windows 11 Pro 24H2 x86_64"),
        ("Kernel", "WIN32_NT 10.0.26100.2454"),
        ("Shell", "zsh 5.9 (oh-my-zsh)"),
        ("Terminal", "Windows Terminal 1.22"),
        ("Font", "Cascadia Code 14px"),
        ("Theme", "Catppuccin <span class=\"thn\"></span>"),
        ("CPU", "AMD Ryzen 7 7840U (16) @ 5.1 GHz"),
        ("Memory", "11.4 GiB / 31.3 GiB (36%)"),
    ];
    let lines = info.iter().map(|(k, v)| format!(r#"<span class="b">{k}</span><span class="m">:</span> {v}"#)).collect::<Vec<_>>().join("\n");
    let sw = ["red", "peach", "yellow", "green", "teal", "blue", "mauve", "pink"].iter().map(|c| format!(r#"<i style="background:var(--{c})"></i>"#)).collect::<String>();
    format!(
        "<span class=\"ff\"><span class=\"logo\"><i style=\"background:var(--red)\"></i><i style=\"background:var(--green)\"></i><i style=\"background:var(--blue)\"></i><i style=\"background:var(--yellow)\"></i></span><span><span class=\"b w\">user</span><span class=\"m\">@</span><span class=\"b w\">DESKTOP-TERMINDOWS</span>\n<span class=\"m\">{}</span>\n{lines}\n<span class=\"sw\">{sw}</span></span></span>",
        "─".repeat(26)
    )
}
