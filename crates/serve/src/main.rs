//! termindows-serve: serves the termindows web build and connects each browser tab to a real
//! shell (std only).
//!
//! Usage: `termindows-serve [DIR] [PORT]` (defaults: `dist`, `8080`). It prints the address to
//! open, which carries a random token. A page opened with that token runs on a real shell: the
//! server starts `termindows-host` (next to this program, or `TERMINDOWS_HOST`) for the tab,
//! forwards the page's messages to it (`POST /host`) and its answers to the page
//! (`GET /host/events`, server-sent events). Without the token the files are served but no shell
//! is reachable: a shell must not be open to any web page the browser happens to visit.

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Maps a request path onto `root`, refusing anything that would leave it.
fn resolve(root: &Path, url_path: &str) -> Option<PathBuf> {
    let path = url_path.split(['?', '#']).next().unwrap_or("/");
    let mut out = root.to_path_buf();
    for comp in Path::new(path.trim_start_matches('/')).components() {
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.is_dir() {
        out.push("index.html");
    }
    Some(out)
}

/// A random hex string (std's hasher keys are random per process).
fn random_hex() -> String {
    let mut s = String::new();
    for i in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i ^ std::process::id() as u64);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        s += &format!("{:016x}", h.finish());
    }
    s
}

static TOKEN: OnceLock<String> = OnceLock::new();
static PORT: OnceLock<String> = OnceLock::new();

/// One browser tab's shell host.
struct Conn {
    child: Child,
    stdin: ChildStdin,
    stdout: Option<ChildStdout>,
}
fn conns() -> &'static Mutex<HashMap<String, Arc<Mutex<Conn>>>> {
    static C: OnceLock<Mutex<HashMap<String, Arc<Mutex<Conn>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn host_program() -> PathBuf {
    if let Some(p) = std::env::var_os("TERMINDOWS_HOST") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().unwrap_or_default();
    exe.with_file_name(if cfg!(windows) { "termindows-host.exe" } else { "termindows-host" })
}

/// The tab's host, started on first use (its first message or its event stream, whichever
/// comes first).
fn conn(id: &str) -> std::io::Result<Arc<Mutex<Conn>>> {
    let mut all = conns().lock().unwrap();
    if let Some(c) = all.get(id) {
        return Ok(c.clone());
    }
    let mut child = Command::new(host_program()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()?;
    let c = Arc::new(Mutex::new(Conn { stdin: child.stdin.take().unwrap(), stdout: child.stdout.take(), child }));
    all.insert(id.to_string(), c.clone());
    Ok(c)
}

fn drop_conn(id: &str) {
    if let Some(c) = conns().lock().unwrap().remove(id) {
        let mut c = c.lock().unwrap();
        let _ = c.child.kill();
        let _ = c.child.wait();
    }
}

fn query<'a>(target: &'a str, key: &str) -> Option<&'a str> {
    target.split_once('?')?.1.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

/// The token is right, and the request comes from this server's own pages (a browser sends the
/// Origin of the page making a cross-site request; this one must be ours).
fn allowed(target: &str, origin: Option<&str>) -> bool {
    let token_ok = query(target, "token") == TOKEN.get().map(String::as_str);
    let port = PORT.get().map(String::as_str).unwrap_or("");
    let origin_ok = origin.map(|o| o == format!("http://127.0.0.1:{port}") || o == format!("http://localhost:{port}")).unwrap_or(true);
    token_ok && origin_ok
}

fn plain(stream: &mut TcpStream, status: &str, body: &[u8], ctype: &str, head_only: bool) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes());
    if !head_only {
        let _ = stream.write_all(body);
    }
}

/// `GET /host/events`: the host's messages, one server-sent event each, until the tab goes.
fn events(mut stream: TcpStream, id: String) {
    let c = match conn(&id) {
        Ok(c) => c,
        Err(e) => return plain(&mut stream, "500 Internal Server Error", format!("cannot start {}: {e}", host_program().display()).as_bytes(), "text/plain", false),
    };
    let Some(out) = c.lock().unwrap().stdout.take() else {
        return plain(&mut stream, "409 Conflict", b"already streaming", "text/plain", false);
    };
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n");
    // A comment every few seconds: when the tab is gone the write fails and the shell is ended.
    if let Ok(mut ping) = stream.try_clone() {
        let id = id.clone();
        thread::spawn(move || loop {
            thread::sleep(std::time::Duration::from_secs(5));
            if ping.write_all(b": ping\n\n").is_err() {
                drop_conn(&id);
                return;
            }
        });
    }
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        if stream.write_all(format!("data: {line}\n\n").as_bytes()).is_err() {
            break;
        }
    }
    drop_conn(&id);
}

fn respond(mut stream: TcpStream, root: &Path) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let (mut len, mut origin) = (0usize, None::<String>);
    let mut line = String::new();
    while reader.read_line(&mut line).map(|n| n > 2).unwrap_or(false) {
        let l = line.trim_end();
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().unwrap_or(0),
                "origin" => origin = Some(v.trim().to_string()),
                _ => {}
            }
        }
        line.clear();
    }
    let mut parts = request_line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/").to_string());
    let path = target.split('?').next().unwrap_or("");
    if path == "/host" || path == "/host/events" {
        if !allowed(&target, origin.as_deref()) {
            return plain(&mut stream, "403 Forbidden", b"forbidden", "text/plain", false);
        }
        let Some(id) = query(&target, "c").filter(|c| !c.is_empty() && c.len() <= 64).map(str::to_string) else {
            return plain(&mut stream, "400 Bad Request", b"no connection id", "text/plain", false);
        };
        if method == "GET" && path == "/host/events" {
            return events(stream, id);
        }
        if method == "POST" && path == "/host" {
            let mut body = vec![0u8; len.min(16 << 20)];
            if reader.read_exact(&mut body).is_err() {
                return plain(&mut stream, "400 Bad Request", b"short body", "text/plain", false);
            }
            let ok = conn(&id).map(|c| {
                let mut c = c.lock().unwrap();
                let mut text = String::from_utf8_lossy(&body).to_string();
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                c.stdin.write_all(text.as_bytes()).and_then(|_| c.stdin.flush()).is_ok()
            });
            return match ok {
                Ok(true) => plain(&mut stream, "204 No Content", b"", "text/plain", false),
                _ => plain(&mut stream, "502 Bad Gateway", b"host gone", "text/plain", false),
            };
        }
        return plain(&mut stream, "405 Method Not Allowed", b"method not allowed", "text/plain", false);
    }
    match (method, resolve(root, &target)) {
        ("GET" | "HEAD", Some(p)) => match fs::read(&p) {
            Ok(bytes) => plain(&mut stream, "200 OK", &bytes, content_type(&p), method == "HEAD"),
            Err(_) => plain(&mut stream, "404 Not Found", b"not found", "text/plain", false),
        },
        ("GET" | "HEAD", None) => plain(&mut stream, "403 Forbidden", b"forbidden", "text/plain", false),
        _ => plain(&mut stream, "405 Method Not Allowed", b"method not allowed", "text/plain", false),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().unwrap_or_else(|| "dist".into()));
    let port = args.next().unwrap_or_else(|| "8080".into());
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).expect("cannot bind port");
    let token = TOKEN.get_or_init(|| std::env::var("TERMINDOWS_TOKEN").unwrap_or_else(|_| random_hex())).clone();
    PORT.get_or_init(|| port.clone());
    eprintln!("termindows: serving {} on http://127.0.0.1:{port}", root.display());
    eprintln!("termindows: open http://127.0.0.1:{port}/?token={token} (a real shell for each tab)");
    for stream in listener.incoming().flatten() {
        let root = root.clone();
        thread::spawn(move || respond(stream, &root));
    }
}
