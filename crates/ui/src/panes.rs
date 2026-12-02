//! Split panes and tab lifecycle.

use crate::app::*;
use crate::dom::{self, id};
use crate::shell::Meta;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

fn layout(n: &mut PNode, f: u32, sid: &mut u32) -> String {
    match n {
        PNode::Leaf(s) => format!(r#"<div class="slot{}" data-slot="{s}"></div>"#, if *s == f { " on" } else { "" }),
        PNode::Split { id, d, r, a, b } => {
            if *id == 0 {
                *sid += 1;
                *id = *sid;
            }
            let (nid, dd, rr) = (*id, *d, *r);
            let la = layout(a, f, sid);
            let lb = layout(b, f, sid);
            format!(
                r#"<div class="split {dd}" data-node="{nid}" style="--a:{}fr;--b:{}fr">{la}<div class="pdiv" data-div="{nid}" role="separator" aria-orientation="{}"></div>{lb}</div>"#,
                crate::util::num(rr),
                crate::util::num(1.0 - rr),
                if dd == 'v' { "vertical" } else { "horizontal" }
            )
        }
    }
}
fn find_node(n: &mut PNode, nid: u32) -> Option<&mut PNode> {
    match n {
        PNode::Leaf(_) => None,
        PNode::Split { id, .. } if *id == nid => Some(n),
        PNode::Split { a, b, .. } => {
            if let Some(x) = find_node(a, nid) {
                return Some(x);
            }
            find_node(b, nid)
        }
    }
}
fn replace_leaf(n: PNode, p: u32, with: &mut Option<PNode>) -> PNode {
    match n {
        PNode::Leaf(s) if s == p => with.take().unwrap_or(PNode::Leaf(s)),
        PNode::Leaf(s) => PNode::Leaf(s),
        PNode::Split { id, d, r, a, b } => {
            let a = replace_leaf(*a, p, with);
            let b = replace_leaf(*b, p, with);
            PNode::Split { id, d, r, a: Box::new(a), b: Box::new(b) }
        }
    }
}
/// `rm(x)`: drops leaf `p`, promoting its sibling.
fn remove_leaf(n: PNode, p: u32) -> PNode {
    match n {
        PNode::Leaf(s) => PNode::Leaf(s),
        PNode::Split { id, d, r, a, b } => {
            if matches!(*a, PNode::Leaf(s) if s == p) {
                return *b;
            }
            if matches!(*b, PNode::Leaf(s) if s == p) {
                return *a;
            }
            PNode::Split { id, d, r, a: Box::new(remove_leaf(*a, p)), b: Box::new(remove_leaf(*b, p)) }
        }
    }
}

impl App {
    pub fn static_inner(&self, sid: u32) -> String {
        let s = self.sess(sid);
        if s.cc.is_some() {
            return format!(r#"<div class="ccv">{}</div>"#, self.cc_html(sid));
        }
        if self.screen_mode(sid) {
            return self.screen_html(sid);
        }
        let body = format!("{}<span class=\"cur end\"></span>", self.hl(&s.buf));
        format!(
            r#"<div>{}{}</div>{}"#,
            s.motd,
            s.blocks.iter().map(App::block_html).collect::<String>(),
            if self.busy(sid) { String::new() } else { format!(r#"<div class="blk live">{}</div>"#, self.prompt_for(sid, &body, &Meta { code: s.last, dur: 0, t: dom::now() })) }
        )
    }
    pub fn paint_static(&self, sid: u32) {
        if let Some(el) = dom::q_in(&id("panes"), &format!(r#"[data-pane="{sid}"]"#)) {
            dom::set_html(&el, &self.static_inner(sid));
            el.set_scroll_top(el.scroll_height());
        }
    }
    pub fn refresh_session(&mut self, sid: u32) {
        if self.cur_sid() == Some(sid) {
            self.render_all();
        } else {
            self.paint_static(sid);
            self.render_tabs();
        }
    }

    pub fn render_panes(&mut self) {
        let panes = id("panes");
        let term = id("term");
        let f = self.cur_sid().unwrap();
        let mut sid = self.sid;
        let html = match &mut self.tabs[self.cur] {
            Tab::Term { tree: Some(t), .. } => Some((layout(t, f, &mut sid), leaves(t))),
            _ => None,
        };
        self.sid = sid;
        let Some((html, ls)) = html else {
            let first_is_term = panes.first_child().map(|c| c.is_same_node(Some(&term))).unwrap_or(false);
            if !first_is_term || panes.children().length() != 1 {
                panes.replace_children_with_node_1(&term);
            }
            return;
        };
        // Desktop app: the shell's answers redraw panes at any time; moving #term must not take the
        // keyboard away from the pane being typed in.
        let had_focus = self.real.is_some() && dom::doc().active_element().map(|e| e.id() == "kb").unwrap_or(false);
        dom::set_html(&panes, &html);
        for s in ls {
            let slot = dom::q_in(&panes, &format!(r#"[data-slot="{s}"]"#)).unwrap();
            if s == f {
                slot.append_child(&term).unwrap();
            } else {
                let d: HtmlElement = dom::doc().create_element("div").unwrap().unchecked_into();
                d.set_class_name("term pane");
                d.set_attribute("data-pane", &s.to_string()).unwrap();
                dom::set_html(&d, &self.static_inner(s));
                slot.append_child(&d).unwrap();
                d.set_scroll_top(d.scroll_height());
            }
        }
        if had_focus {
            dom::focus_no_scroll(&id("kb"));
        }
    }

    pub fn split_pane(&mut self, dir: char) {
        if self.tabs.is_empty() || self.is_set() {
            return;
        }
        let p = self.cur_sid().unwrap();
        let cwd = self.sess(p).cwd.clone();
        // Desktop app: the new pane's shell starts where the focused one is.
        self.next_term_cwd = self.sess(p).rcwd.clone();
        self.next_term_profile = Some(self.sess(p).profile.clone());
        let n = self.make_session(Some(cwd.clone()));
        if self.real.is_some() {
            let (rcwd, branch) = (self.sess(p).rcwd.clone(), self.sess(p).branch.clone());
            let s = self.sess_mut(n);
            s.cwd = cwd;
            s.rcwd = rcwd;
            s.branch = branch;
        }
        self.sess_mut(n).motd = format!(
            r#"<div class="motd">New pane · {} · <b>Alt+Arrow</b> to move between panes, <b>Ctrl+Shift+W</b> to close</div>"#,
            if dir == 'v' { "right" } else { "below" }
        );
        if let Tab::Term { sid, tree, fp } = &mut self.tabs[self.cur] {
            let t = tree.take().unwrap_or(PNode::Leaf(*sid));
            let mut with = Some(PNode::Split { id: 0, d: dir, r: 0.5, a: Box::new(PNode::Leaf(p)), b: Box::new(PNode::Leaf(n)) });
            *tree = Some(replace_leaf(t, p, &mut with));
            *fp = Some(n);
        }
        self.close_ctx();
        self.render_all();
        self.focus_kb();
    }

    pub fn close_pane(&mut self) {
        if self.tabs.is_empty() || self.is_set() || !self.has_tree() {
            let c = self.cur;
            self.close_tab(c);
            return;
        }
        let p = self.cur_sid().unwrap();
        if let Some(cc) = &self.sess(p).cc {
            if let Some(h) = cc.timer {
                dom::clear_interval(h);
            }
        }
        self.close_term(p);
        if let Tab::Term { sid, tree, fp } = &mut self.tabs[self.cur] {
            let t = remove_leaf(tree.take().unwrap(), p);
            let ls = leaves(&t);
            if p == *sid {
                *sid = ls[0];
            }
            if ls.len() < 2 {
                *tree = None;
                *fp = None;
            } else {
                *tree = Some(t);
                *fp = Some(ls[0]);
            }
        }
        self.close_ctx();
        self.render_all();
        self.focus_kb();
    }

    pub fn focus_pane(&mut self, s: u32) {
        if !self.has_tree() || self.cur_sid() == Some(s) {
            return;
        }
        if let Tab::Term { fp, .. } = &mut self.tabs[self.cur] {
            *fp = Some(s);
        }
        self.render_all();
        self.focus_kb();
    }

    pub fn move_focus(&mut self, dx: i32, dy: i32) {
        if self.tabs.is_empty() || !self.has_tree() {
            return;
        }
        let panes = id("panes");
        let Some(on) = dom::q_in(&panes, ".slot.on") else { return };
        let cr = on.get_bounding_client_rect();
        let (cx, cy) = (cr.left() + cr.width() / 2.0, cr.top() + cr.height() / 2.0);
        let mut best: Option<u32> = None;
        let mut bd = 1e9;
        for el in dom::q_all(&panes, ".slot:not(.on)") {
            let r = el.get_bounding_client_rect();
            let (vx, vy) = (r.left() + r.width() / 2.0 - cx, r.top() + r.height() / 2.0 - cy);
            let sg = |v: f64| if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 };
            if (dx != 0 && sg(vx) != dx) || (dy != 0 && sg(vy) != dy) {
                continue;
            }
            if (dx != 0 && vx.abs() < 4.0) || (dy != 0 && vy.abs() < 4.0) {
                continue;
            }
            let d = vx.abs() + vy.abs();
            if d < bd {
                bd = d;
                best = dom::data(&el, "slot").and_then(|x| x.parse().ok());
            }
        }
        if let Some(b) = best {
            self.focus_pane(b);
        }
    }

    pub fn set_split_ratio(&mut self, nid: u32, v: f64) {
        if let Tab::Term { tree: Some(t), .. } = &mut self.tabs[self.cur] {
            if let Some(PNode::Split { r, .. }) = find_node(t, nid) {
                *r = v;
            }
        }
    }
    pub fn split_dir(&mut self, nid: u32) -> char {
        if let Tab::Term { tree: Some(t), .. } = &mut self.tabs[self.cur] {
            if let Some(PNode::Split { d, .. }) = find_node(t, nid) {
                return *d;
            }
        }
        'v'
    }

    // ── tabs ──
    pub fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if matches!(self.tabs[i], Tab::Term { .. }) {
            for x in self.tab_leaves(i) {
                if let Some(h) = self.sess(x).cc.as_ref().and_then(|c| c.timer) {
                    dom::clear_interval(h);
                }
                self.close_term(x);
            }
        }
        if matches!(self.tabs[i], Tab::Set { .. }) {
            self.draft = None;
        }
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            let s = self.new_session(Some(crate::fsys::path(&["~"])));
            self.sess_mut(s).motd = App::motd();
            self.cur = 0;
        } else if self.cur >= self.tabs.len() {
            self.cur = self.tabs.len() - 1;
        } else if i < self.cur {
            self.cur -= 1;
        }
        self.render_all();
        self.focus_kb();
    }
    pub fn add_tab(&mut self) {
        let s = self.new_session(Some(crate::fsys::path(&["~"])));
        self.sess_mut(s).motd = App::motd();
        self.cur = self.tabs.len() - 1;
        self.render_all();
        self.focus_kb();
    }
    pub fn reopen_window(&mut self) {
        if dom::is_app() {
            dom::ipc("close");
            return;
        }
        self.tabs.clear();
        self.draft = None;
        let s = self.new_session(Some(crate::fsys::path(&["~"])));
        self.sess_mut(s).motd = App::motd();
        self.cur = 0;
        self.render_all();
        self.focus_kb();
    }
    pub fn close_window(&mut self) {
        let n = self.tabs.len();
        if n > 1 && self.cfg.b("confirmClose") {
            id("dlgtxt").set_text_content(Some(&format!(
                "You are about to close {n} tabs.{}",
                if self.is_dirty() { " Unsaved settings changes will be lost." } else { "" }
            )));
            dom::set_hidden(&id("dlgw"), false);
            dom::focus(&id("dlgok"));
            return;
        }
        self.reopen_window();
    }
    pub fn run_cmd(&mut self, c: &str) {
        if self.is_set() {
            match self.tabs.iter().position(|t| matches!(t, Tab::Term { .. })) {
                None => {
                    let s = self.new_session(Some(crate::fsys::path(&["~"])));
                    self.sess_mut(s).motd = App::motd();
                    self.cur = self.tabs.len() - 1;
                }
                Some(i) => self.cur = i,
            }
        }
        self.submit(Some(c.to_string()));
        self.focus_kb();
    }
    pub fn open_profile(&mut self, k: &str) {
        if self.real.is_some() || !crate::MOCKUP {
            // A tab running the profile's own command in its folder.
            self.next_term_profile = Some(k.to_string());
            self.new_session(None);
            self.cur = self.tabs.len() - 1;
            self.close_menu();
            self.render_all();
            self.focus_kb();
            return;
        }
        // Web demo (no shell behind it): every profile is the simulated zsh.
        let s = self.new_session(Some(crate::fsys::path(&["~"])));
        self.sess_mut(s).motd = if k == "zsh" {
            App::motd()
        } else {
            format!(
                r#"<div class="motd"><b>{}</b> · {}<br>Mock-up: only zsh is simulated, so this tab runs zsh.</div>"#,
                crate::util::esc(&self.cfg.s(&format!("{k}Name"))),
                crate::util::esc(&self.cfg.s(&format!("{k}Cmd")))
            )
        };
        self.cur = self.tabs.len() - 1;
        self.close_menu();
        self.render_all();
        self.focus_kb();
    }
}
