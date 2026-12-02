//! First-launch setup wizard.

use crate::app::*;
use crate::cfg::Val;
use crate::dom::{self, id};
use crate::icons::*;
use crate::settings::tile;
use crate::util::*;

const OBS: [(&str, &str); 4] = [("Welcome", "What Termindows is"), ("Your shell", "Prompt, plugins, imports"), ("Make it yours", "Theme and Windows integration"), ("Set up", "Install and finish")];

fn ob_tog(k: &str, v: bool) -> String {
    format!(r#"<button class="tg" role="switch" aria-checked="{v}" data-obk="{k}"><span class="st">{}</span><span class="sw2"></span></button>"#, if v { "On" } else { "Off" })
}
fn ob_card(ic: &str, t: &str, d: &str, ctl: &str) -> String {
    format!(
        r#"<div class="card">{}<div class="hd"><div>{t}</div>{}</div><div class="ct">{ctl}</div></div>"#,
        i(p(ic), 20).replacen("<svg", r#"<svg class="ic""#, 1),
        if d.is_empty() { String::new() } else { format!(r#"<div class="ds">{d}</div>"#) }
    )
}

impl App {
    pub fn open_setup(&mut self) {
        self.close_menu();
        self.close_ctx();
        self.ob_gen += 1;
        self.ob = Some(Ob {
            gen: self.ob_gen,
            step: 0,
            setup: "full".into(),
            dot: String::new(),
            hist: true,
            alias: true,
            theme: self.mode.clone(),
            fs: self.cfg.n("fontSize"),
            def: true,
            explorer: true,
            login: false,
            tasks: vec![],
            i: 0,
            done: false,
        });
        if crate::live() {
            self.setup_found = None;
            crate::host::send_pub(serde_json::json!({ "t": "setup-detect" }));
        }
        dom::set_hidden(&id("ob"), false);
        self.ob_render();
        if let Some(b) = dom::q_in(&id("ob"), ".acc") {
            dom::focus(&b);
        }
    }

    fn ob_body(&self) -> String {
        if crate::live() {
            return self.ob_body_app();
        }
        let o = self.ob.as_ref().unwrap();
        match o.step {
            0 => format!(
                "<h1>Welcome to Termindows</h1><p class=\"lead\">zsh, running natively on Windows. No WSL and no virtual machine: your C:\\ drive is right there under <code style=\"font:13px var(--mono)\">/c/</code>.</p>\n<div class=\"hero\"><span style=\"color:var(--mauve);font-weight:700\">❯</span> <span style=\"color:var(--green)\">zsh</span> <span style=\"color:var(--sky)\">--version</span>\nzsh 5.9 (x86_64-pc-msys)\n<span style=\"color:var(--mauve);font-weight:700\">❯</span> <span style=\"color:var(--green)\">ls</span> /c/Users/user\n<span style=\"color:var(--blue);font-weight:600\">Desktop  Documents  Downloads  projects</span></div>\n<h2>Found on this PC</h2><div class=\"found\">{}</div>",
                [
                    ("Git for Windows", "2.47.0 · provides the MSYS2 runtime"),
                    ("PowerShell 7.4", "1,284 history entries · 6 aliases"),
                    ("Cascadia Code", "Installed with Windows Terminal"),
                    ("Visual Studio Code", "“code .” will open the current folder"),
                ]
                .iter()
                .map(|(a, b)| format!("<div>{CHECK}<span>{a}<small>{b}</small></span></div>"))
                .collect::<String>()
            ),
            1 => format!(
                "<h1>Set up your shell</h1><p class=\"lead\">You can change all of this later in Settings.</p><div class=\"opts\" role=\"radiogroup\">{}</div>\n<h2>Bring over from PowerShell</h2><div class=\"cards\">{}{}</div>",
                [
                    ("full", "oh-my-zsh + powerlevel10k", "Git-aware powerline prompt, autosuggestions, syntax highlighting and the z directory jumper.", "Recommended"),
                    ("minimal", "Minimal", "Plain zsh with a simple prompt and the fastest startup. Add plugins whenever you like.", ""),
                    ("own", "Bring your own .zshrc", "Use your dotfiles repository; Termindows links it into your home folder.", ""),
                ]
                .iter()
                .map(|(v, t, d, b)| format!(
                    r#"<button class="optc" role="radio" aria-checked="{}" data-obk="setup" data-v="{v}"><span class="rd"></span><span><b>{t}</b>{}<small>{d}</small>{}</span></button>"#,
                    o.setup == *v,
                    if b.is_empty() { String::new() } else { format!(r#"<span class="badge">{b}</span>"#) },
                    if *v == "own" && o.setup == "own" { format!(r#"<input class="ctl" id="obdot" placeholder="https://github.com/you/dotfiles" value="{}" spellcheck="false" aria-label="Dotfiles repository">"#, esc(&o.dot)) } else { String::new() }
                ))
                .collect::<String>(),
                ob_card("restore", "Command history", "1,284 commands, newest first. Press ↑ to reach them.", &ob_tog("hist", o.hist)),
                ob_card("tag", "Aliases from $PROFILE", "6 aliases, converted to zsh syntax.", &ob_tog("alias", o.alias))
            ),
            2 => {
                let t = [
                    ("system", "System", "linear-gradient(135deg,#eff1f5 0 50%,#1e1e2e 50% 100%)", "#1e66f5", "#89b4fa"),
                    ("light", "Light", "#eff1f5", "#1e66f5", "#1e66f5"),
                    ("dark", "Dark", "#1e1e2e", "#89b4fa", "#89b4fa"),
                ];
                format!(
                    "<h1>Make it yours</h1><p class=\"lead\">Pick a look and how Termindows fits into Windows.</p><div class=\"tiles\" role=\"radiogroup\">{}</div>\n<h2>Text</h2><div class=\"cards\">{}</div>\n<h2>Windows</h2><div class=\"cards\">{}{}{}</div>",
                    t.iter().map(|(v, l, bg, a1, a2)| tile(v, l, bg, a1, a2, o.theme == *v, r#"data-obk="theme""#)).collect::<String>(),
                    ob_card(
                        "size",
                        "Font size",
                        "Cascadia Code. Rows stay on a 4px grid.",
                        &format!(r#"<div class="segc" role="radiogroup">{}</div>"#, [13.0, 14.0, 16.0].iter().map(|v| format!(r#"<button role="radio" aria-checked="{}" data-obk="fs" data-v="{}">{}</button>"#, o.fs == *v, num(*v), num(*v))).collect::<String>())
                    ),
                    ob_card("window", "Make Termindows the default terminal", "Command-line apps you start from Explorer or Run open here.", &ob_tog("def", o.def)),
                    ob_card("folder", "Add “Open in Termindows” to File Explorer", "Right-click any folder to open zsh there.", &ob_tog("explorer", o.explorer)),
                    ob_card("power", "Launch on machine startup", "", &ob_tog("login", o.login))
                )
            }
            _ => self.ob_progress(),
        }
    }

    /// Step 4: the tasks, as they run.
    fn ob_progress(&self) -> String {
        let o = self.ob.as_ref().unwrap();
        {
                let cnt = o.tasks.iter().filter(|x| x.st == "done").count();
                let pc = if o.tasks.is_empty() { 0.0 } else { js_round(cnt as f64 / o.tasks.len() as f64 * 100.0) };
                format!(
                    "<h1>{}</h1><p class=\"lead\">{}</p><div class=\"pbar\" role=\"progressbar\" aria-valuenow=\"{pc}\" aria-valuemin=\"0\" aria-valuemax=\"100\"><i style=\"width:{pc}%\"></i></div>\n<div class=\"tasks\">{}</div>\n{}",
                    if o.done && o.tasks.iter().any(|x| x.st == "fail") { "Done, with problems" } else if o.done { "You’re all set" } else { "Setting things up" },
                    if o.done && o.tasks.iter().any(|x| x.st == "fail") { "Some steps did not work: what each one said is under it. You can run setup again from Settings." } else if o.done { "Termindows is ready. Here are a few things worth knowing." } else { "This takes a few seconds. Nothing leaves your PC except the downloads listed below." },
                    o.tasks
                        .iter()
                        .map(|x| format!(
                            r#"<div class="task2{}">{}<span>{}{}</span><span class="tm">{}</span></div>"#,
                            if x.st == "wait" { " wait" } else { "" },
                            match x.st {
                                "done" => format!(r#"<span class="ok">{CHECK}</span>"#),
                                "run" => r#"<span class="ring"></span>"#.into(),
                                "fail" => r#"<span class="okf">✕</span>"#.into(),
                                _ => r#"<span class="dotw"></span>"#.into(),
                            },
                            esc(&x.t),
                            if x.d.is_empty() { String::new() } else { format!("<small>{}</small>", esc(&x.d)) },
                            match x.st {
                                "done" | "fail" => format!("{} s", fixed(x.ms / 1000.0, 1)),
                                "run" => "…".into(),
                                _ => String::new(),
                            }
                        ))
                        .collect::<String>(),
                    if o.done {
                        format!(
                            r#"<div class="tips">{}</div>"#,
                            [("Command palette", "Ctrl+Shift+P"), ("Settings", "Ctrl+,"), ("Split pane", "Alt+Shift+="), ("AI pair programmer", "claude")]
                                .iter()
                                .map(|(a, b)| format!(r#"<div><span>{a}</span><span class="kbds"><kbd>{b}</kbd></span></div>"#))
                                .collect::<String>()
                        )
                    } else {
                        String::new()
                    }
                )
        }
    }

    /// The desktop app's wizard: what is really on this PC, and only steps it really runs.
    fn ob_body_app(&self) -> String {
        let o = self.ob.as_ref().unwrap();
        let f = self.setup_found.as_ref();
        let n = |k: &str| f.and_then(|f| f[k].as_u64()).unwrap_or(0);
        let windows = f.and_then(|f| f["windows"].as_bool()).unwrap_or(false);
        match o.step {
            0 => {
                let (hero, found) = match f {
                    None => (r#"<span style="color:var(--o1)">Looking at this PC…</span>"#.to_string(), r#"<div><span class="ring"></span><span>Looking for your tools<small>shell, git, PowerShell, editors</small></span></div>"#.to_string()),
                    Some(f) => (
                        format!(
                            "<span style=\"color:var(--mauve);font-weight:700\">❯</span> <span style=\"color:var(--green)\">$SHELL</span> <span style=\"color:var(--sky)\">--version</span>\n{}",
                            esc(f["shellVersion"].as_str().unwrap_or(""))
                        ),
                        f["found"].as_array().map(|a| a.iter().map(|x| format!("<div>{CHECK}<span>{}<small>{}</small></span></div>", esc(x["name"].as_str().unwrap_or("")), esc(x["detail"].as_str().unwrap_or("")))).collect::<String>()).unwrap_or_default(),
                    ),
                };
                format!(
                    "<h1>Welcome to Termindows</h1><p class=\"lead\">zsh, running natively on Windows. No WSL and no virtual machine: your C:\\ drive is right there under <code style=\"font:13px var(--mono)\">/c/</code>.</p>\n<div class=\"hero\">{hero}</div>\n<h2>Found on this PC</h2><div class=\"found\">{found}</div>"
                )
            }
            1 => {
                let mut bring = String::new();
                if n("hist") > 0 {
                    bring += &ob_card("restore", "Command history", &format!("{} commands from PowerShell, added to zsh's history. Press ↑ to reach them.", n("hist")), &ob_tog("hist", o.hist));
                }
                let al = f.and_then(|f| f["aliases"].as_array().cloned()).unwrap_or_default();
                if !al.is_empty() {
                    let names: Vec<String> = al.iter().take(4).map(|a| format!("{} → {}", a[0].as_str().unwrap_or(""), a[1].as_str().unwrap_or(""))).collect();
                    bring += &ob_card("tag", "Aliases from $PROFILE", &format!("{} aliases that run programs: {}", al.len(), esc(&names.join(", "))), &ob_tog("alias", o.alias));
                }
                format!(
                    "<h1>Set up your shell</h1><p class=\"lead\">This writes a section of ~/.zshrc that Termindows manages (your own lines stay, and the file is backed up first).</p><div class=\"opts\" role=\"radiogroup\">{}</div>{}",
                    [
                        ("full", "oh-my-zsh", "Its git, z and colored-man-pages plugins: aliases, functions and completions. Termindows draws the prompt, suggestions and highlighting itself.", "Recommended"),
                        ("minimal", "Minimal", "Plain zsh and the fastest startup. Add plugins whenever you like.", ""),
                        ("own", "Bring your own .zshrc", "Clones your dotfiles repository to ~/.dotfiles and sources its .zshrc.", ""),
                    ]
                    .iter()
                    .map(|(v, t, d, b)| format!(
                        r#"<button class="optc" role="radio" aria-checked="{}" data-obk="setup" data-v="{v}"><span class="rd"></span><span><b>{t}</b>{}<small>{d}</small>{}</span></button>"#,
                        o.setup == *v,
                        if b.is_empty() { String::new() } else { format!(r#"<span class="badge">{b}</span>"#) },
                        if *v == "own" && o.setup == "own" { format!(r#"<input class="ctl" id="obdot" placeholder="https://github.com/you/dotfiles" value="{}" spellcheck="false" aria-label="Dotfiles repository">"#, esc(&o.dot)) } else { String::new() }
                    ))
                    .collect::<String>(),
                    if bring.is_empty() { String::new() } else { format!("\n<h2>Bring over from PowerShell</h2><div class=\"cards\">{bring}</div>") }
                )
            }
            2 => {
                let t = [
                    ("system", "System", "linear-gradient(135deg,#eff1f5 0 50%,#1e1e2e 50% 100%)", "#1e66f5", "#89b4fa"),
                    ("light", "Light", "#eff1f5", "#1e66f5", "#1e66f5"),
                    ("dark", "Dark", "#1e1e2e", "#89b4fa", "#89b4fa"),
                ];
                format!(
                    "<h1>Make it yours</h1><p class=\"lead\">Pick a look and how Termindows fits into {}.</p><div class=\"tiles\" role=\"radiogroup\">{}</div>\n<h2>Text</h2><div class=\"cards\">{}</div>\n<h2>{}</h2><div class=\"cards\">{}{}</div>",
                    if windows { "Windows" } else { "your desktop" },
                    t.iter().map(|(v, l, bg, a1, a2)| tile(v, l, bg, a1, a2, o.theme == *v, r#"data-obk="theme""#)).collect::<String>(),
                    ob_card(
                        "size",
                        "Font size",
                        "Cascadia Code. Rows stay on a 4px grid.",
                        &format!(r#"<div class="segc" role="radiogroup">{}</div>"#, [13.0, 14.0, 16.0].iter().map(|v| format!(r#"<button role="radio" aria-checked="{}" data-obk="fs" data-v="{}">{}</button>"#, o.fs == *v, num(*v), num(*v))).collect::<String>())
                    ),
                    if windows { "Windows" } else { "Desktop" },
                    if windows { ob_card("folder", "Add “Open in Termindows” to File Explorer", "Right-click any folder to open zsh there.", &ob_tog("explorer", o.explorer)) } else { String::new() },
                    ob_card("power", "Launch when you sign in", "", &ob_tog("login", o.login))
                )
            }
            _ => self.ob_progress(),
        }
    }

    pub fn ob_render(&mut self) {
        let o = self.ob.as_ref().unwrap();
        let last = o.step == 3;
        let rail: String = OBS
            .iter()
            .enumerate()
            .map(|(i, (t, s))| {
                format!(
                    r#"<div class="stp{}"><span class="c">{}</span><span>{t}</span><span class="s">{s}</span></div>"#,
                    if i == o.step { " now" } else if i < o.step { " done" } else { "" },
                    if i < o.step || (last && o.done && i == 3) { "✓".to_string() } else { (i + 1).to_string() }
                )
            })
            .collect();
        let back = if o.step > 0 && !last { r#"<button class="btn" data-ob="back">Back</button>"# } else { "" };
        let next = if last {
            format!(r#"<button class="btn acc" data-ob="finish"{}>{}</button>"#, if o.done { "" } else { " disabled" }, if o.done { "Open Termindows" } else { "Installing…" })
        } else {
            format!(r#"<button class="btn acc" data-ob="next">{}</button>"#, if o.step == 2 { "Install" } else { "Next" })
        };
        let html = format!(
            "<div class=\"obbar\">{TABICO}<span>Termindows Setup</span><span class=\"sp\"></span><button data-ob=\"skip\" title=\"Skip setup\" aria-label=\"Skip setup\"><svg width=\"10\" height=\"10\"><path d=\"M.5.5l9 9M9.5.5l-9 9\" stroke=\"currentColor\"/></svg></button></div>\n<div class=\"obb\"><aside class=\"obrail\"><div class=\"brand\">{}Termindows</div>{rail}</aside><section class=\"obmain\"><div class=\"obin\">{}</div></section></div>\n<footer class=\"obft\"><span class=\"msg\">Step {} of 4</span>{back}{next}</footer>",
            TABICO.replacen(r#"class="ico""#, r#"width="28" height="28""#, 1),
            self.ob_body(),
            o.step + 1
        );
        dom::set_html(&id("ob"), &html);
    }

    pub fn ob_start(&mut self) {
        if crate::live() {
            self.ob_start_app();
            return;
        }
        let o = self.ob.as_mut().unwrap();
        let mut t: Vec<(String, String, f64)> = vec![("Install zsh 5.9".into(), "From the MSYS2 package mirror".into(), 900.0)];
        if o.setup == "full" {
            t.push(("Install oh-my-zsh".into(), "github.com/ohmyzsh/ohmyzsh".into(), 800.0));
            t.push(("Clone powerlevel10k".into(), "Prompt theme".into(), 700.0));
            t.push(("Add autosuggestions and syntax highlighting".into(), "2 plugins".into(), 600.0));
        }
        if o.setup == "own" {
            t.push(("Link your dotfiles".into(), if o.dot.is_empty() { "Repository to clone".into() } else { o.dot.clone() }, 900.0));
        }
        if o.hist {
            t.push(("Import PowerShell history".into(), "1,284 commands".into(), 500.0));
        }
        if o.alias {
            t.push(("Convert 6 PowerShell aliases".into(), "ll, gs, gp, ..".into(), 400.0));
        }
        if o.def {
            t.push(("Register as default terminal".into(), "Windows console delegation".into(), 500.0));
        }
        if o.explorer {
            t.push(("Add File Explorer entry".into(), "Open in Termindows".into(), 400.0));
        }
        t.push(("Write ~/.zshrc".into(), String::new(), 300.0));
        o.tasks = t.into_iter().map(|(t, d, ms)| ObTask { t, d, ms, st: "wait" }).collect();
        o.i = 0;
        let gen = o.gen;
        ob_tick(self, gen);
    }

    /// Desktop app: the steps the host really runs; their progress comes back as `setup-task`.
    fn ob_start_app(&mut self) {
        let f = self.setup_found.clone().unwrap_or_default();
        let windows = f["windows"].as_bool().unwrap_or(false);
        let hist_n = f["hist"].as_u64().unwrap_or(0);
        let al_n = f["aliases"].as_array().map(|a| a.len()).unwrap_or(0);
        let o = self.ob.as_mut().unwrap();
        let mut steps: Vec<(serde_json::Value, String, String)> = vec![(serde_json::json!({ "id": "shell" }), "Check the shell".into(), f["shellVersion"].as_str().unwrap_or("").into())];
        if o.setup == "full" {
            steps.push((serde_json::json!({ "id": "omz" }), "Install oh-my-zsh".into(), "github.com/ohmyzsh/ohmyzsh".into()));
        }
        if o.setup == "own" {
            steps.push((serde_json::json!({ "id": "dotfiles", "url": o.dot }), "Clone your dotfiles".into(), if o.dot.is_empty() { "No repository given".into() } else { o.dot.clone() }));
        }
        if o.hist && hist_n > 0 {
            steps.push((serde_json::json!({ "id": "hist" }), "Import PowerShell history".into(), format!("{hist_n} commands")));
        }
        let aliases = o.alias && al_n > 0;
        steps.push((
            serde_json::json!({ "id": "zshrc", "setup": o.setup, "dotfiles": o.setup == "own", "aliases": aliases }),
            "Write ~/.zshrc".into(),
            if aliases { format!("Termindows section, {al_n} aliases from PowerShell") } else { "Termindows section".into() },
        ));
        if o.explorer && windows {
            steps.push((serde_json::json!({ "id": "explorer" }), "Add File Explorer entry".into(), "Open in Termindows".into()));
        }
        if o.login {
            steps.push((serde_json::json!({ "id": "startup" }), "Launch when you sign in".into(), String::new()));
        }
        o.tasks = steps.iter().map(|(_, t, d)| ObTask { t: t.clone(), d: d.clone(), ms: 0.0, st: "wait" }).collect();
        o.i = 0;
        o.done = false;
        crate::host::send_pub(serde_json::json!({ "t": "setup-run", "steps": steps.into_iter().map(|(v, _, _)| v).collect::<Vec<_>>() }));
        self.ob_render();
    }

    pub fn ob_finish(&mut self) {
        if crate::live() {
            let o = self.ob.take().unwrap();
            self.cfg.set("fontSize", Val::N(o.fs));
            self.cfg.set("startOnLogin", Val::B(o.login));
            self.cfg.set("theme", Val::S(o.theme.clone()));
            self.cfg.save();
            self.apply_cfg();
            dom::storage_set("termindows-setup", "done");
            dom::set_hidden(&id("ob"), true);
            // The shells running now started before ~/.zshrc changed: tabs nobody has used yet
            // are replaced by fresh ones that load it.
            let unused: Vec<usize> = (0..self.tabs.len()).filter(|&i| matches!(self.tabs[i], Tab::Term { .. }) && self.tab_leaves(i).iter().all(|&x| self.sess(x).blocks.is_empty() && self.sess(x).cc.is_none())).collect();
            if !unused.is_empty() {
                self.add_tab();
                for i in unused.into_iter().rev() {
                    self.close_tab(i);
                }
                self.cur = self.tabs.len() - 1;
            }
            self.render_all();
            self.focus_kb();
            self.toast("Termindows is ready");
            return;
        }
        let o = self.ob.take().unwrap();
        self.cfg.set("fontSize", Val::N(o.fs));
        self.cfg.set("autosuggest", Val::B(o.setup != "minimal"));
        self.cfg.set("highlight", Val::B(o.setup != "minimal"));
        self.cfg.set("startOnLogin", Val::B(o.login));
        self.cfg.set("defTerm", Val::S(if o.def { "wt" } else { "conhost" }.into()));
        self.cfg.set("theme", Val::S(o.theme.clone()));
        if o.hist {
            let ps = ["winget upgrade --all", "npm run dev", "dotnet build -c Release", "ssh deploy@build-01", "code ."];
            for s in self.sessions.values_mut() {
                let mut h: Vec<String> = ps.iter().filter(|x| !s.hist.iter().any(|y| y == *x)).map(|x| x.to_string()).collect();
                h.extend(s.hist.drain(..));
                s.hist = h;
            }
            let mut h: Vec<String> = ps.iter().map(|x| x.to_string()).collect();
            h.extend(self.hist0.drain(..));
            self.hist0 = h;
        }
        self.cfg.save();
        self.apply_cfg();
        dom::storage_set("termindows-setup", "done");
        dom::set_hidden(&id("ob"), true);
        self.render_all();
        self.focus_kb();
        self.toast("Termindows is ready");
    }

    pub fn ob_click(&mut self, ob: Option<&str>, obk: Option<(String, Option<String>)>) {
        if self.ob.is_none() {
            return;
        }
        if let Some(a) = ob {
            match a {
                "skip" => {
                    self.ob = None;
                    dom::set_hidden(&id("ob"), true);
                    dom::storage_set("termindows-setup", "skipped");
                    self.focus_kb();
                }
                "back" => {
                    self.ob.as_mut().unwrap().step -= 1;
                    self.ob_render();
                }
                "next" => {
                    self.ob.as_mut().unwrap().step += 1;
                    self.ob_render();
                    if self.ob.as_ref().unwrap().step == 3 {
                        self.ob_start();
                    }
                    if let Some(m) = dom::q_in(&id("ob"), ".obmain") {
                        m.set_scroll_top(0);
                    }
                }
                "finish" => {
                    if self.ob.as_ref().unwrap().done {
                        self.ob_finish();
                    }
                }
                _ => {}
            }
            return;
        }
        let Some((key, v)) = obk else { return };
        {
            let o = self.ob.as_mut().unwrap();
            match (key.as_str(), v) {
                ("fs", Some(v)) => o.fs = v.parse().unwrap_or(14.0),
                ("setup", Some(v)) => o.setup = v,
                ("theme", Some(v)) => o.theme = v,
                ("hist", _) => o.hist = !o.hist,
                ("alias", _) => o.alias = !o.alias,
                ("def", _) => o.def = !o.def,
                ("explorer", _) => o.explorer = !o.explorer,
                ("login", _) => o.login = !o.login,
                _ => {}
            }
        }
        if key == "theme" {
            let t = self.ob.as_ref().unwrap().theme.clone();
            self.set_theme(&t);
        }
        self.ob_render();
        if key == "setup" && self.ob.as_ref().unwrap().setup == "own" {
            if let Some(i) = dom::q("#obdot") {
                dom::focus(&i);
            }
        }
    }
}

/// One step of the install animation: mark a task running, wait its duration, mark it done.
fn ob_tick(a: &mut App, gen: u32) {
    let Some(o) = a.ob.as_mut().filter(|o| o.gen == gen) else { return };
    if o.i >= o.tasks.len() {
        o.done = true;
        a.ob_render();
        if let Some(b) = dom::q_in(&id("ob"), "[data-ob=finish]") {
            dom::focus(&b);
        }
        return;
    }
    let i = o.i;
    o.tasks[i].st = "run";
    let ms = o.tasks[i].ms;
    a.ob_render();
    dom::set_timeout(ms, move || {
        with(|a| {
            // `x.st='done'` happens even if the wizard was closed meanwhile; only the tick is guarded.
            if let Some(o) = a.ob.as_mut().filter(|o| o.gen == gen) {
                o.tasks[i].st = "done";
                o.i += 1;
            }
            ob_tick(a, gen);
        })
    });
}
