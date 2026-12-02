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
    /// F11: full screen on / off.
    ToggleFullscreen,
    /// Grow or shrink the window by (dw, dh) logical pixels (the launch size in columns and
    /// rows, measured by the page), and center it when asked.
    Fit(f64, f64, bool),
    /// A message for the page: `window.__termindowsHost(<json>)`.
    ToPage(String),
    /// Watchdog: the window's thread answers, and asks the page to answer.
    Ping,
}

/// Watchdog: when the window's thread or the page stops answering for 3 s, a report goes to
/// `%LOCALAPPDATA%\Termindows\logs` (or the XDG state folder): what the host was doing and the
/// last output of each terminal. One report per freeze.
mod watchdog {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    pub static WINDOW: AtomicU64 = AtomicU64::new(0);
    pub static PAGE: AtomicU64 = AtomicU64::new(0);
    pub fn now() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }
    pub fn dir() -> std::path::PathBuf {
        let base = if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Termindows")
        } else {
            std::env::var_os("XDG_STATE_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir()).join("termindows")
        };
        base.join("logs")
    }
    pub fn start(ping: impl Fn() + Send + 'static) {
        let t = now();
        WINDOW.store(t, Ordering::Relaxed);
        PAGE.store(t, Ordering::Relaxed);
        std::thread::spawn(move || {
            let mut reported = false;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                ping();
                let n = now();
                let (w, p) = (n.saturating_sub(WINDOW.load(Ordering::Relaxed)), n.saturating_sub(PAGE.load(Ordering::Relaxed)));
                if w > 3000 || p > 3000 {
                    if !reported {
                        reported = true;
                        let d = dir();
                        let _ = std::fs::create_dir_all(&d);
                        let f = d.join(format!("freeze-{}.log", n / 1000));
                        let text = format!(
                            "Termindows {} froze: window thread silent {} ms, page silent {} ms\n{}",
                            env!("CARGO_PKG_VERSION"),
                            w,
                            p,
                            crate::host::diagnostics()
                        );
                        let _ = std::fs::write(&f, text);
                        eprintln!("termindows: freeze report written to {}", f.display());
                    }
                } else {
                    reported = false;
                }
            }
        });
    }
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
    // The host's messages are handled in order on a thread of their own.
    let (host_tx, host_rx) = std::sync::mpsc::channel::<String>();
    {
        let out = out.clone();
        std::thread::spawn(move || {
            for body in host_rx {
                host::on_message(&body, &out);
            }
        });
    }
    {
        let ping = std::sync::Mutex::new(proxy.clone());
        watchdog::start(move || {
            let _ = ping.lock().unwrap().send_event(Cmd::Ping);
        });
    }
    // Settings that act before the page exists: launch mode, software rendering.
    let settings = config::read().ok().flatten().unwrap_or_default();
    let launch = settings["launchMode"].as_str().unwrap_or("default").to_string();
    let software = settings["warp"].as_bool().unwrap_or(false);
    if software && !cfg!(windows) {
        // WebKitGTK: no GPU compositing.
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    }
    let window = WindowBuilder::new()
        .with_title("Termindows")
        .with_maximized(launch == "maximized")
        .with_fullscreen((launch == "fullscreen").then_some(tao::window::Fullscreen::Borderless(None)))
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
    let builder = WebViewBuilder::new_with_web_context(&mut web_context);
    #[cfg(windows)]
    let builder = {
        // Software rendering: WebView2 without the GPU.
        use wry::WebViewBuilderExtWindows;
        if software { builder.with_additional_browser_args("--disable-gpu --disable-gpu-compositing") } else { builder }
    };
    let builder = builder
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
                "fullscreen" => Cmd::ToggleFullscreen,
                _ if body.starts_with(r#"{"t":"win-fit""#) => {
                    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
                    Cmd::Fit(v["dw"].as_f64().unwrap_or(0.0), v["dh"].as_f64().unwrap_or(0.0), v["center"].as_bool().unwrap_or(false))
                }
                "pong" => {
                    watchdog::PAGE.store(watchdog::now(), std::sync::atomic::Ordering::Relaxed);
                    return;
                }
                _ => {
                    // Never on the window's thread: the host's work (writing to a terminal,
                    // resizing ConPTY, running git...) can wait, the window must not.
                    let _ = host_tx.send(body.to_string());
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
            Event::UserEvent(Cmd::ToggleFullscreen) => {
                window.set_fullscreen(if window.fullscreen().is_some() { None } else { Some(tao::window::Fullscreen::Borderless(None)) });
            }
            Event::UserEvent(Cmd::Fit(dw, dh, center)) => {
                if !window.is_maximized() && window.fullscreen().is_none() {
                    let sf = window.scale_factor();
                    let cur = window.inner_size().to_logical::<f64>(sf);
                    let size = LogicalSize::new((cur.width + dw).max(480.0), (cur.height + dh).max(320.0));
                    window.set_inner_size(size);
                    if center {
                        if let Some(m) = window.current_monitor() {
                            let (mp, ms) = (m.position(), m.size());
                            let outer = window.outer_size();
                            let x = mp.x + (ms.width as i32 - outer.width as i32).max(0) / 2;
                            let y = mp.y + (ms.height as i32 - outer.height as i32).max(0) / 2;
                            window.set_outer_position(tao::dpi::PhysicalPosition::new(x, y));
                        }
                    }
                }
            }
            Event::UserEvent(Cmd::Ping) => {
                watchdog::WINDOW.store(watchdog::now(), std::sync::atomic::Ordering::Relaxed);
                let _ = _webview.evaluate_script("window.ipc&&window.ipc.postMessage('pong')");
            }
            Event::UserEvent(Cmd::ToPage(json)) => {
                let _ = _webview.evaluate_script(&format!("window.__termindowsHost&&window.__termindowsHost({json})"));
            }
            _ => {}
        }
    });
}

