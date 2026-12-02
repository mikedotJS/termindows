//! The host side of the terminal: one pseudo-terminal per pane, driven by JSON messages from the
//! UI and answering with JSON messages for it. The desktop app routes them through the WebView's
//! IPC; `termindows-host` (src/bin) speaks the same protocol over stdin/stdout, for tests.

use crate::{config, pty, setup, shell};
use serde_json::{json, Value};
use std::sync::Arc;

/// Where messages for the page go.
pub type Sender = Arc<dyn Fn(String) + Send + Sync>;

/// The panes' pseudo-terminals, by session id.
pub static PTYS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u64, pty::Pty>>> = std::sync::LazyLock::new(Default::default);
static SHELL: std::sync::LazyLock<shell::Shell> = std::sync::LazyLock::new(shell::find_shell);

/// JSON messages from the page:
/// `init`, `open {sid,rows,cols,cwd}`, `write {sid,data}`, `resize {sid,rows,cols}`, `close {sid}`,
/// `place {sid,pwd}` (branch and OS path of the shell's folder), `hist {sid,path}`, `complete {..}`.
/// What the host is doing now (message kind, since when): for the freeze report.
static BUSY: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);
/// The last bytes each terminal sent, for the freeze report.
static RECENT: std::sync::Mutex<Option<std::collections::HashMap<u64, std::collections::VecDeque<u8>>>> = std::sync::Mutex::new(None);
const RECENT_MAX: usize = 32 * 1024;

fn remember_output(sid: u64, data: &str) {
    let mut r = RECENT.lock().unwrap();
    let q = r.get_or_insert_with(std::collections::HashMap::new).entry(sid).or_default();
    q.extend(data.as_bytes());
    while q.len() > RECENT_MAX {
        q.pop_front();
    }
}

#[allow(dead_code)] // the window's watchdog uses it; termindows-host has no watchdog
/// A report for a freeze: what the host was doing, and each terminal's last output.
pub fn diagnostics() -> String {
    let mut s = String::new();
    match &*BUSY.lock().unwrap() {
        Some((what, since)) => s += &format!("host busy with '{what}' for {:.1} s\n", since.elapsed().as_secs_f64()),
        None => s += "host idle\n",
    }
    s += &format!("terminals: {:?}\n", PTYS.lock().map(|p| p.keys().copied().collect::<Vec<_>>()).unwrap_or_default());
    if let Some(r) = &*RECENT.lock().unwrap() {
        for (sid, q) in r {
            let bytes: Vec<u8> = q.iter().copied().collect();
            s += &format!("\n--- terminal {sid}, last {} bytes ---\n{:?}\n", bytes.len(), String::from_utf8_lossy(&bytes));
        }
    }
    s
}

pub fn on_message(body: &str, out: &Sender) {
    let Ok(msg) = serde_json::from_str::<Value>(body) else { return };
    *BUSY.lock().unwrap() = Some((msg["t"].as_str().unwrap_or("?").to_string(), std::time::Instant::now()));
    handle(&msg, out);
    *BUSY.lock().unwrap() = None;
}

fn handle(msg: &Value, out: &Sender) {
    let send = |o: &Sender, v: Value| o(v.to_string());
    let proxy = out;
    let sh = &*SHELL;
    let sid = msg["sid"].as_u64().unwrap_or(0);
    match msg["t"].as_str() {
        Some("init") => {
            // Tests: a host that is slow to answer (as on Windows, where PATH is long).
            if let Some(ms) = std::env::var("TERMINDOWS_INIT_DELAY_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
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
                    "settingsPath": config::path().display().to_string(),
                    "settings": config::read().ok().flatten(),
                    "settingsError": config::read().err(),
                }),
            );
            // Edits made to settings.json outside the app reach the page.
            static WATCH: std::sync::Once = std::sync::Once::new();
            let o = proxy.clone();
            WATCH.call_once(move || config::watch(move |m| o(m)));
        }
        Some("setup-detect") => {
            let (o, sh) = (proxy.clone(), sh.clone());
            std::thread::spawn(move || o(setup::detect(&sh).to_string()));
        }
        Some("setup-run") => {
            let o = proxy.clone();
            setup::run(sh.clone(), msg["steps"].as_array().cloned().unwrap_or_default(), move |m| o(m));
        }
        Some("startup") => {
            let on = msg["on"].as_bool().unwrap_or(false);
            if let Err(e) = setup::set_startup(on) {
                send(proxy, json!({ "t": "cfg-file", "error": format!("Launch on startup: {e}") }));
            }
        }
        Some("clip-read") => {
            // Paste: the system clipboard's text (what another program copied).
            let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
            send(proxy, json!({ "t": "clip", "text": text }));
        }
        Some("cfg-save") => {
            if let Err(e) = config::write(&msg["settings"]) {
                send(proxy, json!({ "t": "cfg-file", "error": format!("cannot write {}: {e}", config::path().display()) }));
            }
        }
        Some("open-path") => {
            // Opens a file (settings.json) with the program the system associates with it.
            if let Some(p) = msg["path"].as_str() {
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("cmd.exe").creation_flags(0x0800_0000).raw_arg(format!("/C start \"\" \"{p}\"")).spawn();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(p).spawn();
                }
            }
        }
        Some("open") => {
            let rows = msg["rows"].as_u64().unwrap_or(24) as u16;
            let cols = msg["cols"].as_u64().unwrap_or(80) as u16;
            // The pane's folder (a split keeps its pane's), else the folder the app was opened on
            // (--cwd: Explorer's "Open in Termindows") for the first pane, else the profile's, else home.
            static START_DIR_USED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            let start_dir = std::env::var_os("TERMINDOWS_START_DIR").filter(|_| !START_DIR_USED.swap(true, std::sync::atomic::Ordering::SeqCst));
            let cwd = msg["cwd"]
                .as_str()
                .map(std::path::PathBuf::from)
                .or_else(|| start_dir.map(std::path::PathBuf::from))
                .filter(|p| p.is_dir())
                .or_else(|| msg["dir"].as_str().map(|d| std::path::PathBuf::from(shell::expand(d))).filter(|p| p.is_dir()))
                .unwrap_or_else(shell::home);
            // The profile's command line; when its program is not there, the detected shell.
            let want = msg["cmd"].as_str().unwrap_or("").trim().to_string();
            let (shell, extra, note) = match (!want.is_empty()).then(|| shell::from_command(&want)).flatten() {
                Some((s, a)) => (s, a, None),
                None if want.is_empty() => (sh.clone(), vec![], None),
                None => {
                    // Not there, but the same shell (the Windows default `C:\msys64\...\zsh.exe`
                    // on another system): nothing worth saying.
                    let stem = shell::split_command(&shell::expand(&want)).first().map(|w| w.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase().trim_end_matches(".exe").to_string());
                    let note = (stem.as_deref() != Some(sh.name.as_str())).then(|| format!("{want}: not found, running {} instead", sh.path.display()));
                    (sh.clone(), vec![], note)
                }
            };
            let (mut args, env) = shell::launch(&shell);
            if shell.kind == shell::Kind::Other {
                args.extend(extra.into_iter().map(std::ffi::OsString::from));
            }
            send(proxy, json!({ "t": "opened", "sid": sid, "integrated": shell.kind != shell::Kind::Other, "name": shell.name, "note": note, "cwd": cwd.display().to_string() }));
            let sh = &shell;
            let spawn = pty::Spawn { program: &sh.path, args: &args, cwd: &cwd, env: &env, rows, cols };
            let (p1, p2) = (out.clone(), out.clone());
            let res = pty::Pty::spawn(
                &spawn,
                move |data| {
                    // TERMINDOWS_PTY_LOG=<file>: every byte the terminal receives (and, as `<`, sends), for debugging.
                    if let Some(path) = std::env::var_os("TERMINDOWS_PTY_LOG") {
                        use std::io::Write;
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                            let _ = writeln!(f, "[{sid}] {:?}", data);
                        }
                    }
                    remember_output(sid, &data);
                    p1(json!({ "t": "pty", "sid": sid, "data": data }).to_string());
                },
                move |code| {
                    PTYS.lock().unwrap().remove(&sid);
                    p2(json!({ "t": "exit", "sid": sid, "code": code }).to_string());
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
            if let Some(path) = std::env::var_os("TERMINDOWS_PTY_LOG") {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(f, "[{sid}] < {:?}", msg["data"].as_str().unwrap_or(""));
                }
            }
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

/// Ends every shell (the window is closing).
pub fn kill_all() {
    for (_, p) in PTYS.lock().unwrap().drain() {
        p.kill();
    }
}
