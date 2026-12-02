//! Clipboard: copy, paste with multi-line / large / risky warnings, and the right-click menu.

use crate::app::*;
use crate::cfg::Val;
use crate::dom::{self, id};
use crate::icons::*;
use crate::util::*;
use regex::Regex;
use std::sync::OnceLock;
use wasm_bindgen::JsCast;

fn risks() -> &'static Vec<(Regex, &'static str)> {
    static R: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    R.get_or_init(|| {
        // JS `\b`/`\s` are ASCII here; `(?i)` mirrors the `i` flag.
        let ws = r"[ \t\n\r\f\v]";
        vec![
            (Regex::new(&format!(r"(?i)\brm{ws}+-[a-z]*(rf|fr)[a-z]*\b|\brm{ws}+-[a-z]*r[a-z]*{ws}+-[a-z]*f")).unwrap(), "Deletes files recursively without asking"),
            (Regex::new(&format!(r"(?i)\b(curl|wget|iwr|invoke-webrequest)\b[^|]*\|{ws}*(sh|bash|zsh|iex|invoke-expression)\b")).unwrap(), "Runs a script downloaded from the internet"),
            (Regex::new(r"(?i)\bremove-item\b.*-recurse").unwrap(), "Deletes files recursively"),
            (Regex::new(&format!(r"(?i)\bsudo\b|\bstart-process\b.*-verb{ws}+runas")).unwrap(), "Runs with administrator rights"),
            (Regex::new(&format!(r"\bgit{ws}+push\b.*{ws}(--force|-f)\b")).unwrap(), "Overwrites the remote branch"),
            (Regex::new(r"(?i)\b(format|diskpart|mkfs)\b").unwrap(), "Can erase a whole disk"),
            (Regex::new(r"[\x{200B}-\x{200F}\x{202A}-\x{202E}\x{2066}-\x{2069}]").unwrap(), "Contains invisible characters"),
        ]
    })
}
fn is_invisible(c: char) -> bool {
    matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069)
}

impl App {
    pub fn paste_text(&mut self, t: &str) {
        if t.is_empty() || self.is_set() {
            return;
        }
        // t.replace(/\r\n?/g,'\n').replace(/\n+$/,'').split('\n')
        let norm = t.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<String> = norm.trim_end_matches('\n').split('\n').map(str::to_string).collect();
        let rk: Vec<&str> = lines.iter().map(|l| risks().iter().find(|(re, _)| re.is_match(l)).map(|(_, m)| *m).unwrap_or("")).collect();
        let multi = lines.len() > 1;
        let large = t.encode_utf16().count() > 5120;
        let risky = rk.iter().any(|r| !r.is_empty());
        if (multi && self.cfg.b("warnMultiPaste")) || (large && self.cfg.b("warnLargePaste")) || (risky && self.cfg.b("warnRiskyPaste")) {
            let n = rk.iter().filter(|r| !r.is_empty()).count();
            let cc = self.sess(self.cur_sid().unwrap()).cc.is_some();
            id("pastet").set_text_content(Some(&if multi { format!("Paste {} lines?", lines.len()) } else { "Paste this command?".into() }));
            let lead = format!(
                "{}{}",
                if multi && !cc { "In zsh, each line runs as its own command as soon as it arrives. " } else if multi { "Claude Code receives this as one message. " } else { "" },
                if risky { format!("Termindows flagged {n} line{} that could change or delete things on this PC.", if n > 1 { "s" } else { "" }) } else if large { "This is more than 5 KiB of text.".into() } else { "Check it before it runs.".into() }
            );
            id("pastel").set_text_content(Some(&lead));
            let pv: String = lines
                .iter()
                .take(200)
                .enumerate()
                .map(|(i, l)| {
                    let shown: String = l.chars().map(|c| if is_invisible(c) { '⍰' } else { c }).collect();
                    let shown = if shown.is_empty() { " ".to_string() } else { esc(&shown) };
                    format!(
                        r#"<div class="ln{}"><span class="n">{}</span><span>{shown}</span></div>{}"#,
                        if rk[i].is_empty() { "" } else { " risk" },
                        i + 1,
                        if rk[i].is_empty() { String::new() } else { format!(r#"<div class="why"><span>⚠</span><span>{}</span></div>"#, esc(rk[i])) }
                    )
                })
                .collect();
            dom::set_html(&id("pastepv"), &pv);
            let ck = id("pastechk");
            ck.set_attribute("aria-checked", "false").unwrap();
            if let Some(sp) = dom::q_in(&ck, "span") {
                sp.set_text_content(Some(if risky { "Don’t flag risky commands again" } else if multi { "Don’t warn me about multi-line pastes again" } else { "Don’t warn me about large pastes again" }));
            }
            ck.set_attribute("data-k", if risky { "warnRiskyPaste" } else if multi { "warnMultiPaste" } else { "warnLargePaste" }).unwrap();
            self.pending = Some(lines);
            dom::set_hidden(&id("pastew"), false);
            dom::focus(&id("pasteno"));
            return;
        }
        self.do_paste(lines);
    }

    pub fn do_paste(&mut self, lines: Vec<String>) {
        let s = self.cur_sid().unwrap();
        if self.sess(s).cc.is_some() {
            let ins = if lines.len() > 1 { format!("[Pasted text +{} lines]", lines.len()) } else { lines[0].clone() };
            let c = self.cc_mut(s);
            c.buf = format!("{}{}{}", cslice(&c.buf, 0, c.pos), ins, cfrom(&c.buf, c.pos));
            c.pos += clen(&ins);
            self.render_cc();
            self.focus_kb();
            return;
        }
        if lines.len() == 1 {
            self.insert_at(s, &lines[0]);
            self.render_live();
            self.focus_kb();
            return;
        }
        paste_next(self, s, lines, 0);
    }

    pub fn paste_ok(&mut self) {
        dom::set_hidden(&id("pastew"), true);
        let ck = id("pastechk");
        if dom::attr(&ck, "aria-checked").as_deref() == Some("true") {
            let k = dom::data(&ck, "k").unwrap_or_default();
            self.cfg.set(&k, Val::B(false));
            self.cfg.save();
            if let Some(d) = self.draft.as_mut() {
                d.set(&k, Val::B(false));
            }
        }
        if let Some(p) = self.pending.take() {
            self.do_paste(p);
        }
    }
    pub fn paste_cancel(&mut self) {
        dom::set_hidden(&id("pastew"), true);
        self.pending = None;
        self.focus_kb();
    }

    // ── context menu ──
    pub fn open_ctx(&mut self, x: f64, y: f64, target: Option<web_sys::Element>) {
        let sel = dom::selection_text();
        let blk = target.as_ref().and_then(|t| t.closest(".blk[data-c]").ok().flatten());
        let s = self.cur_sid().unwrap();
        let n = self.tab_leaves(self.cur).len();
        let cmd = blk.as_ref().and_then(|b| dom::data(b, "c")).unwrap_or_default();
        let out = blk
            .as_ref()
            .and_then(|b| b.query_selector(".out").ok().flatten())
            .map(|o| o.unchecked_into::<web_sys::HtmlElement>().inner_text())
            .unwrap_or_default();
        let it = |k: &str, ic: &str, l: &str, kb: &str, dis: bool| {
            format!(
                r#"<button data-c="{k}"{}>{}<span>{l}</span>{}</button>"#,
                if dis { " disabled" } else { "" },
                i(mi(ic), 16).replacen("<svg", r#"<svg class="mi""#, 1),
                if kb.is_empty() { String::new() } else { format!(r#"<span class="kb">{kb}</span>"#) }
            )
        };
        let cc = self.sess(s).cc.is_some();
        let mut h = String::new();
        if blk.is_some() && !cc {
            h += &it("ccmd", "term", "Copy command", "", trim(&cmd).is_empty());
            h += &it("cout", "copy", "Copy output", "", trim(&out).is_empty());
            h += &it("rerun", "rerun", "Rerun command", "", trim(&cmd).is_empty());
            h += "<hr>";
        }
        h += &it("copy", "copy", "Copy", "Ctrl+Shift+C", sel.is_empty());
        h += &it("paste", "paste", "Paste", "Ctrl+Shift+V", false);
        h += &it("all", "all", "Select all", "Ctrl+Shift+A", false);
        h += "<hr>";
        h += &it("right", "right", "Split pane right", "Alt+Shift+=", false);
        h += &it("down", "down", "Split pane down", "Alt+Shift+-", false);
        if n > 1 {
            h += &it("closep", "close", "Close pane", "Ctrl+Shift+W", false);
        }
        h += "<hr>";
        if !cc {
            h += &it("clear", "clear", "Clear terminal", "Ctrl+L", false);
        }
        h += &it("settings", "gear", "Settings", "Ctrl+,", false);
        self.ctx = Some(CtxData { sel, cmd, out });
        let ctx = id("ctx");
        dom::set_html(&ctx, &h);
        dom::set_hidden(&ctx, false);
        let w = id("win").get_bounding_client_rect();
        let (mw, mh) = (ctx.offset_width() as f64, ctx.offset_height() as f64);
        let st = ctx.style();
        st.set_property("left", &format!("{}px", num((x - w.left()).min(w.width() - mw - 4.0).max(4.0)))).unwrap();
        st.set_property("top", &format!("{}px", num((y - w.top()).min(w.height() - mh - 4.0).max(4.0)))).unwrap();
        if let Some(b) = dom::q_in(&ctx, "button:not(:disabled)") {
            dom::focus_no_scroll(&b);
        }
    }
    pub fn close_ctx(&mut self) {
        dom::set_hidden(&id("ctx"), true);
    }
    pub fn ctx_action(&mut self, c: &str) {
        let Some(d) = self.ctx.take() else { return };
        self.close_ctx();
        match c {
            "ccmd" => self.copy_text(&d.cmd, Some("Copied command")),
            "cout" => self.copy_text(&d.out, Some("Copied output")),
            "rerun" => {
                self.submit(Some(d.cmd.clone()));
                self.focus_kb();
            }
            "copy" => self.copy_text(&d.sel, None),
            "paste" => {
                let c = self.clip.clone();
                self.paste_text(&c);
            }
            "all" => select_all(self),
            "right" => self.split_pane('v'),
            "down" => self.split_pane('h'),
            "closep" => self.close_pane(),
            "clear" => {
                let s = self.sm();
                s.blocks.clear();
                s.motd.clear();
                self.render_all();
                self.focus_kb();
            }
            "settings" => self.open_settings(None),
            _ => {}
        }
        self.ctx = Some(d);
    }
}

/// Sends one pasted line to zsh, then schedules the next one 350 ms later.
fn paste_next(a: &mut App, s: u32, lines: Vec<String>, i: usize) {
    if a.cur_sid() != Some(s) || i >= lines.len() {
        a.focus_kb();
        return;
    }
    {
        let sess = a.sess_mut(s);
        sess.buf = format!("{}{}", if i == 0 { sess.buf.clone() } else { String::new() }, lines[i]);
        sess.pos = clen(&sess.buf);
    }
    a.submit(None);
    if i + 1 < lines.len() {
        dom::set_timeout(350.0, move || with(|a| paste_next(a, s, lines, i + 1)));
    } else {
        a.focus_kb();
    }
}

pub fn select_all(a: &App) {
    let target = if a.cur_sid().map(|s| a.sess(s).cc.is_some()).unwrap_or(false) { id("ccv") } else { id("out") };
    let r = dom::doc().create_range().unwrap();
    r.select_node_contents(&target).unwrap();
    if let Some(g) = dom::win().get_selection().ok().flatten() {
        let _ = g.remove_all_ranges();
        let _ = g.add_range(&r);
    }
}
