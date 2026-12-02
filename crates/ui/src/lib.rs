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


static PANICKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A panic leaves the UI unable to go on (the app state stays borrowed). The console gets the
/// message as before; the host gets it too (it writes it to a log with the terminal's last output),
/// and the window says so, with a way to reload, instead of silently ignoring every key.
fn on_panic(info: &std::panic::PanicHookInfo) {
    console_error_panic_hook::hook(info);
    if PANICKED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let msg = info.to_string();
    dom::ipc(&serde_json::json!({ "t": "ui-panic", "msg": msg }).to_string());
    let doc = dom::doc();
    if let Ok(el) = doc.create_element("div") {
        el.set_id("crash");
        el.set_inner_html(&format!(
            r#"<b>Termindows hit an internal error and stopped updating this window.</b> The details were saved to the logs folder. <button onclick="location.reload()">Reload the window</button><pre>{}</pre>"#,
            util::esc(&msg)
        ));
        if let Some(b) = doc.body() {
            let _ = b.append_child(&el);
        }
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    std::panic::set_hook(Box::new(on_panic));
    // The app's watchdog asks this every second: false means the UI no longer handles anything.
    let alive = Closure::<dyn Fn() -> bool>::new(|| !PANICKED.load(std::sync::atomic::Ordering::SeqCst) && app::healthy());
    let _ = js_sys::Reflect::set(&dom::win(), &"__termindowsAlive".into(), alive.as_ref());
    alive.forget();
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

