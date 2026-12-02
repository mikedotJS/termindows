//! Command palette and the new-tab dropdown (profiles menu).

use crate::app::*;
use crate::dom::{self, id};
use crate::icons::*;
use crate::settings::PROFS;
use crate::util::*;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy)]
pub enum Act {
    AddTab,
    CloseTab,
    NextTab,
    Clear,
    Settings(Option<&'static str>),
    Max,
    Split(char),
    ClosePane,
    Paste,
    SelectAll,
    Setup,
    Theme(&'static str),
    Run(&'static str),
    Report,
}
pub struct Action {
    pub g: &'static str,
    pub l: &'static str,
    pub k: &'static [&'static str],
    pub cmd: bool,
    pub f: Act,
}
const fn a(g: &'static str, l: &'static str, k: &'static [&'static str], f: Act) -> Action {
    Action { g, l, k, cmd: false, f }
}
const fn r(l: &'static str) -> Action {
    Action { g: "Run", l, k: &[], cmd: true, f: Act::Run(l) }
}
pub static ACTIONS: [Action; 23] = [
    a("Actions", "New tab", &["Ctrl", "Shift", "T"], Act::AddTab),
    a("Actions", "Close tab", &["Ctrl", "Shift", "W"], Act::CloseTab),
    a("Actions", "Next tab", &["Ctrl", "Tab"], Act::NextTab),
    a("Actions", "Clear terminal", &["Ctrl", "L"], Act::Clear),
    a("Settings", "Open settings", &["Ctrl", ","], Act::Settings(None)),
    a("Settings", "Settings: appearance", &[], Act::Settings(Some("appear"))),
    a("Settings", "Settings: zsh profile", &[], Act::Settings(Some("p-zsh"))),
    a("Settings", "Open settings.json", &[], Act::Settings(Some("json"))),
    a("Actions", "Maximize window", &["F11"], Act::Max),
    a("Panes", "Split pane right", &["Alt", "Shift", "="], Act::Split('v')),
    a("Panes", "Split pane down", &["Alt", "Shift", "-"], Act::Split('h')),
    a("Panes", "Close pane", &["Ctrl", "Shift", "W"], Act::ClosePane),
    a("Clipboard", "Paste", &["Ctrl", "Shift", "V"], Act::Paste),
    a("Clipboard", "Select all", &["Ctrl", "Shift", "A"], Act::SelectAll),
    a("Setup", "Run setup again", &[], Act::Setup),
    a("Help", "Save a diagnostic report", &[], Act::Report),
    a("Theme", "Theme: system", &[], Act::Theme("system")),
    a("Theme", "Theme: light", &[], Act::Theme("light")),
    a("Theme", "Theme: dark", &[], Act::Theme("dark")),
    r("claude"),
    r("git status"),
    r("git log --oneline"),
    r("ls -la"),
];

fn fuzzy(q: &str, s: &str) -> bool {
    let q: Vec<char> = q.chars().collect();
    let mut i = 0;
    for c in s.chars() {
        if i < q.len() && c == q[i] {
            i += 1;
        }
    }
    i == q.len()
}

/// Maximize: the window in the desktop app; in a browser tab, the page's window frame.
pub fn toggle_max() {
    if dom::is_app() {
        dom::ipc("max");
        return;
    }
    let _ = id("win").class_list().toggle("max");
}

impl App {
    pub fn run_act(&mut self, f: Act) {
        match f {
            Act::AddTab => self.add_tab(),
            Act::CloseTab => {
                let c = self.cur;
                self.close_tab(c)
            }
            Act::NextTab => {
                if self.real.is_some() {
                    self.switch_tab(false);
                } else {
                    self.cur = (self.cur + 1) % self.tabs.len();
                    self.render_all();
                }
            }
            Act::Clear => {
                if self.is_set() {
                    return;
                }
                let s = self.sm();
                s.blocks.clear();
                s.motd.clear();
                self.render_all();
            }
            Act::Settings(p) => self.open_settings(p),
            Act::Max => toggle_max(),
            Act::Split(d) => self.split_pane(d),
            Act::ClosePane => self.close_pane(),
            Act::Paste => self.paste_clipboard(),
            Act::SelectAll => crate::clip::select_all(self),
            Act::Setup => self.open_setup(),
            Act::Theme(t) => self.set_theme(t),
            Act::Run(c) => self.run_cmd(c),
            Act::Report => self.diag_report(),
        }
    }

    pub fn open_pal(&mut self) {
        dom::set_hidden(&id("pal"), false);
        let q: web_sys::HtmlInputElement = id("palq").unchecked_into();
        q.set_value("");
        self.pal_sel = 0;
        self.render_pal();
        let _ = q.focus();
    }
    pub fn close_pal(&mut self) {
        dom::set_hidden(&id("pal"), true);
        self.focus_kb();
    }
    pub fn render_pal(&mut self) {
        let qv = id("palq").unchecked_into::<web_sys::HtmlInputElement>().value();
        let q = trim(&qv.to_lowercase()).to_string();
        self.pal_items = (0..ACTIONS.len()).filter(|&i| q.is_empty() || ACTIONS[i].l.to_lowercase().contains(&q)).collect();
        if self.pal_items.is_empty() {
            self.pal_items = (0..ACTIONS.len()).filter(|&i| fuzzy(&q, &ACTIONS[i].l.to_lowercase())).collect();
        }
        let pall = id("pall");
        if self.pal_items.is_empty() {
            dom::set_html(&pall, &format!(r#"<li class="none">No action · Enter runs “{}”</li>"#, esc(&qv)));
            return;
        }
        let mut g = "";
        let mut h = String::new();
        for (i, &ai) in self.pal_items.iter().enumerate() {
            let a = &ACTIONS[ai];
            if a.g != g {
                g = a.g;
                h += &format!(r#"<div class="grp">{g}</div>"#);
            }
            h += &format!(
                r#"<li class="{}" data-i="{i}">{}{}</li>"#,
                if i == self.pal_sel { "on" } else { "" },
                if a.cmd { format!("<code>{}</code>", esc(a.l)) } else { esc(a.l) },
                if a.k.is_empty() { String::new() } else { format!(r#"<span class="k">{}</span>"#, a.k.iter().map(|x| format!("<kbd>{x}</kbd>")).collect::<String>()) }
            );
        }
        dom::set_html(&pall, &h);
        if let Some(on) = dom::q_in(&pall, ".on") {
            let o = web_sys::ScrollIntoViewOptions::new();
            o.set_block(web_sys::ScrollLogicalPosition::Nearest);
            on.scroll_into_view_with_scroll_into_view_options(&o);
        }
    }
    pub fn pal_key(&mut self, k: &str) -> bool {
        match k {
            "Escape" => {
                self.close_pal();
                true
            }
            "ArrowDown" | "ArrowUp" => {
                let n = self.pal_items.len();
                if n > 0 {
                    self.pal_sel = (self.pal_sel + if k == "ArrowDown" { 1 } else { n - 1 }) % n;
                    self.render_pal();
                }
                true
            }
            "Enter" => {
                let item = self.pal_items.get(self.pal_sel).copied();
                let v = id("palq").unchecked_into::<web_sys::HtmlInputElement>().value();
                self.close_pal();
                match item {
                    Some(i) => self.run_act(ACTIONS[i].f),
                    None => {
                        if !trim(&v).is_empty() {
                            self.run_cmd(&v)
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    // ── profiles dropdown ──
    pub fn open_menu(&mut self) {
        let items: String = PROFS
            .iter()
            .filter(|k| !self.cfg.b(&format!("{k}Hidden")))
            .enumerate()
            .map(|(i, k)| format!(r#"<button data-prof="{k}">{}<span>{}</span><span class="kb">Ctrl+Shift+{}</span></button>"#, profico(k, 16), esc(&self.cfg.s(&format!("{k}Name"))), i + 1))
            .collect();
        let menu = id("menu");
        dom::set_html(
            &menu,
            &format!(
                r#"{items}<button data-m="claude">{CCICO}<span>Claude Code</span><span class="kb">claude</span></button><hr><button data-m="settings">{}<span>Settings</span><span class="kb">Ctrl+,</span></button><button data-m="pal">{}<span>Command palette</span><span class="kb">Ctrl+Shift+P</span></button>"#,
                gear(),
                i(p("search"), 16)
            ),
        );
        let b = id("palbtn").get_bounding_client_rect();
        let w = id("win").get_bounding_client_rect();
        menu.style().set_property("left", &format!("{}px", num((b.left() - w.left()).min(w.width() - 288.0).max(8.0)))).unwrap();
        dom::set_hidden(&menu, false);
        if let Some(btn) = dom::q_in(&menu, "button") {
            dom::focus(&btn);
        }
    }
    pub fn close_menu(&mut self) {
        dom::set_hidden(&id("menu"), true);
    }
    pub fn menu_pick(&mut self, m: &str) {
        self.close_menu();
        match m {
            "settings" => self.open_settings(None),
            "claude" => {
                let n = self.new_session(None);
                self.sess_mut(n).motd = App::motd();
                self.cur = self.tabs.len() - 1;
                self.submit(Some("claude".into()));
                self.focus_kb();
            }
            _ => self.open_pal(),
        }
    }
}
