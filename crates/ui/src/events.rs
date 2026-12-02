//! DOM event wiring. Each listener borrows the app once; none of them nest.

use crate::app::*;
use crate::cfg::Val;
use crate::dom::{self, closest, id, listen, listen_capture};
use crate::palette::toggle_max;
use crate::shell::Meta;
use crate::util::*;
use std::cell::RefCell;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{ClipboardEvent, Event, HtmlElement, KeyboardEvent, MouseEvent, PointerEvent};

thread_local! {
    /// Divider drag in progress: (divider, split element, split id, stacked).
    static DRAG: RefCell<Option<(HtmlElement, HtmlElement, u32, bool)>> = const { RefCell::new(None) };
}

fn ob_open() -> bool {
    !dom::hidden(&id("ob"))
}

/// zsh line editing (the `kb` keydown handler of the reference).
fn zsh_key(a: &mut App, e: &KeyboardEvent) {
    let Some(sid) = a.cur_sid() else { return };
    let k = e.key();
    if a.sess(sid).cc.is_some() {
        if a.cc_key(&k, e.ctrl_key(), e.shift_key()) {
            e.prevent_default();
        }
        return;
    }
    if e.ctrl_key() && e.shift_key() {
        return;
    }
    // Ctrl+Tab switches tabs (window handler): not a completion, not a key for the program.
    if e.ctrl_key() && k == "Tab" {
        return;
    }
    if a.raw_keys(sid) {
        // A program is running: keys go to the terminal. Plain characters arrive via `input`.
        let printable = k.chars().count() == 1 && !e.ctrl_key() && !e.alt_key() && !e.meta_key();
        if printable || matches!(k.as_str(), "Shift" | "Control" | "Alt" | "Meta" | "CapsLock" | "Dead" | "Process" | "Unidentified") {
            return;
        }
        if e.ctrl_key() && (k == "c" || k == "C") && !dom::selection_text().is_empty() {
            return;
        }
        if e.ctrl_key() && (k == "v" || k == "V") {
            return;
        }
        if a.term_key(sid, &k, e.ctrl_key(), e.alt_key(), e.shift_key()) {
            e.prevent_default();
        }
        return;
    }
    if k == "Tab" {
        e.prevent_default();
        let s = a.sess_mut(sid);
        if let Some(c) = s.comp.as_mut() {
            c.i = (c.i + 1) % c.full.len() as i32;
            let nb = format!("{}{}", c.base, c.full[c.i as usize]);
            let tail = c.tail.clone();
            s.pos = clen(&nb);
            s.buf = nb + &tail;
        } else {
            a.complete(sid);
        }
        a.render_live();
        return;
    }
    if a.sess(sid).comp.is_some() && k != "Shift" {
        a.sess_mut(sid).comp = None;
        if k == "Escape" {
            a.render_live();
            return;
        }
    }
    if k == "Enter" {
        e.prevent_default();
        a.submit(None);
        return;
    }
    let kl = k.to_lowercase();
    if e.ctrl_key() && kl == "l" {
        e.prevent_default();
        let s = a.sess_mut(sid);
        s.blocks.clear();
        s.motd.clear();
        a.render_all();
        return;
    }
    if e.ctrl_key() && kl == "c" && dom::selection_text().is_empty() {
        e.prevent_default();
        let buf = a.sess(sid).buf.clone();
        let body = format!("{}<span class=\"m\">^C</span>", a.hl(&buf));
        let prompt = a.prompt_for(sid, &body, &Meta { code: 130, dur: 0, t: dom::now() });
        let s = a.sess_mut(sid);
        s.blocks.push(Block { cmd: buf, code: 130, prompt, out: String::new(), ..Default::default() });
        s.buf.clear();
        s.pos = 0;
        s.last = 130;
        a.render_all();
        return;
    }
    if k == "ArrowUp" || k == "ArrowDown" {
        e.prevent_default();
        let up = k == "ArrowUp";
        let s = a.sess_mut(sid);
        if s.hi == -1 {
            if !up {
                return;
            }
            s.draft = s.buf.clone();
            s.hi = s.hist.len() as i32;
        }
        s.hi += if up { -1 } else { 1 };
        if s.hi < 0 {
            s.hi = 0;
        }
        if s.hi >= s.hist.len() as i32 {
            s.hi = -1;
            s.buf = s.draft.clone();
        } else {
            s.buf = s.hist[s.hi as usize].clone();
        }
        s.pos = clen(&s.buf);
        a.render_live();
        return;
    }
    let len = clen(&a.sess(sid).buf);
    let pos = a.sess(sid).pos;
    if k == "ArrowRight" && pos == len {
        let g = a.suggestion(sid);
        if !g.is_empty() {
            e.prevent_default();
            let s = a.sess_mut(sid);
            s.buf += &g;
            s.pos = clen(&s.buf);
            a.render_live();
        }
        return;
    }
    let mv = match k.as_str() {
        "ArrowRight" => Some((pos + 1).min(len)),
        "ArrowLeft" => Some(pos.saturating_sub(1)),
        "Home" => Some(0),
        "End" => Some(len),
        _ => None,
    };
    if let Some(p) = mv {
        e.prevent_default();
        a.sess_mut(sid).pos = p;
        a.render_live();
        return;
    }
    if e.ctrl_key() && (k == "a" || k == "e") {
        e.prevent_default();
        a.sess_mut(sid).pos = if k == "a" { 0 } else { len };
        a.render_live();
        return;
    }
    if k == "Backspace" {
        e.prevent_default();
        let s = a.sess_mut(sid);
        if s.pos > 0 {
            s.buf = format!("{}{}", cslice(&s.buf, 0, s.pos - 1), cfrom(&s.buf, s.pos));
            s.pos -= 1;
        }
        a.render_live();
        return;
    }
    if k == "Delete" {
        e.prevent_default();
        let s = a.sess_mut(sid);
        s.buf = format!("{}{}", cslice(&s.buf, 0, s.pos), cfrom(&s.buf, s.pos + 1));
        a.render_live();
    }
}

pub fn wire() {
    let kb = id("kb");
    listen(&kb, "keydown", |e: KeyboardEvent| with(|a| if !a.is_set() { zsh_key(a, &e) }));
    listen(&kb, "input", |_: Event| {
        let kb: web_sys::HtmlTextAreaElement = id("kb").unchecked_into();
        let v = kb.value();
        kb.set_value("");
        if v.is_empty() {
            return;
        }
        with(|a| {
            let Some(sid) = a.cur_sid() else { return };
            if a.sess(sid).cc.is_some() {
                a.cc_input(&v);
                return;
            }
            if a.raw_keys(sid) {
                a.term_text(sid, &v, false);
                return;
            }
            let t = v.replace("\r\n", "").replace('\n', "");
            a.insert_at(sid, &t);
            a.sess_mut(sid).comp = None;
            if v.contains('\n') {
                a.submit(None);
            } else {
                a.render_live();
            }
        })
    });
    listen(&id("term"), "mouseup", |e: MouseEvent| {
        let sel = dom::selection_text();
        let t = e.target();
        with(|a| {
            if !sel.is_empty() && a.cfg.b("copyOnSelect") {
                a.copy_text(&sel, None);
            }
            if closest(&t, ".acts").is_none() && sel.is_empty() {
                a.focus_kb();
            }
        })
    });
    // Double-click selects a word as settings' word delimiters define it.
    listen(&id("term"), "dblclick", |e: MouseEvent| {
        let (x, y) = dom::client_xy(&e);
        with(|a| {
            if a.is_set() {
                return;
            }
            let delims = a.cfg.s("wordDelims");
            if dom::select_word_at(x, y, &delims) {
                let sel = dom::selection_text();
                if !sel.is_empty() && a.cfg.b("copyOnSelect") {
                    a.copy_text(&sel, None);
                }
            }
        })
    });
    listen(&kb, "focus", |_: Event| {
        let _ = id("term").class_list().add_1("focus");
    });
    listen(&kb, "blur", |_: Event| {
        let _ = id("term").class_list().remove_1("focus");
    });
    listen(&id("out"), "click", |e: MouseEvent| {
        let Some(b) = closest(&e.target(), "[data-a]") else { return };
        let cmd = b.closest(".blk").ok().flatten().and_then(|x| dom::data(&x, "c")).unwrap_or_default();
        if dom::data(&b, "a").as_deref() == Some("rerun") {
            with(|a| {
                a.submit(Some(cmd));
                a.focus_kb();
            });
            return;
        }
        let t = b.inner_html();
        let b2 = b.clone();
        let done = move || {
            dom::set_html(&b2, "✓ Copied");
            let b3 = b2.clone();
            dom::set_timeout(1200.0, move || dom::set_html(&b3, &t));
        };
        with(|a| a.clip = cmd.clone());
        dom::clipboard_write_then(&cmd, done);
    });

    listen(&id("status"), "click", |e: MouseEvent| {
        let t = e.target();
        with(|a| {
            if closest(&t, "#palopen").is_some() {
                a.open_pal();
            }
            if closest(&t, "#updnow").is_some() {
                dom::ipc("update");
            }
            if closest(&t, "#setopen").is_some() {
                a.open_settings(None);
            }
            if let Some(x) = closest(&t, "[data-t]") {
                a.set_theme(&dom::data(&x, "t").unwrap());
                a.focus_kb();
            }
        })
    });
    listen(&id("tabs"), "click", |e: MouseEvent| {
        let t = e.target();
        with(|a| {
            if let Some(x) = closest(&t, "[data-x]") {
                let i: usize = dom::data(&x, "x").unwrap().parse().unwrap();
                a.close_tab(i);
                return;
            }
            if let Some(tab) = closest(&t, ".tab") {
                a.cur = dom::data(&tab, "i").unwrap().parse().unwrap();
                a.render_all();
                a.focus_kb();
            }
        })
    });
    listen(&id("tabs"), "auxclick", |e: MouseEvent| {
        if let Some(tab) = closest(&e.target(), ".tab") {
            if e.button() == 1 {
                let i: usize = dom::data(&tab, "i").unwrap().parse().unwrap();
                with(|a| a.close_tab(i));
            }
        }
    });
    listen(&id("newtab"), "click", |_: MouseEvent| with(|a| a.add_tab()));
    listen(&id("palbtn"), "click", |_: MouseEvent| {
        with(|a| if dom::hidden(&id("menu")) { a.open_menu() } else { a.close_menu() })
    });
    listen(&id("maxbtn"), "click", |_: MouseEvent| toggle_max());
    listen(&id("drag"), "dblclick", |_: MouseEvent| toggle_max());
    listen(&id("closebtn"), "click", |_: MouseEvent| with(|a| a.close_window()));
    // Desktop app: the tab row is the title bar.
    if dom::is_app() {
        listen(&id("drag"), "mousedown", |e: MouseEvent| {
            if e.button() == 0 && e.detail() == 1 {
                dom::ipc("drag");
            }
        });
        if let Some(min) = dom::q(".caps button[title=Minimize]") {
            listen(&min, "click", |_: MouseEvent| dom::ipc("min"));
        }
    }

    // palette
    listen(&id("palq"), "input", |_: Event| {
        with(|a| {
            a.pal_sel = 0;
            a.render_pal();
        })
    });
    listen(&id("palq"), "keydown", |e: KeyboardEvent| {
        if with(|a| a.pal_key(&e.key())) {
            e.prevent_default();
        }
    });
    listen(&id("pall"), "click", |e: MouseEvent| {
        if let Some(li) = closest(&e.target(), "li[data-i]") {
            let i: usize = dom::data(&li, "i").unwrap().parse().unwrap();
            with(|a| {
                let ai = a.pal_items[i];
                a.close_pal();
                a.run_act(crate::palette::ACTIONS[ai].f);
            });
        }
    });
    listen(&id("pal"), "mousedown", |e: MouseEvent| {
        if dom::target_el(&e.target()).map(|t| t.id() == "pal").unwrap_or(false) {
            with(|a| a.close_pal());
        }
    });

    let w: web_sys::EventTarget = dom::win().into();
    listen(&w, "keydown", |e: KeyboardEvent| {
        if ob_open() {
            return;
        }
        let k = e.key().to_lowercase();
        with(|a| {
            if e.ctrl_key() && e.shift_key() && k == "p" {
                e.prevent_default();
                if dom::hidden(&id("pal")) { a.open_pal() } else { a.close_pal() }
            } else if e.ctrl_key() && e.shift_key() && k == "t" {
                e.prevent_default();
                a.add_tab();
            } else if e.ctrl_key() && e.shift_key() && k == "w" {
                e.prevent_default();
                a.close_pane();
            } else if e.ctrl_key() && e.key() == "Tab" {
                e.prevent_default();
                a.switch_tab(e.shift_key());
            } else if e.key() == "F11" {
                e.prevent_default();
                if dom::is_app() { dom::ipc("fullscreen") } else { toggle_max() }
            }
        })
    });

    // settings
    let set = id("set");
    listen(&set, "click", |e: MouseEvent| {
        let t = e.target();
        with(|a| {
            if closest(&t, "[data-runsetup]").is_some() {
                a.open_setup();
                return;
            }
            if let Some(pg) = closest(&t, "[data-pg]") {
                let p = dom::data(&pg, "pg").unwrap();
                if let Tab::Set { page, .. } = &mut a.tabs[a.cur] {
                    *page = p;
                }
                a.render_settings(false);
                id("spage").set_scroll_top(0);
                a.render_status();
                return;
            }
            if let Some(ex) = closest(&t, "[data-exp]") {
                toggle_exp(a, &dom::data(&ex, "exp").unwrap());
                return;
            }
            if let Some(tg) = closest(&t, "[data-ty=tog]") {
                let k = dom::data(&tg, "k").unwrap();
                let v = !a.draft.as_ref().unwrap().truthy(&k);
                a.set_draft(&k, Val::B(v));
                a.render_settings(true);
                a.refresh_dirty();
                return;
            }
            if let Some(sg) = closest(&t, "[data-ty=seg]") {
                let k = dom::data(&sg, "k").unwrap();
                let v = dom::data(&sg, "v").unwrap();
                a.set_draft(&k, App::typed(&k, &v));
                a.render_settings(true);
                a.refresh_dirty();
                return;
            }
            if let Some(b) = closest(&t, "[data-sact]") {
                if dom::data(&b, "sact").as_deref() == Some("save") { a.save_settings() } else { a.discard_settings() }
                return;
            }
            if let Some(oj) = closest(&t, "[data-openjson]") {
                dom::ipc(&serde_json::json!({ "t": "open-path", "path": dom::data(&oj, "openjson").unwrap_or_default() }).to_string());
                return;
            }
            if let Some(cj) = closest(&t, "[data-copyjson]") {
                let json = dom::q_in(&id("set"), ".json").map(|j| j.inner_text()).unwrap_or_default();
                let txt = json.strip_prefix("Copy").unwrap_or(&json).to_string();
                let cj2 = cj.clone();
                dom::clipboard_write_then(&txt, move || {
                    cj2.set_text_content(Some("✓ Copied"));
                    let cj3 = cj2.clone();
                    dom::set_timeout(1200.0, move || cj3.set_text_content(Some("Copy")));
                });
            }
        })
    });
    listen(&set, "keydown", |e: KeyboardEvent| {
        if let Some(ex) = closest(&e.target(), "[data-exp]") {
            if e.key() == "Enter" || e.key() == " " {
                e.prevent_default();
                let k = dom::data(&ex, "exp").unwrap();
                with(|a| toggle_exp(a, &k));
            }
        }
    });
    listen(&set, "change", |e: Event| {
        let Some(el) = dom::target_el(&e.target()) else { return };
        if dom::data(&el, "ty").as_deref() == Some("sel") {
            let k = dom::data(&el, "k").unwrap();
            let v = el.unchecked_ref::<web_sys::HtmlSelectElement>().value();
            with(|a| {
                a.set_draft(&k, App::typed(&k, &v));
                a.render_settings(true);
                a.refresh_dirty();
            });
        }
    });
    listen(&set, "input", |e: Event| {
        let Some(el) = dom::target_el(&e.target()) else { return };
        let ty = dom::data(&el, "ty");
        if el.id() == "sq" {
            let v = el.unchecked_ref::<web_sys::HtmlInputElement>().value();
            with(|a| {
                if let Tab::Set { q, .. } = &mut a.tabs[a.cur] {
                    *q = v;
                }
                a.render_settings(true);
            });
            return;
        }
        let k = dom::data(&el, "k").unwrap_or_default();
        let input = el.unchecked_ref::<web_sys::HtmlInputElement>();
        match ty.as_deref() {
            Some("txt") => {
                let v = input.value();
                with(|a| {
                    a.set_draft(&k, Val::S(v.clone()));
                    a.refresh_dirty();
                    if let Some(base) = k.strip_suffix("Name") {
                        if let Some(nl) = dom::q_in(&id("set"), &format!(r#".ni[data-pg="p-{base}"] .lbl"#)) {
                            nl.set_text_content(Some(&v));
                        }
                    }
                });
            }
            Some("num") => {
                let v = js_round(input.value().parse::<f64>().unwrap_or(f64::NAN));
                let (mn, mx): (f64, f64) = (input.min().parse().unwrap_or(0.0), input.max().parse().unwrap_or(0.0));
                if v >= mn && v <= mx {
                    with(|a| {
                        a.set_draft(&k, Val::N(v));
                        a.refresh_dirty();
                    });
                }
            }
            _ => {}
        }
    });

    // profiles menu
    let menu = id("menu");
    listen(&menu, "click", |e: MouseEvent| {
        let t = e.target();
        if let Some(p) = closest(&t, "[data-prof]") {
            let k = dom::data(&p, "prof").unwrap();
            with(|a| a.open_profile(&k));
            return;
        }
        if let Some(m) = closest(&t, "[data-m]") {
            let m = dom::data(&m, "m").unwrap();
            with(|a| a.menu_pick(&m));
        }
    });
    listen(&menu, "keydown", |e: KeyboardEvent| arrow_cycle(&id("menu"), "button", &e));
    let d: web_sys::EventTarget = dom::doc().into();
    listen(&d, "mousedown", |e: MouseEvent| {
        let menu = id("menu");
        let t = dom::target_el(&e.target());
        if !dom::hidden(&menu) && !t.as_ref().map(|t| menu.contains(Some(t))).unwrap_or(false) && closest(&e.target(), "#palbtn").is_none() {
            with(|a| a.close_menu());
        }
    });

    // close-window dialog
    listen(&id("dlgok"), "click", |_: MouseEvent| {
        dom::set_hidden(&id("dlgw"), true);
        with(|a| a.reopen_window());
    });
    listen(&id("dlgno"), "click", |_: MouseEvent| {
        dom::set_hidden(&id("dlgw"), true);
        with(|a| a.focus_kb());
    });
    listen(&id("dlgw"), "mousedown", |e: MouseEvent| {
        if dom::target_el(&e.target()).map(|t| t.id() == "dlgw").unwrap_or(false) {
            dom::set_hidden(&id("dlgw"), true);
            with(|a| a.focus_kb());
        }
    });
    listen(&w, "keydown", |e: KeyboardEvent| {
        if ob_open() {
            return;
        }
        with(|a| {
            if e.key() == "Escape" {
                if !dom::hidden(&id("dlgw")) {
                    dom::set_hidden(&id("dlgw"), true);
                    a.focus_kb();
                } else if !dom::hidden(&id("menu")) {
                    a.close_menu();
                    a.focus_kb();
                }
            } else if e.ctrl_key() && !e.shift_key() && e.key() == "," {
                e.prevent_default();
                a.open_settings(None);
            } else if e.ctrl_key() && !e.shift_key() && e.key().to_lowercase() == "s" && a.is_set() {
                e.prevent_default();
                a.save_settings();
            } else if e.ctrl_key() && e.shift_key() && matches!(e.code().as_str(), "Digit1" | "Digit2" | "Digit3") {
                e.prevent_default();
                let n: usize = e.code()[5..].parse().unwrap();
                let vis: Vec<&str> = crate::settings::PROFS.iter().copied().filter(|k| !a.cfg.b(&format!("{k}Hidden"))).collect();
                if let Some(k) = vis.get(n - 1) {
                    a.open_profile(k);
                }
            }
        })
    });

    // Claude Code permission options
    listen(&id("ccv"), "click", |e: MouseEvent| {
        if let Some(o) = closest(&e.target(), "[data-po]") {
            let i: usize = dom::data(&o, "po").unwrap().parse().unwrap();
            with(|a| {
                if let Some(s) = a.cur_sid() {
                    a.answer(s, i)
                }
            });
        }
    });

    // panes
    let panes = id("panes");
    listen(&panes, "mousedown", |e: MouseEvent| {
        let t = e.target();
        let Some(sl) = closest(&t, ".slot") else { return };
        if sl.class_list().contains("on") || closest(&t, ".pdiv").is_some() {
            return;
        }
        let s: u32 = dom::data(&sl, "slot").unwrap().parse().unwrap();
        with(|a| {
            if a.tab_leaves(a.cur).contains(&s) {
                e.prevent_default();
                a.focus_pane(s);
            }
        });
    });
    listen(&panes, "pointerdown", |e: PointerEvent| {
        let Some(dv) = closest(&e.target(), "[data-div]") else { return };
        e.prevent_default();
        let nid: u32 = dom::data(&dv, "div").unwrap().parse().unwrap();
        let el: HtmlElement = dv.parent_element().unwrap().unchecked_into();
        let d = with(|a| a.split_dir(nid) as u32);
        let stack = d == 'h' as u32 || dom::media_matches("(max-width:600px)");
        let _ = dv.class_list().add_1("drag");
        let _ = dv.set_pointer_capture(e.pointer_id());
        DRAG.with(|x| *x.borrow_mut() = Some((dv, el, nid, stack)));
    });
    listen(&panes, "pointermove", |ev: PointerEvent| {
        DRAG.with(|x| {
            if let Some((_, el, nid, stack)) = x.borrow().as_ref() {
                let r = el.get_bounding_client_rect();
                let (cx, cy) = dom::client_xy(&ev);
                let v = if *stack { (cy - r.top()) / r.height() } else { (cx - r.left()) / r.width() };
                let v = v.max(0.15).min(0.85);
                let nid = *nid;
                with(|a| a.set_split_ratio(nid, v));
                let _ = el.style().set_property("--a", &format!("{}fr", num(v)));
                let _ = el.style().set_property("--b", &format!("{}fr", num(1.0 - v)));
            }
        })
    });
    listen(&panes, "pointerup", |_: PointerEvent| {
        let ended = DRAG.with(|x| x.borrow_mut().take());
        if let Some((dv, ..)) = ended {
            let _ = dv.class_list().remove_1("drag");
            with(|a| {
                a.cw_cache = 0.0;
                a.render_status();
            });
        }
    });
    listen(&panes, "contextmenu", |e: MouseEvent| {
        if ob_open() {
            return;
        }
        e.prevent_default();
        let t = e.target();
        with(|a| {
            a.close_menu();
            if let Some(sl) = closest(&t, ".slot") {
                if !sl.class_list().contains("on") {
                    let s: u32 = dom::data(&sl, "slot").unwrap().parse().unwrap();
                    if a.tab_leaves(a.cur).contains(&s) {
                        if let Tab::Term { fp, .. } = &mut a.tabs[a.cur] {
                            *fp = Some(s);
                        }
                        a.render_all();
                    }
                }
            }
            let (cx, cy) = dom::client_xy(&e);
            a.open_ctx(cx, cy, dom::target_el(&t));
        })
    });

    // paste dialog
    listen(&id("pasteok"), "click", |_: MouseEvent| with(|a| a.paste_ok()));
    listen(&id("pasteno"), "click", |_: MouseEvent| with(|a| a.paste_cancel()));
    listen(&id("pastechk"), "click", |_: MouseEvent| {
        let b = id("pastechk");
        let on = dom::attr(&b, "aria-checked").as_deref() != Some("true");
        b.set_attribute("aria-checked", if on { "true" } else { "false" }).unwrap();
    });
    listen(&id("pastew"), "mousedown", |e: MouseEvent| {
        if dom::target_el(&e.target()).map(|t| t.id() == "pastew").unwrap_or(false) {
            with(|a| a.paste_cancel());
        }
    });
    listen(&kb, "paste", |e: ClipboardEvent| {
        e.prevent_default();
        let t = e.clipboard_data().and_then(|d| d.get_data("text").ok()).unwrap_or_default();
        if !t.is_empty() {
            with(|a| {
                if let Some(sid) = a.cur_sid().filter(|s| a.raw_keys(*s)) {
                    a.term_text(sid, &t, true);
                    return;
                }
                a.clip = t.clone();
                a.paste_text(&t);
            });
        }
    });

    // context menu
    let ctx = id("ctx");
    listen(&ctx, "click", |e: MouseEvent| {
        let Some(b) = closest(&e.target(), "[data-c]") else { return };
        if b.has_attribute("disabled") {
            return;
        }
        let c = dom::data(&b, "c").unwrap();
        with(|a| a.ctx_action(&c));
    });
    listen(&ctx, "keydown", |e: KeyboardEvent| {
        if e.key() == "Escape" {
            with(|a| {
                a.close_ctx();
                a.focus_kb();
            });
        } else {
            arrow_cycle(&id("ctx"), "button:not(:disabled)", &e);
        }
    });
    listen(&d, "mousedown", |e: MouseEvent| {
        let ctx = id("ctx");
        let t = dom::target_el(&e.target());
        if !dom::hidden(&ctx) && !t.as_ref().map(|t| ctx.contains(Some(t))).unwrap_or(false) {
            with(|a| a.close_ctx());
        }
    });
    listen(&w, "resize", |_: Event| with(|a| a.close_ctx()));

    // panes + clipboard shortcuts (capture, so they win over the line editor)
    listen_capture(&w, "keydown", |e: KeyboardEvent| {
        if ob_open() || !dom::hidden(&id("pastew")) || !dom::hidden(&id("dlgw")) {
            return;
        }
        let (alt, shift, ctrl, code, key) = (e.alt_key(), e.shift_key(), e.ctrl_key(), e.code(), e.key());
        with(|a| {
            if alt && shift && (code == "Equal" || code == "NumpadAdd") {
                e.prevent_default();
                a.split_pane('v');
            } else if alt && shift && (code == "Minus" || code == "NumpadSubtract") {
                e.prevent_default();
                a.split_pane('h');
            } else if alt && !shift && !ctrl && key.starts_with("Arrow") {
                e.prevent_default();
                let dx = match key.as_str() { "ArrowLeft" => -1, "ArrowRight" => 1, _ => 0 };
                let dy = match key.as_str() { "ArrowUp" => -1, "ArrowDown" => 1, _ => 0 };
                a.move_focus(dx, dy);
            } else if ctrl && shift && code == "KeyC" {
                e.prevent_default();
                a.copy_text(&dom::selection_text(), None);
            } else if ctrl && shift && code == "KeyV" {
                e.prevent_default();
                a.paste_clipboard();
            } else if ctrl && shift && code == "KeyA" {
                e.prevent_default();
                crate::clip::select_all(a);
            } else if key == "Escape" && !dom::hidden(&id("ctx")) {
                a.close_ctx();
                a.focus_kb();
            }
        })
    });

    // setup wizard
    let ob = id("ob");
    listen(&ob, "click", |e: MouseEvent| {
        let t = e.target();
        let b = closest(&t, "[data-ob]").and_then(|b| dom::data(&b, "ob"));
        let k = if b.is_none() { closest(&t, "[data-obk]").map(|k| (dom::data(&k, "obk").unwrap(), dom::data(&k, "v"))) } else { None };
        if b.is_none() && k.is_none() {
            return;
        }
        with(|a| a.ob_click(b.as_deref(), k));
    });
    listen(&ob, "input", |e: Event| {
        if let Some(el) = dom::target_el(&e.target()) {
            if el.id() == "obdot" {
                let v = el.unchecked_ref::<web_sys::HtmlInputElement>().value();
                with(|a| {
                    if let Some(o) = a.ob.as_mut() {
                        o.dot = v;
                    }
                });
            }
        }
    });
    listen(&w, "hashchange", |_: Event| {
        if dom::win().location().hash().unwrap_or_default() == "#setup" {
            with(|a| a.open_setup());
        }
    });

    // system theme: OS preference and the host's data-theme attribute
    if let Ok(Some(mq)) = dom::win().match_media("(prefers-color-scheme: light)") {
        listen(&mq, "change", |_: Event| with(|a| if a.mode == "system" { a.apply_theme(true) }));
    }
    let cb = Closure::<dyn FnMut(js_sys::Array, web_sys::MutationObserver)>::new(|_, _| with(|a| if a.mode == "system" { a.apply_theme(true) }));
    let mo = web_sys::MutationObserver::new(cb.as_ref().unchecked_ref()).unwrap();
    let opts = web_sys::MutationObserverInit::new();
    opts.set_attributes(true);
    opts.set_attribute_filter(&js_sys::Array::of1(&"data-theme".into()));
    mo.observe_with_options(&dom::root(), &opts).unwrap();
    cb.forget();
}

pub fn watch_term_size() {
    let cb = Closure::<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>::new(|_, _| {
        with(|a| {
            a.cw_cache = 0.0;
            a.render_status();
            a.sync_term_sizes();
        })
    });
    let ro = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).unwrap();
    ro.observe(&id("term"));
    cb.forget();
    // The character width is measured once; measure again when web fonts finish loading.
    let fonts = dom::doc().fonts();
    let on_fonts = || with(|a| {
        a.cw_cache = 0.0;
        a.render_status();
    });
    listen(&fonts, "loadingdone", move |_: Event| on_fonts());
    let cb = Closure::<dyn FnMut(JsValue)>::new(move |_| on_fonts());
    if let Ok(p) = fonts.ready() {
        let _ = p.then(&cb);
    }
    cb.forget();
}

fn toggle_exp(a: &mut App, k: &str) {
    if !a.exp_open.remove(k) {
        a.exp_open.insert(k.to_string());
    }
    a.render_settings(false);
}

/// ↑/↓ move focus through `sel` children of `root` (menus).
fn arrow_cycle(root: &HtmlElement, sel: &str, e: &KeyboardEvent) {
    let k = e.key();
    if k != "ArrowDown" && k != "ArrowUp" {
        return;
    }
    e.prevent_default();
    let bs = dom::q_all(root, sel);
    if bs.is_empty() {
        return;
    }
    let ae = dom::active_element();
    let i = bs.iter().position(|b| ae.as_ref().map(|x| x.is_same_node(Some(b))).unwrap_or(false)).map(|i| i as i32).unwrap_or(-1);
    let n = bs.len() as i32;
    let j = ((i + if k == "ArrowDown" { 1 } else { -1 }) + n) % n;
    dom::focus(&bs[j as usize]);
}
