//! termindows desktop app.
//!
//! Opens a native, frameless window and shows the Rust/WASM UI (built into `dist/` by `build.sh`)
//! in the system WebView: WebView2 (Chromium) on Windows, WebKitGTK on Linux. The files are
//! embedded in the binary and served through a custom protocol, so there is no server or port.
//! The UI's tab row acts as the title bar and sends window commands back over IPC.

#![windows_subsystem = "windows"]

mod config;
mod host;
mod pty;
mod setup;
mod shell;
mod update;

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
        "/favicon.svg" => (asset!("favicon.svg"), "image/svg+xml"),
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
    /// Close and run the downloaded update's installer.
    Update,
    /// A message for the page: `window.__termindowsHost(<json>)`.
    ToPage(String),
}

/// The app icon (assets/icons, A · Prompt). On Windows it is the exe's icon resource, loaded at
/// the system's small (title, Alt+Tab list) or large (taskbar) size; elsewhere a 128 px RGBA copy.
#[cfg(windows)]
fn window_icon(large: bool) -> Option<tao::window::Icon> {
    use tao::platform::windows::IconExtWindows;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXICON, SM_CXSMICON};
    let px = unsafe { GetSystemMetrics(if large { SM_CXICON } else { SM_CXSMICON }) }.max(16) as u32;
    tao::window::Icon::from_resource(1, Some(tao::dpi::PhysicalSize::new(px, px))).ok()
}
#[cfg(not(windows))]
fn window_icon(_large: bool) -> Option<tao::window::Icon> {
    let rgba = include_bytes!("../icons/termindows-128.rgba").to_vec();
    tao::window::Icon::from_rgba(rgba, 128, 128).ok()
}

fn main() -> wry::Result<()> {
    // `termindows --cwd <folder>` (Explorer's "Open in Termindows"): the first pane starts there.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--cwd") {
        if let Some(d) = args.get(i + 1) {
            std::env::set_var("TERMINDOWS_START_DIR", d);
        }
    }
    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let page = std::sync::Mutex::new(proxy.clone());
    let out: host::Sender = std::sync::Arc::new(move |s| {
        let _ = page.lock().unwrap().send_event(Cmd::ToPage(s));
    });
    {
        let out = out.clone();
        update::start(move |s| out(s));
    }
    let window = WindowBuilder::new()
        .with_title("Termindows")
        .with_inner_size(LogicalSize::new(1040.0, 664.0))
        .with_min_inner_size(LogicalSize::new(480.0, 320.0))
        .with_decorations(false)
        .with_window_icon(window_icon(false));
    #[cfg(windows)]
    let window = {
        use tao::platform::windows::WindowBuilderExtWindows;
        window.with_taskbar_icon(window_icon(true))
    };
    let window = window
        .build(&event_loop)
        .expect("cannot create window");

    // WebView2 maps custom protocols to http://<name>.localhost; WebKitGTK keeps <name>://.
    let url = if cfg!(windows) { "http://termindows.localhost/index.html" } else { "termindows://localhost/index.html" };
    // WebView2 keeps its profile (localStorage: settings, setup state) next to the exe unless told
    // otherwise, which fails under Program Files: keep it in %LOCALAPPDATA%\Termindows.
    let data_dir = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Termindows").join("WebView2"))
    } else {
        None
    };
    let mut web_context = wry::WebContext::new(data_dir);
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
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
                "update" => Cmd::Update,
                _ => {
                    host::on_message(body, &out);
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
                host::kill_all();
                *control_flow = ControlFlow::Exit
            }
            Event::UserEvent(Cmd::Update) => {
                if update::apply() {
                    host::kill_all();
                    *control_flow = ControlFlow::Exit
                }
            }
            Event::UserEvent(Cmd::ToPage(json)) => {
                let _ = _webview.evaluate_script(&format!("window.__termindowsHost&&window.__termindowsHost({json})"));
            }
            _ => {}
        }
    });
}

