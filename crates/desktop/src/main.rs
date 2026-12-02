//! termindows desktop app.
//!
//! Opens a native, frameless window and shows the Rust/WASM UI (built into `dist/` by `build.sh`)
//! in the system WebView: WebView2 (Chromium) on Windows, WebKitGTK on Linux. The files are
//! embedded in the binary and served through a custom protocol, so there is no server or port.
//! The UI's tab row acts as the title bar and sends window commands back over IPC.

#![windows_subsystem = "windows"]

mod shell;

use std::borrow::Cow;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::http::{header::CONTENT_TYPE, Request, Response};
use wry::WebViewBuilder;

macro_rules! asset {
    ($p:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/", $p)).as_slice()
    };
}

/// The web build, embedded at compile time.
fn asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    Some(match path {
        "" | "/" | "/index.html" => (asset!("index.html"), "text/html; charset=utf-8"),
        "/style.css" => (asset!("style.css"), "text/css; charset=utf-8"),
        "/pkg/termindows_ui.js" => (asset!("pkg/termindows_ui.js"), "text/javascript; charset=utf-8"),
        "/pkg/termindows_ui_bg.wasm" => (asset!("pkg/termindows_ui_bg.wasm"), "application/wasm"),
        _ => return None,
    })
}

/// Window commands sent by the UI (`window.ipc.postMessage(...)`), and replies for the page.
#[derive(Debug)]
enum Cmd {
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
    /// A message for the page: `window.__termindowsHost(<json>)`.
    ToPage(String),
}

fn main() -> wry::Result<()> {
    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Termindows")
        .with_inner_size(LogicalSize::new(1040.0, 664.0))
        .with_min_inner_size(LogicalSize::new(480.0, 320.0))
        .with_decorations(false)
        .build(&event_loop)
        .expect("cannot create window");

    // WebView2 maps custom protocols to http://<name>.localhost; WebKitGTK keeps <name>://.
    let url = if cfg!(windows) { "http://termindows.localhost/index.html" } else { "termindows://localhost/index.html" };
    let builder = WebViewBuilder::new()
        .with_url(url)
        .with_devtools(cfg!(debug_assertions))
        .with_custom_protocol("termindows".into(), |_id, req: Request<Vec<u8>>| {
            let path = req.uri().path().to_string();
            match asset(&path) {
                Some((body, ctype)) => Response::builder().header(CONTENT_TYPE, ctype).body(Cow::Borrowed(body)).unwrap(),
                None => Response::builder().status(404).body(Cow::Borrowed(&b"not found"[..])).unwrap(),
            }
        })
        .with_ipc_handler(move |req: Request<String>| {
            let body = req.body().as_str();
            let cmd = match body {
                "drag" => Cmd::Drag,
                "min" => Cmd::Minimize,
                "max" => Cmd::ToggleMaximize,
                "close" => Cmd::Close,
                _ => {
                    on_message(body, &proxy);
                    return;
                }
            };
            let _ = proxy.send_event(cmd);
        });

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let _webview = builder.build(&window)?;
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().unwrap())?
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Cmd::Drag) => {
                let _ = window.drag_window();
            }
            Event::UserEvent(Cmd::Minimize) => window.set_minimized(true),
            Event::UserEvent(Cmd::ToggleMaximize) => window.set_maximized(!window.is_maximized()),
            Event::UserEvent(Cmd::Close) | Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
            Event::UserEvent(Cmd::ToPage(json)) => {
                let _ = _webview.evaluate_script(&format!("window.__termindowsHost&&window.__termindowsHost({json})"));
            }
            _ => {}
        }
    });
}

/// JSON messages from the page: `{"t":"init"}` and `{"t":"exec","id":..,"cwd":..,"cmd":..}`.
fn on_message(body: &str, proxy: &tao::event_loop::EventLoopProxy<Cmd>) {
    use serde_json::{json, Value};
    let Ok(msg) = serde_json::from_str::<Value>(body) else { return };
    let send = |p: &tao::event_loop::EventLoopProxy<Cmd>, v: Value| {
        let _ = p.send_event(Cmd::ToPage(v.to_string()));
    };
    match msg["t"].as_str() {
        Some("init") => {
            let sh = shell::find_shell();
            let home = shell::home();
            let mut v = shell::place(&home, &home);
            v["t"] = json!("init");
            v["shell"] = json!(sh.name);
            v["home"] = json!(home.to_string_lossy());
            v["cmds"] = json!(shell::commands(&sh));
            send(proxy, v);
        }
        Some("kill") => shell::kill(msg["id"].as_u64().unwrap_or(0)),
        Some("complete") => {
            let cwd = std::path::PathBuf::from(msg["cwd"].as_str().unwrap_or("."));
            let items = shell::complete(&cwd, &shell::home(), msg["word"].as_str().unwrap_or(""), msg["dirs"].as_bool().unwrap_or(false));
            send(proxy, json!({ "t": "comp", "sid": msg["sid"], "buf": msg["buf"], "pos": msg["pos"], "items": items }));
        }
        Some("exec") => {
            let id = msg["id"].as_u64().unwrap_or(0);
            let cwd = std::path::PathBuf::from(msg["cwd"].as_str().unwrap_or("."));
            let line = msg["cmd"].as_str().unwrap_or("").to_string();
            let proxy = proxy.clone();
            std::thread::spawn(move || {
                let sh = shell::find_shell();
                let home = shell::home();
                let p2 = proxy.clone();
                let mut done = shell::run(&sh, &home, &cwd, &line, Some(id), move |chunk| {
                    let _ = p2.send_event(Cmd::ToPage(json!({ "t": "out", "id": id, "data": chunk }).to_string()));
                });
                done["t"] = json!("done");
                done["id"] = json!(id);
                send(&proxy, done);
            });
        }
        _ => {}
    }
}
