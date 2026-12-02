//! termindows desktop app.
//!
//! Opens a native, frameless window and shows the Rust/WASM UI (built into `dist/` by `build.sh`)
//! in the system WebView: WebView2 (Chromium) on Windows, WebKitGTK on Linux. The files are
//! embedded in the binary and served through a custom protocol, so there is no server or port.
//! The UI's tab row acts as the title bar and sends window commands back over IPC.

#![windows_subsystem = "windows"]

mod pty;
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
            Event::UserEvent(Cmd::Close) | Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                for (_, p) in PTYS.lock().unwrap().drain() {
                    p.kill();
                }
                *control_flow = ControlFlow::Exit
            }
            Event::UserEvent(Cmd::ToPage(json)) => {
                let _ = _webview.evaluate_script(&format!("window.__termindowsHost&&window.__termindowsHost({json})"));
            }
            _ => {}
        }
    });
}

/// The panes' pseudo-terminals, by session id.
static PTYS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u64, pty::Pty>>> = std::sync::LazyLock::new(Default::default);
static SHELL: std::sync::LazyLock<shell::Shell> = std::sync::LazyLock::new(shell::find_shell);

/// JSON messages from the page:
/// `init`, `open {sid,rows,cols,cwd}`, `write {sid,data}`, `resize {sid,rows,cols}`, `close {sid}`,
/// `place {sid,pwd}` (branch and OS path of the shell's folder), `hist {sid,path}`, `complete {..}`.
fn on_message(body: &str, proxy: &tao::event_loop::EventLoopProxy<Cmd>) {
    use serde_json::{json, Value};
    let Ok(msg) = serde_json::from_str::<Value>(body) else { return };
    let send = |p: &tao::event_loop::EventLoopProxy<Cmd>, v: Value| {
        let _ = p.send_event(Cmd::ToPage(v.to_string()));
    };
    let sh = &*SHELL;
    let sid = msg["sid"].as_u64().unwrap_or(0);
    match msg["t"].as_str() {
        Some("init") => {
            let home = shell::home();
            send(
                proxy,
                json!({
                    "t": "init",
                    "shell": sh.name,
                    "version": shell::version(sh),
                    "home": home.to_string_lossy(),
                    "integrated": sh.kind != shell::Kind::Other,
                    "cmds": shell::commands(sh),
                    "skipSetup": std::env::var_os("TERMINDOWS_SKIP_SETUP").is_some(),
                }),
            );
        }
        Some("open") => {
            let rows = msg["rows"].as_u64().unwrap_or(24) as u16;
            let cols = msg["cols"].as_u64().unwrap_or(80) as u16;
            let cwd = msg["cwd"].as_str().map(std::path::PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(shell::home);
            let (args, env) = shell::launch(sh);
            let spawn = pty::Spawn { program: &sh.path, args: &args, cwd: &cwd, env: &env, rows, cols };
            let (p1, p2) = (proxy.clone(), proxy.clone());
            let res = pty::Pty::spawn(
                &spawn,
                move |data| {
                    // TERMINDOWS_PTY_LOG=<file>: every byte the terminal receives, for debugging.
                    if let Some(path) = std::env::var_os("TERMINDOWS_PTY_LOG") {
                        use std::io::Write;
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                            let _ = writeln!(f, "[{sid}] {:?}", data);
                        }
                    }
                    let _ = p1.send_event(Cmd::ToPage(json!({ "t": "pty", "sid": sid, "data": data }).to_string()));
                },
                move |code| {
                    PTYS.lock().unwrap().remove(&sid);
                    let _ = p2.send_event(Cmd::ToPage(json!({ "t": "exit", "sid": sid, "code": code }).to_string()));
                },
            );
            match res {
                Ok(p) => {
                    PTYS.lock().unwrap().insert(sid, p);
                }
                Err(e) => {
                    send(proxy, json!({ "t": "pty", "sid": sid, "data": format!("termindows: cannot start {}: {e}\r\n", sh.path.display()) }));
                    send(proxy, json!({ "t": "exit", "sid": sid, "code": 127 }));
                }
            }
        }
        Some("write") => {
            if let Some(p) = PTYS.lock().unwrap().get(&sid) {
                p.write(msg["data"].as_str().unwrap_or("").as_bytes());
            }
        }
        Some("resize") => {
            if let Some(p) = PTYS.lock().unwrap().get(&sid) {
                p.resize(msg["rows"].as_u64().unwrap_or(24) as u16, msg["cols"].as_u64().unwrap_or(80) as u16);
            }
        }
        Some("close") => {
            if let Some(p) = PTYS.lock().unwrap().remove(&sid) {
                p.kill();
            }
        }
        Some("place") => {
            let native = shell::native_path(sh, msg["pwd"].as_str().unwrap_or(""));
            send(proxy, json!({ "t": "place", "sid": sid, "native": native.to_string_lossy(), "branch": shell::git_branch(&native) }));
        }
        Some("hist") => {
            let path = shell::native_path(sh, msg["path"].as_str().unwrap_or(""));
            send(proxy, json!({ "t": "hist", "sid": sid, "lines": shell::read_history(&path, 2000) }));
        }
        Some("complete") => {
            let cwd = std::path::PathBuf::from(msg["cwd"].as_str().unwrap_or("."));
            let items = shell::complete(sh, &cwd, &shell::home(), msg["word"].as_str().unwrap_or(""), msg["dirs"].as_bool().unwrap_or(false));
            send(proxy, json!({ "t": "comp", "sid": msg["sid"], "buf": msg["buf"], "pos": msg["pos"], "items": items }));
        }
        _ => {}
    }
}
