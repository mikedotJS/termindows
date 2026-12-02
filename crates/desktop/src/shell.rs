//! The real shell behind the UI: runs each command line in zsh (or the best shell available),
//! streams its output back, tracks the working directory and the git branch.
//!
//! Windows: `C:\msys64\usr\bin\zsh.exe`, then MSYS2 bash, then Git for Windows bash, then `cmd`.
//! Elsewhere: zsh, then bash, then `sh`. `TERMINDOWS_SHELL` overrides the choice.

use serde_json::{json, Value};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Shell {
    pub path: PathBuf,
    /// `cmd.exe` takes `/C`, POSIX shells take `-c`.
    pub is_cmd: bool,
    pub name: String,
}

pub fn find_shell() -> Shell {
    let mk = |p: PathBuf| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        Shell { is_cmd: stem == "cmd", name: stem, path: p }
    };
    if let Ok(p) = std::env::var("TERMINDOWS_SHELL") {
        return mk(PathBuf::from(p));
    }
    let candidates: &[&str] = if cfg!(windows) {
        &[r"C:\msys64\usr\bin\zsh.exe", r"C:\msys64\usr\bin\bash.exe", r"C:\Program Files\Git\bin\bash.exe"]
    } else {
        &["/usr/bin/zsh", "/bin/zsh", "/usr/local/bin/zsh", "/opt/homebrew/bin/zsh", "/bin/bash", "/usr/bin/bash"]
    };
    for c in candidates {
        if Path::new(c).exists() {
            return mk(PathBuf::from(c));
        }
    }
    if cfg!(windows) {
        mk(PathBuf::from(std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into())))
    } else {
        mk(PathBuf::from("/bin/sh"))
    }
}

pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Path as the prompt shows it, as components: `["~", ...]` under home, else `["/", ...]`
/// (`C:\x` becomes `/c/x`, the MSYS2 spelling).
pub fn display(p: &Path, home: &Path) -> Vec<String> {
    if let Ok(rest) = p.strip_prefix(home) {
        let mut v = vec!["~".to_string()];
        v.extend(rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()));
        return v;
    }
    let mut v = vec!["/".to_string()];
    for c in p.components() {
        match c {
            Component::Prefix(pre) => {
                let s = pre.as_os_str().to_string_lossy().to_lowercase();
                v.push(s.trim_end_matches(':').trim_start_matches(r"\\?\").trim_end_matches(':').to_string());
            }
            Component::RootDir | Component::CurDir => {}
            other => v.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    v
}

/// Current branch from `.git/HEAD` (walking up), or the short commit when detached.
pub fn git_branch(cwd: &Path) -> Option<String> {
    for dir in cwd.ancestors() {
        let dot = dir.join(".git");
        let head = if dot.is_dir() {
            dot.join("HEAD")
        } else if dot.is_file() {
            let s = std::fs::read_to_string(&dot).ok()?;
            let g = s.trim().strip_prefix("gitdir:")?.trim();
            let gp = PathBuf::from(g);
            (if gp.is_absolute() { gp } else { dir.join(gp) }).join("HEAD")
        } else {
            continue;
        };
        let h = std::fs::read_to_string(head).ok()?;
        let h = h.trim();
        return Some(match h.strip_prefix("ref: refs/heads/") {
            Some(b) => b.to_string(),
            None => h.chars().take(7).collect(),
        });
    }
    None
}

/// Resolves a `cd` argument: `~`, `~/x`, `/c/x` (MSYS2), absolute or relative.
fn cd_target(arg: &str, cwd: &Path, home: &Path) -> PathBuf {
    let a = arg.trim().trim_matches(|c| c == '"' || c == '\'');
    if a.is_empty() || a == "~" {
        return home.to_path_buf();
    }
    if let Some(r) = a.strip_prefix("~/") {
        return home.join(r);
    }
    if cfg!(windows) {
        let b = a.as_bytes();
        if b.len() >= 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && (b.len() == 2 || b[2] == b'/') {
            return PathBuf::from(format!("{}:\\{}", (b[1] as char).to_ascii_uppercase(), a.get(3..).unwrap_or("").replace('/', "\\")));
        }
    }
    let p = PathBuf::from(a);
    if p.is_absolute() { p } else { cwd.join(p) }
}

/// `PATH` for commands: on Windows, an MSYS2 or Git shell started from a GUI app does not get its
/// own `usr\bin` (ls, git, grep…), so its folder goes first, as a login shell would put it.
fn child_path(shell: &Shell) -> Option<std::ffi::OsString> {
    if !cfg!(windows) || shell.is_cmd {
        return None;
    }
    let dir = shell.path.parent()?.to_path_buf();
    let rest = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(dir).chain(std::env::split_paths(&rest))).ok()
}

/// Command names the shell can run: executables on `PATH` plus the usual builtins and keywords.
/// The UI uses it to underline unknown commands as you type, like zsh-syntax-highlighting.
pub fn commands(shell: &Shell) -> Vec<String> {
    let mut v: Vec<String> = [
        "alias", "bg", "bindkey", "break", "builtin", "case", "cd", "command", "continue", "declare", "dirs", "disown", "do", "done", "echo", "elif", "else", "esac",
        "eval", "exec", "exit", "export", "false", "fc", "fg", "fi", "for", "function", "functions", "getopts", "hash", "history", "if", "jobs", "kill", "let",
        "local", "popd", "print", "printf", "pushd", "pwd", "read", "readonly", "return", "set", "setopt", "shift", "source", "test", "then", "time", "trap",
        "true", "type", "typeset", "ulimit", "umask", "unalias", "unset", "unsetopt", "until", "wait", "whence", "where", "which", "while", ".", "[", "[[",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let exts = [".exe", ".bat", ".cmd", ".com"];
    let path = child_path(shell).or_else(|| std::env::var_os("PATH")).unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if cfg!(windows) {
                let low = name.to_lowercase();
                if let Some(x) = exts.iter().find(|x| low.ends_with(*x)) {
                    v.push(name[..name.len() - x.len()].to_string());
                }
                v.push(name);
            } else {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if e.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false) {
                        v.push(name);
                    }
                }
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Tab completion of a path argument: entries of the folder the word points into whose names
/// start with the rest of it, folders with a trailing `/`, sorted, hidden ones only on a leading dot.
pub fn complete(cwd: &Path, home: &Path, word: &str, dirs_only: bool) -> Vec<String> {
    let (dir, base) = match word.rfind('/') {
        Some(i) => (&word[..=i], &word[i + 1..]),
        None => ("", word),
    };
    let folder = if dir.is_empty() { cwd.to_path_buf() } else { cd_target(dir, cwd, home) };
    let Ok(rd) = std::fs::read_dir(&folder) else { return vec![] };
    let mut v: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with(base) || (name.starts_with('.') && !base.starts_with('.')) {
                return None;
            }
            let is_dir = e.path().is_dir();
            if dirs_only && !is_dir {
                return None;
            }
            Some(format!("{dir}{name}{}", if is_dir { "/" } else { "" }))
        })
        .collect();
    v.sort();
    v.truncate(200);
    v
}

/// What the host reports for a directory: the real path, its display form and the branch.
pub fn place(p: &Path, home: &Path) -> Value {
    json!({ "cwd": p.to_string_lossy(), "disp": display(p, home), "branch": git_branch(p) })
}

/// Runs one command line. `out` receives output chunks as they come; the return value is the
/// final report (`code`, `ms` and, after `cd`, the new place).
pub fn run(shell: &Shell, home: &Path, cwd: &Path, line: &str, run_id: Option<u64>, mut out: impl FnMut(String) + Send + 'static) -> Value {
    let t0 = Instant::now();
    let trimmed = line.trim();
    let first = trimmed.split_whitespace().next().unwrap_or("");
    if first == "cd" {
        let arg = trimmed[2..].trim();
        let target = cd_target(arg, cwd, home);
        return match target.canonicalize() {
            Ok(p) if p.is_dir() => {
                let p = strip_verbatim(p);
                let mut v = place(&p, home);
                v["code"] = json!(0);
                v["ms"] = json!(t0.elapsed().as_millis() as u64);
                v
            }
            _ => {
                out(format!("cd: no such file or directory: {arg}\n"));
                json!({ "code": 1, "ms": t0.elapsed().as_millis() as u64 })
            }
        };
    }
    let mut cmd = Command::new(&shell.path);
    if shell.is_cmd {
        cmd.arg("/C").arg(line);
    } else {
        cmd.arg("-c").arg(line);
    }
    if let Some(path) = child_path(shell) {
        cmd.env("PATH", path);
    }
    cmd.current_dir(cwd)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env("CLICOLOR", "1")
        .env("CLICOLOR_FORCE", "1")
        .env("FORCE_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashes
    }
    #[cfg(unix)]
    {
        // Its own process group, so Ctrl+C can stop the whole pipeline.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            out(format!("termindows: cannot start {}: {e}\n", shell.path.display()));
            return json!({ "code": 127, "ms": t0.elapsed().as_millis() as u64 });
        }
    };
    if let Some(id) = run_id {
        RUNNING.lock().unwrap().insert(id, child.id());
    }
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = vec![];
    for stream in [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)].into_iter().flatten() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut stream = stream;
            let mut buf = [0u8; 8192];
            let mut pending: Vec<u8> = vec![];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                pending.extend_from_slice(&buf[..n]);
                // Send only complete UTF-8; keep a split multi-byte character for the next read.
                let cut = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    Err(_) => pending.len(),
                };
                let chunk: Vec<u8> = pending.drain(..cut).collect();
                let _ = tx.send(String::from_utf8_lossy(&chunk).into_owned());
            }
            if !pending.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&pending).into_owned());
            }
        }));
    }
    drop(tx);
    for chunk in rx {
        out(chunk);
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait().ok();
    let killed = run_id.map(|id| RUNNING.lock().unwrap().remove(&id) == Some(u32::MAX)).unwrap_or(false);
    let code = if killed { 130 } else { status.and_then(|s| s.code()).unwrap_or(130) };
    json!({ "code": code, "ms": t0.elapsed().as_millis() as u64, "branch": git_branch(cwd) })
}

/// Running commands by id → process id (`u32::MAX` once Ctrl+C stopped it).
static RUNNING: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u64, u32>>> = std::sync::LazyLock::new(Default::default);

/// Ctrl+C: stops the command's whole process tree.
pub fn kill(id: u64) {
    let pid = {
        let mut running = RUNNING.lock().unwrap();
        match running.get_mut(&id) {
            Some(p) if *p != u32::MAX => std::mem::replace(p, u32::MAX),
            _ => return,
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).creation_flags(0x0800_0000).status();
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill").args(["-TERM", "--", &format!("-{pid}")]).status();
    }
}

/// `C:\x` instead of `\\?\C:\x` after `canonicalize` on Windows.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}
