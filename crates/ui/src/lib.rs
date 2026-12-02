//! termindows UI: a zsh terminal for Windows, written in Rust and compiled to WebAssembly.
//!
//! Everything that moves on screen is driven from here: the shell, tabs and panes, the Claude Code
//! session, settings, the paste guard and the setup wizard. The page only carries the stylesheet.

mod app;
mod cc;
mod cfg;
mod clip;
mod dom;
mod events;
mod fsys;
mod host;
mod icons;
mod palette;
mod panes;
mod settings;
mod setup;
mod shell;
mod util;
mod view;

use app::{with, App, Block, PNode, Tab};
use shell::Meta;
use wasm_bindgen::prelude::*;

const SKELETON: &str = include_str!("skeleton.html");

/// The test-only mock-up build (feature `mockup`): with no shell behind the page, it plays the
/// mock-up's scripted session. The shipped build never simulates anything.
pub const MOCKUP: bool = cfg!(feature = "mockup");

/// Whether the page works on a real shell: always, except in the mock-up build without a host.
pub fn live() -> bool {
    dom::is_app() || !MOCKUP
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    dom::doc().body().unwrap().set_inner_html(SKELETON);
    if dom::is_app() {
        dom::root().class_list().add_1("app").unwrap();
    }

    let mut a = App::new();
    // Theme and settings are read before anything renders, in the reference's order.
    a.mode = dom::storage_get("termindows-theme").filter(|s| !s.is_empty()).unwrap_or_else(|| "system".into());
    a.cfg = cfg::Cfg::load();
    a.cfg.set("theme", cfg::Val::S(a.mode.clone()));
    app::install(a);

    events::wire();
    view::tick();
    dom::set_interval(15000, view::tick);
    with(|a| {
        let t = a.eff();
        dom::root().set_attribute("data-tt", &t).unwrap();
        a.apply_cfg();
        if dom::is_app() {
            app_opening(a);
        } else if MOCKUP {
            opening_state(a);
        } else {
            no_shell_opening(a);
        }
    });
    if dom::is_app() {
        host::install_listener();
    }
    events::watch_term_size();
}

/// The desktop app opens on one tab; the host answers `init` with the real shell and folder.
/// The shipped page opened without a shell behind it (not from the app, not from termindows-serve
/// with its token): it says so instead of pretending.
fn no_shell_opening(a: &mut App) {
    let s0 = a.new_session(None);
    a.sess_mut(s0).motd = r#"<div class="motd">No shell is connected to this page. Open it from the Termindows app, or from the address <b>termindows-serve</b> prints (it carries the token that connects each tab to a real zsh).</div>"#.into();
    a.cur = 0;
    a.render_all();
}

fn app_opening(a: &mut App) {
    let s0 = a.new_session(None);
    a.sess_mut(s0).motd = r#"<div class="motd">starting shell…</div>"#.into();
    a.cur = 0;
    a.render_all();
    a.focus_kb();
    let seen = dom::storage_get("termindows-setup");
    if seen.is_none() {
        a.open_setup();
    }
}

/// The window as it opens: a session already in use, a Documents tab, and Claude Code split with zsh.
fn opening_state(a: &mut App) {
    let s0 = a.new_session(None);
    a.sess_mut(s0).motd = App::motd();
    a.cur = 0;
    a.submit(Some("fastfetch".into()));
    a.submit(Some("git status".into()));
    {
        let s = a.sess_mut(s0);
        s.buf = "ls".into();
        s.pos = 2;
    }
    let s1 = a.new_session(Some(fsys::path(&["~", "Documents"])));
    a.sess_mut(s1).motd = App::motd();
    let body = a.hl("cat notes.md");
    let prompt = a.prompt_for(s1, &body, &Meta { code: 0, dur: 2, t: dom::now() });
    let notes = match fsys::node(&a.fs, &fsys::path(&["~", "Documents", "notes.md"])) {
        Some(fsys::FNode::File(f)) => util::esc(f),
        _ => String::new(),
    };
    a.sess_mut(s1).blocks.push(Block { cmd: "cat notes.md".into(), code: 0, prompt, out: notes, ..Default::default() });

    let s2 = a.new_session(None);
    a.sess_mut(s2).motd = App::motd();
    a.cur = 2;
    a.submit(Some("claude".into()));
    a.seed_version_flow(s2);
    let s3 = a.make_session(None);
    if let Tab::Term { tree, fp, .. } = &mut a.tabs[2] {
        *tree = Some(PNode::Split { id: 0, d: 'v', r: 0.62, a: Box::new(PNode::Leaf(s2)), b: Box::new(PNode::Leaf(s3)) });
        *fp = Some(s3);
    }
    a.cur = 2;
    a.submit(Some("git status".into()));
    a.submit(Some("ls src".into()));
    if let Tab::Term { fp, .. } = &mut a.tabs[2] {
        *fp = Some(s2);
    }
    a.cur = 2;
    a.render_all();
    a.focus_kb();
    let seen = dom::storage_get("termindows-setup");
    if seen.is_none() || dom::win().location().hash().unwrap_or_default() == "#setup" {
        a.open_setup();
    }
}
