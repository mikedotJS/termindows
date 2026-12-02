//! The shell behind each pane: which one, how it is started, and the small integration that lets
//! the UI cut its output into command blocks.
//!
//! zsh starts as an interactive login shell with `ZDOTDIR` pointing at termindows' own startup
//! files. Each of them loads the user's file of the same name first (`~/.zshenv`, `~/.zprofile`,
//! `~/.zshrc`, `~/.zlogin`, or under the user's own `ZDOTDIR`), so plugins, aliases, functions,
//! options and the history file are the user's; the `.zshrc` then adds two hooks that print
//! private OSC marks around every command. bash gets the same through `--rcfile`.
//!
//! Windows: `C:\msys64\usr\bin\zsh.exe`, then MSYS2 bash, then Git for Windows bash, then `cmd`
//! (without integration). Elsewhere: zsh, then bash, then `sh`. `TERMINDOWS_SHELL` overrides it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Zsh,
    Bash,
    Other,
}

#[derive(Clone, Debug)]
pub struct Shell {
    pub path: PathBuf,
    pub kind: Kind,
    pub name: String,
}

pub fn find_shell() -> Shell {
    let mk = |p: PathBuf| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = match stem.as_str() {
            "zsh" => Kind::Zsh,
            "bash" => Kind::Bash,
            _ => Kind::Other,
        };
        Shell { kind, name: stem, path: p }
    };
    if let Ok(p) = std::env::var("TERMINDOWS_SHELL") {
        return mk(PathBuf::from(p));
    }
    let candidates: &[&str] = if cfg!(windows) {
        &[r"C:\msys64\usr\bin\zsh.exe", r"C:\msys64\usr\bin\bash.exe", r"C:\Program Files\Git\usr\bin\bash.exe", r"C:\Program Files\Git\bin\bash.exe"]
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

/// MSYS2/Git root (`C:\msys64`) for a shell in `<root>\usr\bin` or `<root>\bin`.
pub fn msys_root(shell: &Shell) -> Option<PathBuf> {
    if !cfg!(windows) || shell.kind == Kind::Other {
        return None;
    }
    let bin = shell.path.parent()?;
    let up = bin.parent()?;
    Some(if up.file_name().map(|n| n.eq_ignore_ascii_case("usr")).unwrap_or(false) { up.parent()?.to_path_buf() } else { up.to_path_buf() })
}

/// A path as the shell sees it → a path for the OS: `/c/x` → `C:\x`, `/home/u` → `C:\msys64\home\u`.
pub fn native_path(shell: &Shell, p: &str) -> PathBuf {
    if !cfg!(windows) {
        return PathBuf::from(p);
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && (b.len() == 2 || b[2] == b'/') {
        return PathBuf::from(format!("{}:\\{}", (b[1] as char).to_ascii_uppercase(), p.get(3..).unwrap_or("").replace('/', "\\")));
    }
    match (p.starts_with('/'), msys_root(shell)) {
        (true, Some(root)) => root.join(p.trim_start_matches('/').replace('/', "\\")),
        _ => PathBuf::from(p),
    }
}

/// `C:\x` → `/c/x`, the spelling MSYS2 programs read.
fn msys_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' {
        format!("/{}{}", (b[0] as char).to_ascii_lowercase(), &s[2..])
    } else {
        s
    }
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

/// Tab completion of a path argument: entries of the folder the word points into whose names
/// start with the rest of it, folders with a trailing `/`, sorted, hidden ones only on a leading dot.
pub fn complete(shell: &Shell, cwd: &Path, home: &Path, word: &str, dirs_only: bool) -> Vec<String> {
    let (dir, base) = match word.rfind('/') {
        Some(i) => (&word[..=i], &word[i + 1..]),
        None => ("", word),
    };
    let folder = if dir.is_empty() {
        cwd.to_path_buf()
    } else if let Some(rest) = dir.strip_prefix("~/") {
        home.join(rest)
    } else if dir.starts_with('/') {
        native_path(shell, dir)
    } else {
        cwd.join(dir)
    };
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

/// Command names on `PATH` (plus the shell's own bin folders on Windows), for highlighting and Tab.
/// The shell adds its builtins, aliases and functions through the `N` mark.
pub fn commands(shell: &Shell) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    let exts = [".exe", ".bat", ".cmd", ".com"];
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    if let Some(root) = msys_root(shell) {
        dirs.insert(0, root.join("usr").join("bin"));
        dirs.insert(0, root.join("bin"));
    }
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if cfg!(windows) {
                let low = name.to_lowercase();
                if let Some(x) = exts.iter().find(|x| low.ends_with(*x)) {
                    v.push(name[..name.len() - x.len()].to_string());
                    v.push(name.clone());
                }
            } else {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if std::fs::metadata(e.path()).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false) {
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

/// The last commands of a shell history file (zsh plain or extended format, bash), oldest first.
pub fn read_history(path: &Path, max: usize) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    // zsh "metafies" bytes 0x83..0xA2 as 0x83 followed by byte ^ 32.
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x83 && i + 1 < bytes.len() {
            raw.push(bytes[i + 1] ^ 32);
            i += 2;
        } else {
            raw.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let mut out: Vec<String> = vec![];
    let mut cont = false;
    for line in text.lines() {
        if cont {
            cont = line.ends_with('\\');
            continue;
        }
        if line.len() > 1 && line.starts_with('#') && line[1..].chars().all(|c| c.is_ascii_digit()) {
            continue; // bash timestamps
        }
        let cmd = match line.strip_prefix(": ") {
            Some(rest) => rest.split_once(';').map(|(_, c)| c).unwrap_or(rest),
            None => line,
        };
        // Multi-line commands are skipped: the line editor holds one line.
        cont = cmd.ends_with('\\');
        if !cont && !cmd.trim().is_empty() {
            out.push(cmd.to_string());
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut uniq: Vec<String> = out.into_iter().rev().filter(|c| seen.insert(c.clone())).take(max).collect();
    uniq.reverse();
    uniq
}

// ── Startup files ──

const ZSHENV: &str = r#"# termindows: load the user's zsh startup files from their own ZDOTDIR.
# The system zshrc's compinit can stop to ask about insecure directories; the integration runs
# compinit -u itself when the user's files did not.
skip_global_compinit=1
__tw_dir=$ZDOTDIR
ZDOTDIR=${TERMINDOWS_USER_ZDOTDIR:-$HOME}
[[ -r $ZDOTDIR/.zshenv ]] && builtin source $ZDOTDIR/.zshenv
TERMINDOWS_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$__tw_dir
"#;

const ZPROFILE: &str = r#"ZDOTDIR=$TERMINDOWS_USER_ZDOTDIR
[[ -r $ZDOTDIR/.zprofile ]] && builtin source $ZDOTDIR/.zprofile
TERMINDOWS_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$__tw_dir
"#;

const ZSHRC: &str = r#"ZDOTDIR=$TERMINDOWS_USER_ZDOTDIR
[[ -r $ZDOTDIR/.zshrc ]] && builtin source $ZDOTDIR/.zshrc
TERMINDOWS_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$__tw_dir

# termindows shell integration: marks where each command starts and ends.
zmodload zsh/datetime 2>/dev/null
typeset -g __tw_t0= __tw_names= __tw_hist=
__tw_mark() { builtin printf '\e]6973;%s\a' "$1" }
__tw_preexec() { __tw_t0=$EPOCHREALTIME; __tw_mark C }
__tw_precmd() {
  local c=$? ms=-1
  if [[ -n $__tw_t0 ]]; then
    ms=$(( (EPOCHREALTIME - __tw_t0) * 1000 )); ms=${ms%%.*}; __tw_t0=
  fi
  if [[ -z $__tw_hist ]]; then __tw_hist=1; __tw_mark "H;${HISTFILE}"; fi
  local names="${(j: :)${(k)aliases}} ${(j: :)${(k)functions}} ${(j: :)${(k)builtins}} ${(j: :)${(k)reswords}}"
  if [[ $names != $__tw_names ]]; then __tw_names=$names; __tw_mark "N;$names"; fi
  __tw_mark "D;$c;$ms;$HOME;$PWD"
}
# termindows draws the prompt; zsh's own is empty, so its line editor's cursor marks where a
# command's output ends (whatever order the terminal delivers bytes in).
__tw_noprompt() { PS1= RPS1= RPROMPT= }
__tw_noprompt
# Lines arrive as a bracketed paste: no paste highlighting.
zle_highlight=(${zle_highlight:#paste:*} paste:none)
precmd_functions=(__tw_precmd ${precmd_functions:#__tw_precmd})
preexec_functions=(${preexec_functions:#__tw_preexec} __tw_preexec)
precmd_functions+=(__tw_noprompt)

# Tab in termindows: zsh's own completion system (compsys) runs on the line termindows sends,
# with compadd capturing the matches instead of inserting them; they go back in a mark.
(( ${+functions[compdef]} )) || { autoload -Uz compinit && compinit -u -d "${TMPDIR:-/tmp}/.termindows-zcompdump-${UID:-0}" }
__tw_complete() {
  typeset -ga __tw_hits
  __tw_hits=()
  compadd() {
    if [[ ${@[1,(i)(-|--)]} == *-(O|A|D)\ * ]]; then builtin compadd "$@"; return $?; fi
    local -a __h apre hpre hsuf asuf
    builtin compadd -A __h "$@"
    (( $#__h )) || return 1
    zparseopts -E P:=apre p:=hpre S:=asuf s:=hsuf
    local i d
    for i in {1..$#__h}; do
      d=
      [[ -z ${hsuf[2]}${asuf[2]} && -d ${${hpre[2]}/#\~/$HOME}$__h[$i] ]] && d=/
      __tw_hits+=("$IPREFIX${apre[2]}${hpre[2]}$__h[$i]$d${hsuf[2]}${asuf[2]}")
    done
  }
  zle complete-word
  unfunction compadd
  BUFFER= CURSOR=0
  __tw_mark "M;${(pj:\x1f:)${(u)__tw_hits}}"
}
zle -N __tw_complete
bindkey '\e[6973~' __tw_complete
"#;

const ZLOGIN: &str = r#"ZDOTDIR=$TERMINDOWS_USER_ZDOTDIR
[[ -r $ZDOTDIR/.zlogin ]] && builtin source $ZDOTDIR/.zlogin
unset __tw_dir
"#;

const BASHRC: &str = r#"# termindows: the user's bash startup files, then the shell integration.
[ -r ~/.bashrc ] && . ~/.bashrc
__tw_mark() { builtin printf '\e]6973;%s\a' "$1"; }
__tw_t0=
__tw_names=
__tw_hist=
__tw_precmd() {
  local c=$? ms=-1
  if [ -n "$__tw_t0" ] && [ -n "$EPOCHREALTIME" ]; then
    local now=${EPOCHREALTIME/[.,]/} t0=${__tw_t0/[.,]/}; ms=$(( (10#$now - 10#$t0) / 1000 )); __tw_t0=
  fi
  if [ -z "$__tw_hist" ]; then __tw_hist=1; __tw_mark "H;${HISTFILE}"; fi
  local names; names="$(compgen -a; compgen -A function; compgen -b; compgen -k)"; names=${names//$'\n'/ }
  if [ "$names" != "$__tw_names" ]; then __tw_names=$names; __tw_mark "N;$names"; fi
  __tw_mark "D;$c;$ms;$HOME;$PWD"
}
PROMPT_COMMAND="__tw_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND};PS1="
trap '[ -z "$__tw_t0" ] && [ "$BASH_COMMAND" != "__tw_precmd" ] && { __tw_t0=${EPOCHREALTIME:-1}; __tw_mark C; }' DEBUG
"#;

/// Writes the startup files and returns how to start the shell: arguments and extra environment.
pub fn launch(shell: &Shell) -> (Vec<OsString>, Vec<(OsString, OsString)>) {
    let mut env: Vec<(OsString, OsString)> = vec![
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("TERM_PROGRAM".into(), "termindows".into()),
        ("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into()),
    ];
    if cfg!(windows) && shell.kind != Kind::Other {
        // Start in the folder we give, not in $HOME (MSYS2's login profile cds otherwise).
        env.push(("CHERE_INVOKING".into(), "1".into()));
        // Keep the Windows PATH after MSYS2's login profile (git, node, cargo… as in any terminal).
        env.push(("MSYS2_PATH_TYPE".into(), "inherit".into()));
        // A shell started from a GUI app does not get its own bin folders on PATH. Claude Code's
        // Windows installer puts `claude` in %USERPROFILE%\.local\bin, which a PATH read before
        // that install (this app's) would miss.
        if let Some(root) = msys_root(shell) {
            let rest = std::env::var_os("PATH").unwrap_or_default();
            let local_bin = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".local").join("bin")).filter(|d| d.is_dir());
            let dirs = [root.join("usr").join("bin"), root.join("bin")].into_iter().chain(local_bin).chain(std::env::split_paths(&rest));
            if let Ok(p) = std::env::join_paths(dirs) {
                env.push(("PATH".into(), p));
            }
            // Claude Code on Windows runs its commands in Git Bash; without Git for Windows,
            // MSYS2's bash does the same job.
            let git_bash = Path::new(r"C:\Program Files\Git\bin\bash.exe");
            if std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").is_none() && !git_bash.exists() && root.join("usr").join("bin").join("bash.exe").exists() {
                env.push(("CLAUDE_CODE_GIT_BASH_PATH".into(), root.join("usr").join("bin").join("bash.exe").into()));
            }
        }
    }
    let dir = std::env::temp_dir().join(format!("termindows-{}", env!("CARGO_PKG_VERSION")));
    let shell_dir = |p: &Path| -> OsString { if cfg!(windows) { msys_path(p).into() } else { p.as_os_str().to_owned() } };
    match shell.kind {
        Kind::Zsh => {
            let zd = dir.join("zsh");
            let _ = std::fs::create_dir_all(&zd);
            for (name, body) in [(".zshenv", ZSHENV), (".zprofile", ZPROFILE), (".zshrc", ZSHRC), (".zlogin", ZLOGIN)] {
                let _ = std::fs::write(zd.join(name), body);
            }
            if let Some(user) = std::env::var_os("ZDOTDIR") {
                env.push(("TERMINDOWS_USER_ZDOTDIR".into(), user));
            }
            env.push(("ZDOTDIR".into(), shell_dir(&zd)));
            (vec!["-l".into(), "-i".into()], env)
        }
        Kind::Bash => {
            let bd = dir.join("bash");
            let _ = std::fs::create_dir_all(&bd);
            let rc = bd.join("bashrc");
            let _ = std::fs::write(&rc, BASHRC);
            (vec!["--rcfile".into(), shell_dir(&rc), "-i".into()], env)
        }
        Kind::Other => (vec![], env),
    }
}

/// `zsh --version` and friends, for the welcome line.
pub fn version(shell: &Shell) -> String {
    if shell.kind == Kind::Other {
        return shell.name.clone();
    }
    let mut cmd = std::process::Command::new(&shell.path);
    cmd.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.split(" (").next().unwrap_or(l).replace("GNU bash, version ", "bash ").trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| shell.name.clone())
}

/// `%NAME%` (Windows) and `$NAME` / `${NAME}` (POSIX) expanded from the environment, and a
/// leading `~` as the home folder: what a profile's command line and starting folder may hold.
pub fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['%', '$']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let (name, used) = if let Some(t) = tail.strip_prefix('%') {
            match t.find('%') {
                Some(j) if j > 0 => (&t[..j], j + 2),
                _ => ("", 0),
            }
        } else if let Some(t) = tail.strip_prefix("${") {
            match t.find('}') {
                Some(j) => (&t[..j], j + 3),
                None => ("", 0),
            }
        } else {
            let t = &tail[1..];
            let j = t.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(t.len());
            (&t[..j], j + 1)
        };
        match (used, std::env::var(name)) {
            (n, Ok(v)) if n > 0 && !name.is_empty() => {
                out.push_str(&v);
                rest = &tail[n..];
            }
            _ => {
                out.push_str(&tail[..1]);
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    if out == "~" || out.starts_with("~/") || out.starts_with("~\\") {
        out = format!("{}{}", home().display(), &out[1..]);
    }
    out
}

/// Splits a command line into words; double quotes group a word (Windows style).
pub fn split_command(s: &str) -> Vec<String> {
    let (mut words, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    words.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(cur);
    }
    words
}

/// The program a command names: a path, or a name looked up in PATH (with `.exe` on Windows).
pub fn which(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    let found = |base: &Path| exts.iter().map(|e| PathBuf::from(format!("{}{e}", base.display()))).find(|c| c.is_file());
    if p.components().count() > 1 || p.is_absolute() {
        return found(p);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).find_map(|d| found(&d.join(name)))
}

/// A profile's command line as a shell to start: the program and the arguments after it. zsh and
/// bash get termindows' integration (their own arguments are replaced by the login ones it needs).
/// `pwsh` falls back to Windows PowerShell when PowerShell 7 is not installed.
pub fn from_command(cmdline: &str) -> Option<(Shell, Vec<String>)> {
    let words = split_command(&expand(cmdline));
    let (first, args) = words.split_first()?;
    let path = which(first).or_else(|| {
        let stem = Path::new(first).file_stem()?.to_string_lossy().to_lowercase();
        (cfg!(windows) && stem == "pwsh").then(|| which("powershell.exe")).flatten()
    })?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = match stem.as_str() {
        "zsh" => Kind::Zsh,
        "bash" => Kind::Bash,
        _ => Kind::Other,
    };
    Some((Shell { kind, name: stem, path }, args.to_vec()))
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn command_lines() {
        assert_eq!(split_command(r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#), vec![r"C:\Program Files\PowerShell\7\pwsh.exe", "-NoLogo"]);
        assert_eq!(split_command("  zsh   -l "), vec!["zsh", "-l"]);
        std::env::set_var("TW_TEST_DIR", "/x/y");
        assert_eq!(expand("%TW_TEST_DIR%/a"), "/x/y/a");
        assert_eq!(expand("$TW_TEST_DIR/a ${TW_TEST_DIR}"), "/x/y/a /x/y");
        assert_eq!(expand("100% sure"), "100% sure");
        assert!(expand("~/p").starts_with(&home().display().to_string()));
        let (sh, args) = from_command("sh -c true").unwrap();
        assert_eq!((sh.kind, args), (Kind::Other, vec!["-c".to_string(), "true".to_string()]));
        assert!(from_command("no-such-program-xyz").is_none());
    }
}
