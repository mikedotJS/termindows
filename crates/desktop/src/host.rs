//! The host side of the terminal: one pseudo-terminal per pane, driven by JSON messages from the
//! UI and answering with JSON messages for it. The desktop app routes them through the WebView's
//! IPC; `termindows-host` (src/bin) speaks the same protocol over stdin/stdout, for tests.

use crate::{config, pty, setup, shell};
use serde_json::{json, Value};
use std::sync::Arc;

/// Where messages for the page go.
pub type Sender = Arc<dyn Fn(String) + Send + Sync>;

/// The panes' pseudo-terminals, by session id.
pub static PTYS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u64, std::sync::Arc<pty::Pty>>>> = std::sync::LazyLock::new(Default::default);
static SHELL: std::sync::LazyLock<shell::Shell> = std::sync::LazyLock::new(shell::find_shell);

/// JSON messages from the page:
/// `init`, `open {sid,rows,cols,cwd}`, `write {sid,data}`, `resize {sid,rows,cols}`, `close {sid}`,
/// `place {sid,pwd}` (branch and OS path of the shell's folder), `hist {sid,path}`, `complete {..}`.
/// What the host is doing now (message kind, since when): for the freeze report.
static BUSY: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);
/// Each terminal's recent traffic, both ways, for reports: (when, sent to the program?, text).
type Traffic = std::collections::VecDeque<(std::time::Instant, bool, String)>;
static RECENT: std::sync::Mutex<Option<std::collections::HashMap<u64, Traffic>>> = std::sync::Mutex::new(None);
const RECENT_MAX: usize = 64 * 1024;

fn remember(sid: u64, to_program: bool, data: &str) {
    let mut r = RECENT.lock().unwrap();
    let q = r.get_or_insert_with(std::collections::HashMap::new).entry(sid).or_default();
    q.push_back((std::time::Instant::now(), to_program, data.to_string()));
    let mut total: usize = q.iter().map(|c| c.2.len()).sum();
    while total > RECENT_MAX && q.len() > 1 {
        total -= q.pop_front().map(|c| c.2.len()).unwrap_or(0);
    }
}

/// Milliseconds the host has been on its current message (0 when idle).
#[allow(dead_code)] // the window's watchdog uses it; termindows-host has no watchdog
pub fn busy_ms() -> u64 {
    BUSY.lock().unwrap().as_ref().map(|(_, t)| t.elapsed().as_millis() as u64).unwrap_or(0)
}

/// Where freeze and error reports go: `%LOCALAPPDATA%\Termindows\logs` (Windows),
/// `$XDG_STATE_HOME/termindows/logs` or the temp folder elsewhere.
pub fn log_dir() -> std::path::PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Termindows")
    } else {
        std::env::var_os("XDG_STATE_HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("termindows")
    };
    base.join("logs")
}

/// Writes `<kind>-<seconds>.log` in [`log_dir`]: what happened, then the host's state and each
/// terminal's last output.
pub fn write_log(kind: &str, what: &str) -> std::path::PathBuf {
    let d = log_dir();
    let _ = std::fs::create_dir_all(&d);
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let f = d.join(format!("{kind}-{secs}.log"));
    let _ = std::fs::write(&f, format!("Termindows {} {what}\n{}", env!("CARGO_PKG_VERSION"), diagnostics()));
    eprintln!("termindows: {kind} report written to {}", f.display());
    f
}

/// What the host is doing, and each terminal's last output.
pub fn diagnostics() -> String {
    let mut s = String::new();
    match &*BUSY.lock().unwrap() {
        Some((what, since)) => s += &format!("host busy with '{what}' for {:.1} s\n", since.elapsed().as_secs_f64()),
        None => s += "host idle\n",
    }
    s += &format!("terminals: {:?}\n", PTYS.lock().map(|p| p.keys().copied().collect::<Vec<_>>()).unwrap_or_default());
    if let Some(r) = &*RECENT.lock().unwrap() {
        let now = std::time::Instant::now();
        for (sid, q) in r {
            s += &format!("\n--- terminal {sid}: recent traffic (seconds ago; '<<' from the program, '>>' to it) ---\n");
            for (t, to, data) in q {
                s += &format!("{:>8.3} {} {:?}\n", now.duration_since(*t).as_secs_f64(), if *to { ">>" } else { "<<" }, data);
            }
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
            // The page was reloaded (after an error): its old terminals have no window any more.
            if !PTYS.lock().unwrap().is_empty() {
                kill_all();
            }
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
        Some("ui-panic") => {
            write_log("error", &format!("UI error: {}", msg["msg"].as_str().unwrap_or("?")));
        }
        Some("report") => {
            let f = write_log("report", &format!("report asked for from the window\n{}", msg["ui"].as_str().unwrap_or("")));
            send(proxy, json!({ "t": "report-saved", "path": f.display().to_string() }));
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
                    remember(sid, false, &data);
                    p1(json!({ "t": "pty", "sid": sid, "data": data }).to_string());
                },
                move |code| {
                    PTYS.lock().unwrap().remove(&sid);
                    p2(json!({ "t": "exit", "sid": sid, "code": code }).to_string());
                },
            );
            match res {
                Ok(p) => {
                    PTYS.lock().unwrap().insert(sid, std::sync::Arc::new(p));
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
            // What was typed is masked (it may be a password); answers to the program's queries
            // and control keys are kept as they are.
            let data = msg["data"].as_str().unwrap_or("");
            let mask = |t: &str| -> String { t.chars().map(|c| if c.is_control() { c } else { '·' }).collect() };
            let shown = match data.strip_prefix("\x1b[200~") {
                Some(paste) => format!("\x1b[200~{}", mask(paste)),
                None if data.starts_with('\x1b') => data.to_string(),
                None => mask(data),
            };
            remember(sid, true, &shown);
            let p = PTYS.lock().unwrap().get(&sid).cloned();
            if let Some(p) = p {
                p.write(msg["data"].as_str().unwrap_or("").as_bytes());
            }
        }
        Some("resize") => {
            // Never holding the terminals' lock while ConPTY works.
            let p = PTYS.lock().unwrap().get(&sid).cloned();
            if let Some(p) = p {
                p.resize(msg["rows"].as_u64().unwrap_or(24) as u16, msg["cols"].as_u64().unwrap_or(80) as u16);
            }
        }
        Some("close") => {
            // Off the host's thread, and without holding the terminals' lock: ending a program
            // and its pseudo console may take a moment, and keys for the other tabs go on.
            let p = PTYS.lock().unwrap().remove(&sid);
            if let Some(p) = p {
                std::thread::spawn(move || p.kill());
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
    let all: Vec<_> = PTYS.lock().unwrap().drain().map(|(_, p)| p).collect();
    for p in all {
        p.kill();
    }
}
