//! Rendering of the window chrome: tabs, live prompt, status bar, panes, theme and toasts.

use crate::app::*;
use crate::cfg::Val;
use crate::dom::{self, id};
use crate::fsys;
use crate::icons::*;
use crate::shell::{tlbl, Meta};
use crate::util::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

/// `x.replace(/^.*\/(?=.)/,'')`
fn comp_label(x: &str) -> String {
    let chars: Vec<char> = x.chars().collect();
    for i in (0..chars.len().saturating_sub(1)).rev() {
        if chars[i] == '/' {
            return chars[i + 1..].iter().collect();
        }
    }
    x.to_string()
}

impl App {
    pub fn render_all(&mut self) {
        let st = self.is_set();
        dom::set_hidden(&id("panes"), st);
        dom::set_hidden(&id("set"), !st);
        if st {
            self.render_settings(false);
            self.render_tabs();
            self.render_status();
            return;
        }
        self.render_panes();
        let sid = self.cur_sid().unwrap();
        if self.sess(sid).cc.is_some() {
            dom::set_hidden(&id("out"), true);
            dom::set_hidden(&id("live"), true);
            dom::set_hidden(&id("ccv"), false);
            self.render_cc();
            self.render_tabs();
            self.render_status();
            return;
        }
        dom::set_hidden(&id("out"), false);
        dom::set_hidden(&id("ccv"), true);
        if self.screen_mode(sid) {
            // Full-screen program (or a shell without integration): the terminal screen itself.
            dom::set_hidden(&id("live"), true);
            self.out_cache = None;
            dom::set_html(&id("out"), &self.screen_html(sid));
            self.render_tabs();
            self.render_status();
            self.sync_term_sizes();
            return;
        }
        let busy = self.busy(sid);
        dom::set_hidden(&id("live"), busy);
        let s = self.sess(sid);
        let motd = s.motd.clone();
        let blocks: Vec<String> = s.blocks.iter().map(App::block_html).collect();
        let out = id("out");
        let shown = out.query_selector_all(":scope > .blk").ok();
        let same_base = match (&self.out_cache, &shown) {
            (Some((cs, cm, cb)), Some(list)) => *cs == sid && *cm == motd && cb.len() <= blocks.len() && list.length() as usize == cb.len(),
            _ => false,
        };
        if same_base {
            // Patch the blocks that changed in place, append the new ones (only those fade in).
            let (_, _, cb) = self.out_cache.as_ref().unwrap();
            let list = shown.unwrap();
            for (i, h) in blocks.iter().enumerate() {
                if i < cb.len() {
                    if cb[i] != *h {
                        if let Some(el) = list.get(i as u32) {
                            dom::patch_element(&el.unchecked_into(), h);
                        }
                    }
                } else {
                    let _ = out.insert_adjacent_html("beforeend", h);
                }
            }
        } else {
            dom::set_html(&out, &format!("{motd}{}", blocks.concat()));
        }
        self.out_cache = Some((sid, motd, blocks));
        if busy {
            self.render_status();
            let term = id("term");
            term.set_scroll_top(term.scroll_height());
        } else {
            self.render_live();
        }
        self.render_tabs();
        self.sync_term_sizes();
    }

    pub fn render_live(&mut self) {
        if self.is_set() {
            return;
        }
        let sid = self.cur_sid().unwrap();
        if self.sess(sid).cc.is_some() {
            self.render_cc();
            return;
        }
        let g = self.suggestion(sid);
        let s = self.sess(sid);
        let (b, p) = (s.buf.clone(), s.pos);
        let mut html = self.hl(&cslice(&b, 0, p));
        if p < clen(&b) {
            html += &format!(r#"<span class="cur">{}</span>{}"#, esc(&cat(&b, p).unwrap().to_string()), esc(&cfrom(&b, p + 1)));
        } else {
            html += r#"<span class="cur end"></span>"#;
            if !g.is_empty() {
                html += &format!(r#"<span class="ghost">{}</span>"#, esc(&g));
            }
        }
        let comp = match &s.comp {
            Some(c) => format!(
                r#"<div class="comp">{}</div>"#,
                c.full
                    .iter()
                    .enumerate()
                    .map(|(i, x)| format!(r#"<span class="{}{}">{}</span>"#, if i as i32 == c.i { "sel " } else { "" }, if x.ends_with('/') { "d" } else { "" }, esc(&comp_label(x))))
                    .collect::<String>()
            ),
            None => String::new(),
        };
        let prompt = self.prompt_for(sid, &html, &Meta { code: s.last, dur: 0, t: dom::now() });
        dom::set_html(&id("live"), &format!("{prompt}{comp}"));
        self.render_status();
        let term = id("term");
        term.set_scroll_top(term.scroll_height());
    }

    pub fn render_tabs(&mut self) {
        let dirty = self.is_dirty();
        let mut h = String::new();
        for (i, t) in self.tabs.iter().enumerate() {
            let on = i == self.cur;
            let (ico, title, dot) = match t {
                Tab::Set { .. } => (gear(), "Settings".to_string(), if dirty { r#"<span class="run" style="background:var(--peach)" title="Unsaved"></span>"# } else { "" }),
                Tab::Term { sid, fp, .. } => {
                    let s = self.sess(fp.unwrap_or(*sid));
                    match &s.cc {
                        Some(_) => (CCICO.to_string(), esc(&self.cc_title(s.id)), if !on && !s.blocks.is_empty() { r#"<span class="run" title="Activity"></span>"# } else { "" }),
                        // The real Claude Code running in the pane: the mock-up's Claude tab look.
                        None if self.busy(s.id) && s.blocks.last().map(|b| b.cmd.split_whitespace().next() == Some("claude")).unwrap_or(false) => {
                            (CCICO.to_string(), "Claude Code".to_string(), if !on { r#"<span class="run" title="Activity"></span>"# } else { "" })
                        }
                        // A shell without integration (PowerShell, cmd): its folder is unknown, its name is not.
                        None if s.term.as_ref().map(|t| t.raw).unwrap_or(false) => (crate::icons::profico(&s.profile, 16), esc(&self.cfg.s(&format!("{}Name", s.profile))), ""),
                        None => (TABICO.to_string(), esc(&fsys::show(&s.cwd)), if !on && !s.blocks.is_empty() { r#"<span class="run" title="Activity"></span>"# } else { "" }),
                    }
                }
            };
            h += &format!(
                r#"<div class="tab{}" data-i="{i}" role="tab" aria-selected="{on}"><span class="sep"></span>{ico}<span class="t">{title}</span>{dot}<button class="x" data-x="{i}" title="Close tab (Ctrl+Shift+W)"><svg width="10" height="10"><path d="M1 1l8 8M9 1L1 9" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/></svg></button></div>"#,
                if on { " on" } else { "" }
            );
        }
        dom::set_html(&id("tabs"), &h);
        self.save_tabs();
        // Ctrl+Tab's most-recently-used order.
        if let Some(k) = self.tab_key(self.cur) {
            self.mru.retain(|x| *x != k);
            self.mru.insert(0, k);
        }
        let _ = dom::root().class_list().toggle_with_force("onetab", self.tabs.len() == 1 && !self.cfg.b("alwaysTabs"));
    }
    /// A tab's identity across reorders: its session id (0 for Settings).
    pub fn tab_key(&self, i: usize) -> Option<u32> {
        match self.tabs.get(i)? {
            Tab::Term { sid, .. } => Some(*sid),
            Tab::Set { .. } => Some(0),
        }
    }
    /// Ctrl+Tab / Ctrl+Shift+Tab: tab order, or most recently used first (settings' tab switcher).
    pub fn switch_tab(&mut self, back: bool) {
        let n = self.tabs.len();
        if n < 2 {
            return;
        }
        let next = if self.cfg.s("tabSwitcher") == "mru" {
            let keys: Vec<Option<u32>> = (0..n).map(|i| self.tab_key(i)).collect();
            let order: Vec<usize> = self.mru.iter().filter_map(|k| keys.iter().position(|x| *x == Some(*k))).collect();
            let pos = if back { order.len().saturating_sub(1) } else { 1 };
            order.get(pos).copied().unwrap_or((self.cur + 1) % n)
        } else if back {
            (self.cur + n - 1) % n
        } else {
            (self.cur + 1) % n
        };
        self.cur = next;
        self.render_all();
        self.focus_kb();
    }

    pub fn char_w(&mut self) -> f64 {
        if self.cw_cache != 0.0 {
            return self.cw_cache;
        }
        let term = id("term");
        let sp: HtmlElement = dom::doc().create_element("span").unwrap().unchecked_into();
        sp.style().set_css_text("position:absolute;visibility:hidden;white-space:pre");
        sp.set_text_content(Some(&"0".repeat(100)));
        term.append_child(&sp).unwrap();
        let w = sp.get_bounding_client_rect().width() / 100.0;
        self.cw_cache = if w == 0.0 { 8.4 } else { w };
        sp.remove();
        self.cw_cache
    }

    pub fn render_status(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let upd = match &self.update {
            Some(v) => format!(r#"<button id="updnow" class="upd" title="Installs Termindows {v} and restarts">Restart to update to {v}</button>"#, v = esc(v)),
            None => String::new(),
        };
        let tail = format!(
            r#"{upd}<span class="tsw" role="radiogroup" aria-label="Theme">{}</span><button id="setopen" title="Settings (Ctrl+,)" aria-label="Settings">{}</button><button id="palopen">Palette <kbd>Ctrl+Shift+P</kbd></button>"#,
            ["system", "light", "dark"].iter().map(|k| format!(r#"<button role="radio" aria-checked="{}" data-t="{k}" title="{} theme">{}</button>"#, self.mode == *k, tlbl(k), tico(k))).collect::<String>(),
            gear()
        );
        let status = id("status");
        if self.is_set() {
            let d = self.is_dirty();
            dom::set_html(
                &status,
                &format!(
                    r#"<span>{} Settings</span><span class="hide-m">{}</span>{}<span class="sp"></span>{tail}"#,
                    gear(),
                    esc(self.real.as_ref().map(|r| r.settings_path.as_str()).filter(|p| !p.is_empty()).unwrap_or("%LOCALAPPDATA%\\Termindows\\settings.json")),
                    if d { r#"<span style="color:var(--peach)">● unsaved</span>"# } else { "" }
                ),
            );
            return;
        }
        let term = id("term");
        let cw = self.char_w();
        let cols = ((term.client_width() as f64 - 32.0) / cw).floor();
        let rows = ((term.client_height() as f64 - 8.0) / if self.cfg.n("fontSize") >= 16.0 { 24.0 } else { 20.0 }).floor();
        let sid = self.cur_sid().unwrap();
        let s = self.sess(sid);
        let u = s.untracked.len() + s.modified.len();
        let pane = if self.has_tree() {
            let ls = self.tab_leaves(self.cur);
            format!(r#"<span class="hide-m">Pane {} of {}</span>"#, ls.iter().position(|x| *x == sid).map(|i| i as i64 + 1).unwrap_or(0), ls.len())
        } else {
            String::new()
        };
        let html = format!(
            r#"{}{pane}{}<span class="hide-m">{}</span><span class="sp"></span><span class="hide-m">UTF-8</span>{}<span class="hide-m">{}×{}</span>{tail}"#,
            if s.cc.is_some() {
                r#"<span><i class="dot" style="background:var(--claude)"></i>claude</span>"#.to_string()
            } else if let Some(r) = &self.real {
                format!(r#"<span><i class="dot"></i>{}</span>"#, esc(s.shell_name.as_deref().unwrap_or(&r.shell)))
            } else if !crate::MOCKUP {
                r#"<span><i class="dot"></i>no shell</span>"#.to_string()
            } else {
                r#"<span><i class="dot"></i>zsh 5.9</span>"#.to_string()
            },
            if let (Some(_), Some(b)) = (&self.real, &s.branch) {
                format!("<span>{BR} {}</span>", esc(b))
            } else if crate::MOCKUP && self.real.is_none() && fsys::in_repo(&s.cwd) {
                format!("<span>{BR} main{}</span>", if u > 0 { format!(" · {u} changed") } else { String::new() })
            } else {
                String::new()
            },
            esc(&match (&self.real, &s.rcwd) {
                (Some(_), Some(p)) => p.clone(),
                (Some(_), None) => String::new(),
                _ if !crate::MOCKUP => String::new(),
                _ => fsys::win_path(&s.cwd),
            }),
            // A file's line endings mean nothing for a terminal: the mock-up's label, web demo only.
            if self.real.is_some() || !crate::MOCKUP { "" } else { r#"<span class="hide-m">LF</span>"# },
            num(cols),
            num(rows)
        );
        dom::set_html(&status, &html);
    }

    // ── theme ──
    pub fn eff(&self) -> String {
        if self.mode != "system" {
            return self.mode.clone();
        }
        match dom::attr(&dom::root(), "data-theme").as_deref() {
            Some("light") => "light".into(),
            Some("dark") => "dark".into(),
            _ => if dom::media_matches("(prefers-color-scheme: light)") { "light".into() } else { "dark".into() },
        }
    }
    pub fn apply_theme(&mut self, anim: bool) {
        let t = self.eff();
        let root = dom::root();
        if dom::attr(&root, "data-tt").as_deref() == Some(t.as_str()) {
            self.render_status();
            return;
        }
        if anim {
            root.class_list().add_1("theming").unwrap();
            if let Some(h) = self.theme_timer.take() {
                dom::clear_timeout(h);
            }
            self.theme_timer = Some(dom::set_timeout(250.0, || {
                dom::root().class_list().remove_1("theming").unwrap();
            }));
        }
        root.set_attribute("data-tt", &t).unwrap();
        self.render_status();
    }
    pub fn set_theme(&mut self, m: &str) {
        self.mode = m.to_string();
        self.cfg.set("theme", Val::S(m.into()));
        self.cfg.save();
        if let Some(d) = self.draft.as_mut() {
            d.set("theme", Val::S(m.into()));
        }
        dom::storage_set("termindows-theme", m);
        self.apply_theme(true);
    }
    pub fn apply_cfg(&mut self) {
        let root = dom::root();
        let cl = root.class_list();
        let _ = cl.toggle_with_force("nostatus", !self.cfg.b("statusBar"));
        let _ = cl.toggle_with_force("noanim", !self.cfg.b("anim"));
        root.set_attribute("data-tabw", &self.cfg.s("tabWidth")).unwrap();
        root.set_attribute("data-cursor", &self.cfg.s("cursor")).unwrap();
        let st = root.style();
        let fsz = self.cfg.n("fontSize");
        st.set_property("--fs", &format!("{}px", num(fsz))).unwrap();
        st.set_property("--row", &format!("{}px", if fsz >= 16.0 { 24 } else { 20 })).unwrap();
        st.set_property("--mono", &format!("\"{}\",\"Cascadia Code\",Consolas,ui-monospace,monospace", self.cfg.s("font"))).unwrap();
        self.cw_cache = 0.0;
        let th = self.cfg.s("theme");
        if th != self.mode {
            self.set_theme(&th);
        }
    }

    pub fn focus_kb(&self) {
        if !dom::hidden(&id("ob")) || !dom::hidden(&id("pastew")) {
            return;
        }
        if !self.tabs.is_empty() && !self.is_set() {
            dom::focus_no_scroll(&id("kb"));
        }
    }

    // ── toasts and copy ──
    pub fn toast(&mut self, m: &str) {
        let t = id("toast");
        dom::set_html(&t, &format!("{CHECK}{}", esc(m)));
        dom::set_hidden(&t, false);
        if let Some(h) = self.toast_t.take() {
            dom::clear_timeout(h);
        }
        self.toast_t = Some(dom::set_timeout(1800.0, || dom::set_hidden(&id("toast"), true)));
    }
    /// Paste: in the desktop app the system clipboard (the host reads it and answers `clip`);
    /// in the browser, what was copied in the page.
    pub fn paste_clipboard(&mut self) {
        if dom::is_app() {
            crate::host::send_pub(serde_json::json!({ "t": "clip-read" }));
        } else {
            let c = self.clip.clone();
            self.paste_text(&c);
        }
    }
    pub fn copy_text(&mut self, t: &str, label: Option<&str>) {
        if t.is_empty() {
            return;
        }
        self.clip = t.to_string();
        // "Text and HTML": a copy of the selection keeps its colors where HTML is pasted.
        if self.cfg.s("copyFormat") != "text" && dom::selection_text() == t {
            dom::clipboard_write_html(t);
        } else {
            dom::clipboard_write(t);
        }
        let n = t.split('\n').count();
        let m = match label {
            Some(l) => l.to_string(),
            None => if n > 1 { format!("Copied {n} lines") } else { "Copied".into() },
        };
        self.toast(&m);
    }
}

pub fn tick() {
    let d = dom::date_at(dom::now());
    dom::set_html(&id("clock"), &format!("{}<br>{}", dom::hhmm(&d), dom::date_short(&d)));
}
