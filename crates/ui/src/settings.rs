//! Settings tab: pages built from cards, draft editing, Save / Discard, settings.json view.

use crate::app::*;
use crate::cfg::{Cfg, Val};
use crate::dom::{self, id};
use crate::icons::*;
use crate::util::*;
use regex::Regex;
use std::sync::OnceLock;

pub enum Ctl {
    None,
    Html(String),
}
pub struct Card {
    pub ic: &'static str,
    pub t: String,
    pub d: String,
    pub c: Ctl,
    pub col: bool,
    pub raw: Option<String>,
    pub exp: Option<Vec<(String, String)>>,
}
fn card(ic: &'static str, t: &str, d: &str, c: String) -> Card {
    Card { ic, t: t.into(), d: d.into(), c: Ctl::Html(c), col: false, raw: None, exp: None }
}
fn raw(h: String) -> Card {
    Card { ic: "", t: String::new(), d: String::new(), c: Ctl::None, col: false, raw: Some(h), exp: None }
}
pub struct Group {
    pub h: String,
    pub c: Vec<Card>,
}
pub struct Page {
    pub id: &'static str,
    pub t: String,
    pub ic: &'static str,
    pub prof: Option<&'static str>,
    pub g: Vec<Group>,
}
fn grp(h: &str, c: Vec<Card>) -> Group {
    Group { h: h.into(), c }
}

pub const PROFS: [&str; 3] = ["zsh", "ps", "cmd"];

fn ic20(name: &str) -> String {
    i(p(name), 20).replacen("<svg", r#"<svg class="ic""#, 1)
}

impl App {
    fn d(&self) -> &Cfg {
        self.draft.as_ref().expect("draft")
    }
    fn tog(&self, k: &str) -> String {
        let v = self.d().truthy(k);
        format!(r#"<button class="tg" role="switch" aria-checked="{v}" data-k="{k}" data-ty="tog"><span class="st">{}</span><span class="sw2"></span></button>"#, if v { "On" } else { "Off" })
    }
    fn sel(&self, k: &str, o: &[(&str, String)]) -> String {
        let cur = self.d().s(k);
        format!(
            r#"<select class="ctl" data-k="{k}" data-ty="sel" aria-label="{k}">{}</select>"#,
            o.iter().map(|(v, l)| format!(r#"<option value="{v}"{}>{}</option>"#, if cur == *v { " selected" } else { "" }, esc(l))).collect::<String>()
        )
    }
    fn sel_s(&self, k: &str, o: &[(&str, &str)]) -> String {
        let o: Vec<(&str, String)> = o.iter().map(|(a, b)| (*a, b.to_string())).collect();
        self.sel(k, &o)
    }
    fn txt(&self, k: &str, cls: &str) -> String {
        format!(r#"<input class="ctl w {cls}" data-k="{k}" data-ty="txt" value="{}" spellcheck="false" aria-label="{k}">"#, esc(&self.d().s(k)))
    }
    fn numc(&self, k: &str, mn: u32, mx: u32) -> String {
        format!(r#"<input class="ctl num" type="number" min="{mn}" max="{mx}" data-k="{k}" data-ty="num" value="{}" aria-label="{k}">"#, self.d().s(k))
    }
    fn seg(&self, k: &str, o: &[(&str, &str)]) -> String {
        let cur = self.d().s(k);
        format!(
            r#"<div class="segc" role="radiogroup">{}</div>"#,
            o.iter().map(|(v, l)| format!(r#"<button role="radio" aria-checked="{}" data-k="{k}" data-ty="seg" data-v="{v}">{}</button>"#, cur == *v, esc(l))).collect::<String>()
        )
    }
    fn kbds(a: &[&str]) -> String {
        format!(r#"<span class="kbds">{}</span>"#, a.iter().map(|x| format!("<kbd>{}</kbd>", esc(x))).collect::<String>())
    }
    fn card_html(&self, c: &Card) -> String {
        if let Some(r) = &c.raw {
            return r.clone();
        }
        let hd = format!(r#"<div class="hd"><div>{}</div>{}</div>"#, esc(&c.t), if c.d.is_empty() { String::new() } else { format!(r#"<div class="ds">{}</div>"#, esc(&c.d)) });
        if let Some(exp) = &c.exp {
            let open = self.exp_open.contains(&c.t);
            return format!(
                r#"<div class="exp{}"><div class="card" data-exp="{}" role="button" aria-expanded="{open}" tabindex="0">{}{hd}<span class="chev2">{}</span></div>{}</div>"#,
                if open { " open" } else { "" },
                esc(&c.t),
                ic20(c.ic),
                i(r#"<path d="M4 6l4 4 4-4"/>"#, 16),
                if open { exp.iter().map(|(t, h)| format!(r#"<div class="ei"><div class="hd">{}</div>{h}</div>"#, esc(t))).collect::<String>() } else { String::new() }
            );
        }
        format!(
            r#"<div class="card{}">{}{hd}{}</div>"#,
            if c.col { " col" } else { "" },
            ic20(c.ic),
            match &c.c {
                Ctl::Html(h) => format!(r#"<div class="ct">{h}</div>"#),
                Ctl::None => String::new(),
            }
        )
    }

    fn theme_tiles(&self) -> String {
        let t = [
            ("system", "System", "linear-gradient(135deg,#eff1f5 0 50%,#1e1e2e 50% 100%)", "#1e66f5", "#89b4fa"),
            ("light", "Light", "#eff1f5", "#1e66f5", "#1e66f5"),
            ("dark", "Dark", "#1e1e2e", "#89b4fa", "#89b4fa"),
        ];
        let th = self.d().s("theme");
        format!(
            r#"<div class="card col">{}<div class="hd"><div>App theme</div><div class="ds">“System” follows the Windows light or dark setting.</div></div><div class="ct"><div class="tiles" role="radiogroup">{}</div></div></div>"#,
            ic20("contrast"),
            t.iter().map(|(v, l, bg, a1, a2)| tile(v, l, bg, a1, a2, th == *v, r#"data-k="theme" data-ty="seg""#)).collect::<String>()
        )
    }
    fn schemes_html(&self) -> String {
        struct S {
            n: &'static str,
            t: &'static str,
            u: &'static str,
            bg: &'static str,
            fg: &'static str,
            cur: &'static str,
            sel: &'static str,
            ansi: [&'static str; 16],
        }
        let schemes = [
            S { n: "Catppuccin Mocha", t: "dark", u: "Dark theme", bg: "#1e1e2e", fg: "#cdd6f4", cur: "#f5e0dc", sel: "#585b70", ansi: ["#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de", "#585b70", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8"] },
            S { n: "Catppuccin Latte", t: "light", u: "Light theme", bg: "#eff1f5", fg: "#4c4f69", cur: "#dc8a78", sel: "#acb0be", ansi: ["#5c5f77", "#d20f39", "#40a02b", "#df8e1d", "#1e66f5", "#ea76cb", "#179299", "#acb0be", "#6c6f85", "#d20f39", "#40a02b", "#df8e1d", "#1e66f5", "#ea76cb", "#179299", "#bcc0cc"] },
        ];
        let names = ["Black", "Red", "Green", "Yellow", "Blue", "Purple", "Cyan", "White"];
        let eff = self.eff();
        let body: String = schemes
            .iter()
            .map(|s| {
                let a = &s.ansi;
                let on = eff == s.t;
                format!(
                    r#"<div class="sc"><div class="spv" style="background:{bg};color:{fg}"><span style="color:{a13};font-weight:700">❯</span> <span style="color:{a2}">ls</span> <span style="color:{a6}">-la</span>
<span style="color:{a4};font-weight:700">src</span>  <span style="color:{a3}">README.md</span>  <span style="color:{a2};font-weight:700">install.ps1</span>
<span style="color:{a1}">error:</span> example · <span style="color:{a8}">comment</span> <span style="background:{cur};color:{bg}"> </span></div><div class="sinfo"><div class="sn"><span>{n}</span>{badge}</div><div class="ansi">{sw}</div><div class="roles">{roles}</div></div></div>"#,
                    bg = s.bg,
                    fg = s.fg,
                    a13 = a[13],
                    a2 = a[2],
                    a6 = a[6],
                    a4 = a[4],
                    a3 = a[3],
                    a1 = a[1],
                    a8 = a[8],
                    cur = s.cur,
                    n = s.n,
                    badge = if on { r#"<span class="badge">Active</span>"#.to_string() } else { format!(r#"<span class="ds" style="font-weight:400">{}</span>"#, s.u) },
                    sw = a.iter().enumerate().map(|(i, c)| format!(r#"<i style="background:{c}" title="{}{} · {c}"></i>"#, if i < 8 { "" } else { "Bright " }, names[i % 8])).collect::<String>(),
                    roles = [("Background", s.bg), ("Foreground", s.fg), ("Cursor", s.cur), ("Selection", s.sel)].iter().map(|(l, c)| format!(r#"<span><i style="background:{c}"></i>{l}<code>{c}</code></span>"#)).collect::<String>(),
                )
            })
            .collect();
        format!(r#"<div class="sch">{body}</div>"#)
    }
    fn preview_html(&self) -> String {
        let d = self.d();
        let fsz = d.n("fontSize");
        let row = if fsz >= 16.0 { 24 } else { 20 };
        let cur = match d.s("cursor").as_str() {
            "block" => r#"<span style="background:var(--rose);color:var(--base)">s</span>"#,
            "underline" => r#"<span style="box-shadow:inset 0 -2px 0 var(--rose)">s</span>"#,
            _ => r#"<span style="box-shadow:inset 2px 0 0 var(--rose)">s</span>"#,
        };
        let hlp = d.truthy("highlight");
        format!(
            r#"<div class="card col">{}<div class="hd"><div>Preview</div><div class="ds">Font, size, cursor and zsh options for this profile.</div></div><div class="ct" style="display:block"><div class="pv" style="--pfs:{}px;--prow:{row}px;--pfont:'{}','Cascadia Code',Consolas,monospace"><span style="color:var(--mauve);font-weight:700">❯</span> <span style="color:var(--{})">git</span> <span>statu</span>{cur}{}
<span style="color:var(--{}){}">gti</span> <span style="color:var(--{})">--version</span></div></div></div>"#,
            ic20("eye"),
            num(fsz),
            esc(&d.s("font")),
            if hlp { "green" } else { "text" },
            if d.truthy("autosuggest") { r#"<span style="color:var(--s2)"> --short</span>"# } else { "" },
            if hlp { "red" } else { "text" },
            if hlp { ";text-decoration:underline wavy" } else { "" },
            if hlp { "sky" } else { "text" }
        )
    }
    fn json_html(&self) -> String {
        use serde_json::json;
        if !crate::MOCKUP || self.real.is_some() {
            let path = self.real.as_ref().map(|r| r.settings_path.clone()).unwrap_or_else(|| "settings.json".into());
            let r = &crate::app::Real { settings_path: path, shell: String::new(), home: String::new(), home_disp: vec![], integrated: false };
            // Desktop app: the file itself, as saved (Ctrl+S writes it; edits to it apply at once).
            let v: serde_json::Value = serde_json::from_str(&self.cfg.to_json()).unwrap_or_default();
            let sorted: std::collections::BTreeMap<String, serde_json::Value> = v.as_object().map(|m| m.clone().into_iter().filter(|(k, _)| !crate::host::APP_UNUSED.contains(&k.as_str())).collect()).unwrap_or_default();
            let pretty = serde_json::to_string_pretty(&sorted).unwrap_or_default();
            return format!(
                r#"<div class="json"><button class="btn" data-openjson="{}">Open in editor</button>{}</div>"#,
                esc(&r.settings_path),
                highlight_json(&esc(&pretty))
            );
        }
        let d = self.d();
        let g = |k: &str| match k {
            "zsh" => "{9e1c2b4a-7f3d-4c1e-9a2b-6d5e4f3c2b1a}",
            "ps" => "{574e775e-4f2a-5b96-ac1e-a2962a402336}",
            _ => "{0caa0dad-35be-5f56-a8ff-afceeeaa6101}",
        };
        let numv = |k: &str| {
            let n = d.n(k);
            if n == n.trunc() { json!(n as i64) } else { json!(n) }
        };
        let fsz = d.n("fontSize") * 0.75;
        let fsize = if fsz == fsz.trunc() { json!(fsz as i64) } else { json!(fsz) };
        // Built as an ordered list of entries so the key order matches JSON.stringify.
        let mut parts: Vec<(String, serde_json::Value)> = vec![
            ("$schema".into(), json!("https://aka.ms/terminal-profiles-schema")),
            ("defaultProfile".into(), json!(g(&d.s("defaultProfile")))),
            ("startOnUserLogin".into(), json!(d.b("startOnLogin"))),
            ("firstWindowPreference".into(), json!(d.s("firstWindow"))),
            ("launchMode".into(), json!(d.s("launchMode"))),
            ("windowingBehavior".into(), json!(d.s("windowing"))),
            ("initialCols".into(), numv("cols")),
            ("initialRows".into(), numv("rows")),
            ("centerOnLaunch".into(), json!(d.b("center"))),
            ("copyOnSelect".into(), json!(d.b("copyOnSelect"))),
            ("copyFormatting".into(), json!(if d.s("copyFormat") == "text" { "none" } else { "all" })),
            ("wordDelimiters".into(), json!(d.s("wordDelims"))),
            ("confirmCloseAllTabs".into(), json!(d.b("confirmClose"))),
            ("multiLinePasteWarning".into(), json!(d.b("warnMultiPaste"))),
            ("largePasteWarning".into(), json!(d.b("warnLargePaste"))),
            ("tabSwitcherMode".into(), json!(d.s("tabSwitcher"))),
            ("alwaysShowTabs".into(), json!(d.b("alwaysTabs"))),
            ("tabWidthMode".into(), json!(d.s("tabWidth"))),
            ("useAcrylicInTabRow".into(), json!(d.b("acrylicTabs"))),
            ("disableAnimations".into(), json!(!d.b("anim"))),
            ("theme".into(), json!(d.s("theme"))),
            ("rendering.graphicsAPI".into(), json!(if d.s("renderer") == "atlas" { "direct3d11" } else { "direct2d" })),
            ("rendering.software".into(), json!(d.b("warp"))),
            ("rendering.forceFullRepaint".into(), json!(d.b("fullRepaint"))),
        ];
        let cursor = match d.s("cursor").as_str() {
            "bar" => "bar",
            "block" => "filledBox",
            _ => "underscore",
        };
        let profiles = format!(
            "{{\"defaults\":{{}},\"list\":[{},{},{}]}}",
            obj(&[
                ("guid", json!(g("zsh"))),
                ("name", json!(d.s("zshName"))),
                ("commandline", json!(d.s("zshCmd"))),
                ("startingDirectory", json!(d.s("zshDir"))),
                ("hidden", json!(d.b("zshHidden"))),
                ("font", serde_json::Value::String(format!("\u{0}{}", obj(&[("face", json!(d.s("font"))), ("size", fsize)])))),
                ("cursorShape", json!(cursor)),
                ("colorScheme", serde_json::Value::String(format!("\u{0}{}", obj(&[("dark", json!("Catppuccin Mocha")), ("light", json!("Catppuccin Latte"))])))),
            ]),
            obj(&[("guid", json!(g("ps"))), ("name", json!(d.s("psName"))), ("commandline", json!(d.s("psCmd"))), ("startingDirectory", json!(d.s("psDir"))), ("hidden", json!(d.b("psHidden")))]),
            obj(&[("guid", json!(g("cmd"))), ("name", json!(d.s("cmdName"))), ("commandline", json!(d.s("cmdCmd"))), ("startingDirectory", json!(d.s("cmdDir"))), ("hidden", json!(d.b("cmdHidden")))]),
        );
        parts.push(("profiles".into(), serde_json::Value::String(format!("\u{0}{profiles}"))));
        parts.push((
            "termindows".into(),
            serde_json::Value::String(format!(
                "\u{0}{}",
                obj(&[("riskyPasteWarning", json!(d.b("warnRiskyPaste"))), ("statusBar", json!(d.b("statusBar"))), ("autosuggestions", json!(d.b("autosuggest"))), ("syntaxHighlighting", json!(d.b("highlight")))])
            )),
        ));
        let compact = obj(&parts.iter().map(|(k, v)| (k.as_str(), v.clone())).collect::<Vec<_>>());
        let pretty = pretty_json(&compact);
        let js = highlight_json(&esc(&pretty));
        format!(r#"<div class="json"><button class="btn" data-copyjson>Copy</button>{js}</div>"#)
    }

    fn pages(&self) -> Vec<Page> {
        let d = self.d();
        // The desktop app lists only settings that do something there (the web demo keeps the
        // mock-up's full set); those read at launch say so.
        let app = !crate::MOCKUP || self.real.is_some();
        const NEXT: &str = " Applies the next time Termindows starts.";
        let name = |k: &str| d.s(&format!("{k}Name"));
        let mut startup = vec![card("user", "Default profile", "Opened at launch and with the + button.", self.sel("defaultProfile", &[("zsh", name("zsh")), ("ps", name("ps")), ("cmd", name("cmd"))]))];
        if !app {
            startup.push(card("window", "Default terminal application", "Used when a command-line program is launched on its own.", self.sel_s("defTerm", &[("wt", "Termindows"), ("conhost", "Windows Console Host"), ("auto", "Let Windows decide")])));
        }
        startup.push(card("power", if app { "Launch when you sign in" } else { "Launch on machine startup" }, "", self.tog("startOnLogin")));
        startup.push(card("restore", "When Termindows starts", "", self.sel_s("firstWindow", &[("defaultProfile", "Open a tab with the default profile"), ("persistedWindowLayout", "Open tabs from the previous session")])));
        if app {
            startup.push(card("max", "Launch mode", &format!("How the window appears when it opens.{NEXT}"), self.sel_s("launchMode", &[("default", "Default"), ("maximized", "Maximized"), ("fullscreen", "Full screen")])));
        } else {
            startup.push(card("max", "Launch mode", "How the window appears when it opens.", self.sel_s("launchMode", &[("default", "Default"), ("maximized", "Maximized"), ("fullscreen", "Full screen"), ("focus", "Focus"), ("maximizedFocus", "Maximized focus")])));
            startup.push(card("stack", "New instance behavior", "", self.sel_s("windowing", &[("useNew", "Create a new window"), ("useExisting", "Attach to the most recent window"), ("useAnyExisting", "Attach to the most recent window on any desktop")])));
        }
        startup.push(Card {
            ic: "grid",
            t: "Launch size".into(),
            d: format!("{} columns · {} rows{}", d.s("cols"), d.s("rows"), if app { NEXT } else { "" }),
            c: Ctl::None,
            col: false,
            raw: None,
            exp: Some(vec![("Columns".into(), self.numc("cols", 10, 300)), ("Rows".into(), self.numc("rows", 5, 120))]),
        });
        startup.push(card("center", "Center on launch", if app { NEXT.trim() } else { "" }, self.tog("center")));
        startup.push(card("restore", "First-launch setup", "Walk through shell, theme and Windows integration again.", r#"<button class="btn" data-runsetup>Run setup</button>"#.into()));
        let actions: Vec<Card> = [
            ("New tab", &["Ctrl", "Shift", "T"][..]),
            ("Close tab", &["Ctrl", "Shift", "W"]),
            ("Next tab", &["Ctrl", "Tab"]),
            ("Command palette", &["Ctrl", "Shift", "P"]),
            ("Settings", &["Ctrl", ","]),
            ("Save settings", &["Ctrl", "S"]),
            ("Clear terminal", &["Ctrl", "L"]),
            ("Cancel line", &["Ctrl", "C"]),
            ("Accept suggestion", &["→"]),
            ("Complete", &["Tab"]),
            ("Split pane right", &["Alt", "Shift", "="]),
            ("Split pane down", &["Alt", "Shift", "-"]),
            ("Move between panes", &["Alt", "←↑→↓"]),
            ("Copy", &["Ctrl", "Shift", "C"]),
            ("Paste", &["Ctrl", "Shift", "V"]),
            ("Full screen", &["F11"]),
        ]
        .iter()
        .map(|(t, k)| card("keyboard", t, "", App::kbds(k)))
        .collect();
        let general = |k: &str| {
            vec![
                card("tag", "Name", "", self.txt(&format!("{k}Name"), "")),
                card("term", "Command line", "", self.txt(&format!("{k}Cmd"), "mono")),
                card("folder", "Starting directory", "", self.txt(&format!("{k}Dir"), "mono")),
                card("hide", "Hide from the dropdown", "", self.tog(&format!("{k}Hidden"))),
            ]
        };
        let mut pages = vec![
            Page { id: "startup", t: "Startup".into(), ic: "power", prof: None, g: vec![grp("", startup)] },
            Page {
                id: "interact",
                t: "Interaction".into(),
                ic: "pointer",
                prof: None,
                g: vec![
                    grp("Selection", vec![
                        card("copy", "Automatically copy selection to clipboard", "Text you select with the mouse is copied right away.", self.tog("copyOnSelect")),
                        if app { card("doc", "Text format when copying", "", self.sel_s("copyFormat", &[("text", "Plain text only"), ("html", "Text and HTML (keeps colors)")])) } else { card("doc", "Text format when copying", "", self.sel_s("copyFormat", &[("text", "Plain text only"), ("html", "HTML"), ("all", "All formats")])) },
                        card("text", "Word delimiters", "Characters that stop a double-click selection.", self.txt("wordDelims", "mono")),
                    ]),
                    grp("Pasting", vec![
                        card("text", "Warn when pasting more than one line", "In zsh each line runs as its own command.", self.tog("warnMultiPaste")),
                        card("doc", "Warn when pasting more than 5 KiB", "", self.tog("warnLargePaste")),
                        card("alert", "Flag risky commands when pasting", "Recursive deletes, downloads piped into a shell, invisible characters.", self.tog("warnRiskyPaste")),
                    ]),
                    grp("Tabs", vec![
                        card("alert", "Warn when closing more than one tab", "Before closing a window that holds several tabs.", self.tog("confirmClose")),
                        if app { card("tabs", "Ctrl+Tab order", "", self.sel_s("tabSwitcher", &[("mru", "Most recently used"), ("inOrder", "Tab order")])) } else { card("tabs", "Tab switcher (Ctrl+Tab)", "", self.sel_s("tabSwitcher", &[("mru", "Most recently used order"), ("inOrder", "Tab order"), ("disabled", "Disabled")])) },
                    ]),
                ],
            },
            Page {
                id: "appear",
                t: "Appearance".into(),
                ic: "contrast",
                prof: None,
                g: vec![
                    grp("Theme", vec![raw(self.theme_tiles())]),
                    grp("Window", vec![
                        card("tabs", "Always show tabs", "", self.tog("alwaysTabs")),
                        card("tabs", "Tab width mode", "", self.sel_s("tabWidth", &[("equal", "Equal"), ("titleLength", "Size to title"), ("compact", "Compact")])),
                        card("status", "Status bar", "Shell, git branch, path, encoding and size.", self.tog("statusBar")),
                        card("blur", "Acrylic in tab row", "", self.tog("acrylicTabs")),
                        card("motion", "Animations", "Tabs, command blocks and theme changes.", self.tog("anim")),
                    ]),
                ],
            },
            Page { id: "schemes", t: "Color schemes".into(), ic: "palette", prof: None, g: vec![grp("", vec![raw(self.schemes_html())])] },
            Page {
                id: "render",
                t: "Rendering".into(),
                ic: "chip",
                prof: None,
                g: vec![grp("", vec![
                    card("chip", "Graphics API", "", self.sel_s("renderer", &[("atlas", "Atlas · Direct3D 11"), ("d2d", "Direct2D")])),
                    card("monitor", "Use software rendering (WARP)", "For machines without a supported GPU.", self.tog("warp")),
                    card("film", "Redraw entire screen every frame", "A diagnostic option, and slower.", self.tog("fullRepaint")),
                ])],
            },
            Page { id: "actions", t: "Actions".into(), ic: "keyboard", prof: None, g: vec![grp("", actions)] },
            Page {
                id: "p-zsh",
                t: name("zsh"),
                ic: "",
                prof: Some("zsh"),
                g: vec![
                    grp("General", general("zsh")),
                    grp("Appearance", vec![
                        raw(self.preview_html()),
                        card("font", "Font face", "", self.sel_s("font", &[("Cascadia Code", "Cascadia Code"), ("Cascadia Mono", "Cascadia Mono"), ("Consolas", "Consolas")])),
                        card("size", "Font size", "Rows stay on the 4px grid: 20px up to 14, 24px at 16.", self.seg("fontSize", &[("13", "13"), ("14", "14"), ("16", "16")])),
                        card("ibeam", "Cursor shape", "", self.seg("cursor", &[("bar", "Bar"), ("block", "Block"), ("underline", "Underscore")])),
                    ]),
                    grp("zsh", vec![
                        card("spark", "Autosuggestions", "Suggests the rest of the command from history (→ to accept).", self.tog("autosuggest")),
                        card("marker", "Syntax highlighting", "Known commands in green, unknown ones in red.", self.tog("highlight")),
                    ]),
                ],
            },
            Page { id: "p-ps", t: name("ps"), ic: "", prof: Some("ps"), g: vec![grp("General", general("ps"))] },
            Page { id: "p-cmd", t: name("cmd"), ic: "", prof: Some("cmd"), g: vec![grp("General", general("cmd"))] },
            Page { id: "json", t: "settings.json".into(), ic: "braces", prof: None, g: vec![grp("", vec![raw(self.json_html())])] },
        ];
        if app {
            for pg in pages.iter_mut() {
                for g in pg.g.iter_mut() {
                    g.c.retain(|c| c.t != "Acrylic in tab row");
                }
                if pg.id == "render" {
                    // The page is drawn by the system's web view: its GPU use is the one choice.
                    pg.g = vec![grp("", vec![card("monitor", "Software rendering", &format!("Draw without the GPU, for machines whose graphics driver misbehaves.{NEXT}"), self.tog("warp"))])];
                }
            }
        }
        pages
    }

    pub fn render_settings(&mut self, keep_focus: bool) {
        let (page, q) = match &self.tabs[self.cur] {
            Tab::Set { page, q, .. } => (page.clone(), q.clone()),
            _ => return,
        };
        let pg = self.pages();
        let get = |pid: &str| pg.iter().find(|p| p.id == pid);
        let p = get(&page).unwrap_or(&pg[0]);
        let ql = trim(&q).to_lowercase();
        let hit = |pid: &str| {
            if ql.is_empty() {
                return true;
            }
            let x = get(pid).unwrap();
            x.t.to_lowercase().contains(&ql) || x.g.iter().any(|g| g.c.iter().any(|c| c.t.to_lowercase().contains(&ql) || c.d.to_lowercase().contains(&ql)))
        };
        let ni = |pid: &str, label: &str, icon: String| {
            if !hit(pid) {
                return String::new();
            }
            format!(r#"<button class="ni" data-pg="{pid}"{}>{icon}<span class="lbl">{}</span></button>"#, if page == pid { r#" aria-current="page""# } else { "" }, esc(label))
        };
        let prof: String = PROFS.iter().map(|k| ni(&format!("p-{k}"), &self.d().s(&format!("{k}Name")), profico(k, 16))).collect();
        let mut nav = format!(r#"<div class="ssearch">{}<input id="sq" placeholder="Search settings" value="{}" aria-label="Search settings"></div>"#, i(crate::icons::p("search"), 12), esc(&q));
        for pid in ["startup", "interact", "appear", "schemes", "render", "actions"] {
            let x = get(pid).unwrap();
            nav += &ni(pid, &x.t, i(crate::icons::p(x.ic), 16));
        }
        if !prof.is_empty() {
            nav += &format!(r#"<div class="nh">Profiles</div>{prof}"#);
        }
        nav += r#"<div class="nsp"></div><div class="ndiv"></div>"#;
        nav += &ni("json", "Open JSON file", i(crate::icons::p("braces"), 16));
        let head = match p.prof {
            Some(k) => format!(
                r#"<div class="phead">{}<div><h1>{}{}</h1><div class="ds" style="color:var(--sub0)">{}</div></div></div>"#,
                profico(k, 48).replacen("<svg", r#"<svg class="big""#, 1),
                esc(&p.t),
                if self.d().s("defaultProfile") == k { r#"<span class="badge">Default profile</span>"# } else { "" },
                esc(&self.d().s(&format!("{k}Cmd")))
            ),
            None => format!(r#"<h1 class="crumb">{}</h1>"#, esc(&p.t)),
        };
        let body: String = p
            .g
            .iter()
            .map(|g| format!("{}<div class=\"cards\">{}</div>", if g.h.is_empty() { String::new() } else { format!(r#"<h2 class="sh">{}</h2>"#, esc(&g.h)) }, g.c.iter().map(|c| self.card_html(c)).collect::<String>()))
            .collect();
        let dirty = self.is_dirty();
        let sp = dom::q("#spage");
        let top = sp.map(|s| s.scroll_top()).unwrap_or(0);
        let ae = dom::active_element();
        let ak = ae.as_ref().and_then(|e| dom::data(e, "k"));
        let av = ae.as_ref().and_then(|e| dom::data(e, "v"));
        let isq = ae.as_ref().map(|e| e.id() == "sq").unwrap_or(false);
        let html = format!(
            r#"<nav class="snav" aria-label="Settings">{nav}</nav><div class="spage" id="spage"><div class="sin">{head}{body}</div></div><div class="sfoot"><div class="msg{}"><i></i><span>{}</span></div><button class="btn" data-sact="discard"{}>Discard changes</button><button class="btn acc" data-sact="save"{}>Save</button></div>"#,
            if dirty { " dirty" } else { "" },
            if dirty { "Unsaved changes" } else { "All settings saved" },
            if dirty { "" } else { " disabled" },
            if dirty { "" } else { " disabled" }
        );
        dom::set_html(&id("set"), &html);
        id("spage").set_scroll_top(top);
        if keep_focus {
            if isq {
                let i: web_sys::HtmlInputElement = wasm_bindgen::JsCast::unchecked_into(id("sq"));
                let _ = i.focus();
                let l = i.value().encode_utf16().count() as u32;
                let _ = i.set_selection_range(l, l);
            } else if let Some(k) = ak {
                let sel = match av {
                    Some(v) => format!(r#"[data-k="{k}"][data-v="{v}"]"#),
                    None => format!(r#"[data-k="{k}"]"#),
                };
                if let Some(e) = dom::q_in(&id("set"), &sel) {
                    let _ = e.focus();
                }
            }
        }
    }
    pub fn refresh_dirty(&mut self) {
        let dirty = self.is_dirty();
        let set = id("set");
        if let Some(m) = dom::q_in(&set, ".msg") {
            let _ = m.class_list().toggle_with_force("dirty", dirty);
            if let Some(sp) = dom::q_in(&m, "span") {
                sp.set_text_content(Some(if dirty { "Unsaved changes" } else { "All settings saved" }));
            }
            for b in dom::q_all(&set, "[data-sact]") {
                if dirty { b.remove_attribute("disabled").unwrap() } else { b.set_attribute("disabled", "").unwrap() }
            }
        }
        self.render_tabs();
        self.render_status();
    }
    pub fn set_draft(&mut self, k: &str, v: Val) {
        if let Some(d) = self.draft.as_mut() {
            d.set(k, v);
        }
    }
    /// Value from a control: numbers stay numbers when the default is a number.
    pub fn typed(k: &str, v: &str) -> Val {
        match crate::cfg::defaults().get(k) {
            Some(Val::N(_)) => Val::N(v.parse::<f64>().unwrap_or(f64::NAN)),
            _ => Val::S(v.to_string()),
        }
    }
    pub fn save_settings(&mut self) {
        let Some(d) = self.draft.clone() else { return };
        let was = self.cfg.b("startOnLogin");
        self.cfg = d;
        self.sync_startup(was);
        self.cfg.save();
        self.apply_cfg();
        self.render_all();
    }
    /// Desktop app: "Launch when you sign in" is a system entry (Run key / XDG autostart): it
    /// changes when the setting does.
    pub fn sync_startup(&self, was: bool) {
        let now = self.cfg.b("startOnLogin");
        if self.real.is_some() && now != was {
            crate::host::send_pub(serde_json::json!({ "t": "startup", "on": now }));
        }
    }
    pub fn discard_settings(&mut self) {
        if self.draft.is_none() {
            return;
        }
        self.draft = Some(self.cfg.clone());
        self.render_all();
    }
    pub fn open_settings(&mut self, page: Option<&str>) {
        self.close_menu();
        let i = match self.tabs.iter().position(|t| matches!(t, Tab::Set { .. })) {
            Some(i) => {
                if let (Some(pg), Tab::Set { page: p, .. }) = (page, &mut self.tabs[i]) {
                    *p = pg.to_string();
                }
                i
            }
            None => {
                self.sid += 1;
                self.tabs.push(Tab::Set { page: page.unwrap_or("startup").into(), q: String::new() });
                self.tabs.len() - 1
            }
        };
        if self.draft.is_none() {
            self.draft = Some(self.cfg.clone());
        }
        self.cur = i;
        self.render_all();
    }
}

pub fn tile(v: &str, l: &str, bg: &str, a1: &str, a2: &str, on: bool, attrs: &str) -> String {
    format!(
        r#"<button class="tile" role="radio" aria-checked="{on}" {attrs} data-v="{v}"><span class="mini"><span class="h" style="background:{bg}"></span><b style="top:16px;width:40%;background:{a1}"></b><b style="top:30px;width:62%;background:{a2};opacity:.45"></b><b style="top:44px;width:30%;background:{a2};opacity:.45"></b></span><span class="lb"><span class="rd"></span>{l}</span></button>"#
    )
}

/// Serializes ordered pairs as a compact JSON object; values marked with a leading NUL are raw JSON.
fn obj(pairs: &[(&str, serde_json::Value)]) -> String {
    let body: Vec<String> = pairs
        .iter()
        .map(|(k, v)| {
            let val = match v {
                serde_json::Value::String(s) if s.starts_with('\u{0}') => s[1..].to_string(),
                other => other.to_string(),
            };
            format!("{}:{}", serde_json::Value::String(k.to_string()), val)
        })
        .collect();
    format!("{{{}}}", body.join(","))
}

/// `JSON.stringify(o,null,2)` from compact JSON text (keeps key order; empty objects stay `{}`).
fn pretty_json(src: &str) -> String {
    let mut out = String::new();
    let mut indent = 0usize;
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let nl = |out: &mut String, n: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(n));
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                out.push(c);
                i += 1;
                while i < chars.len() {
                    let d = chars[i];
                    out.push(d);
                    if d == '\\' {
                        i += 1;
                        out.push(chars[i]);
                    } else if d == '"' {
                        break;
                    }
                    i += 1;
                }
            }
            '{' | '[' => {
                let close = if c == '{' { '}' } else { ']' };
                if chars.get(i + 1) == Some(&close) {
                    out.push(c);
                    out.push(close);
                    i += 1;
                } else {
                    out.push(c);
                    indent += 1;
                    nl(&mut out, indent);
                }
            }
            '}' | ']' => {
                indent -= 1;
                nl(&mut out, indent);
                out.push(c);
            }
            ',' => {
                out.push(c);
                nl(&mut out, indent);
            }
            ':' => out.push_str(": "),
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

fn re_json_str() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(&quot;(?:[^&]|&[^q]|&q[^u]|&qu[^o]|&quo[^t]|&quot[^;])*?&quot;)(\s*:)?"#).unwrap())
}
/// Replicates the two `.replace` calls of `jsonHTML` (including the `(?!...)` lookahead by hand).
fn highlight_json(s: &str) -> String {
    let step1 = re_json_str().replace_all(s, |c: &regex::Captures| {
        if c.get(2).is_some() {
            format!(r#"<span class="k">{}</span><span class="p">:</span>"#, &c[1])
        } else {
            format!(r#"<span class="s">{}</span>"#, &c[1])
        }
    });
    // /\b(true|false|null|-?\d+(?:\.\d+)?)\b(?![^<]*<\/span>)/g
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(r"\b(true|false|null|-?[0-9]+(?:\.[0-9]+)?)\b").unwrap());
    let mut out = String::new();
    let mut last = 0;
    for m in re.find_iter(&step1) {
        let after = &step1[m.end()..];
        let inside = match after.find('<') {
            Some(p) => after[p..].starts_with("</span>"),
            None => false,
        };
        out.push_str(&step1[last..m.start()]);
        if inside {
            out.push_str(m.as_str());
        } else {
            out.push_str(&format!(r#"<span class="n">{}</span>"#, m.as_str()));
        }
        last = m.end();
    }
    out.push_str(&step1[last..]);
    out
}
