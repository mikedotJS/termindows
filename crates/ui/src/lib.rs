//! termindows UI: a zsh terminal for Windows, written in Rust and compiled to WebAssembly.
//!
//! Everything that moves on screen is driven from here: the shell, tabs and panes, the Claude Code
//! session, settings, the paste guard and the setup wizard. The page only carries the stylesheet.

mod app;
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

use app::{with, App};
use wasm_bindgen::prelude::*;

const SKELETON: &str = include_str!("skeleton.html");


#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    dom::doc().body().unwrap().set_inner_html(SKELETON);
    // The window fills the page: the app's own window, or the browser tab.
    dom::root().class_list().add_1("app").unwrap();

    let mut a = App::new();
    // Theme and settings are read before anything renders, in the reference's order.
    a.mode = dom::storage_get("termindows-theme").filter(|s| !s.is_empty()).unwrap_or_else(|| "system".into());
    a.cfg = cfg::Cfg::load();
    a.cfg.set("theme", cfg::Val::S(a.mode.clone()));
    app::install(a);

    events::wire();
    with(|a| {
        let t = a.eff();
        dom::root().set_attribute("data-tt", &t).unwrap();
        a.apply_cfg();
        if dom::is_app() {
            app_opening(a);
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

