//! The setup wizard's real side: what is on this PC, and the steps it runs.
//!
//! `setup-detect` answers with what was found (shell, git, PowerShell with its history and
//! aliases, VS Code, Claude Code, oh-my-zsh). `setup-run` runs the chosen steps one after the
//! other on a thread, reporting each (`setup-task`: run / done / fail) and then `setup-done`.
//! Shell work goes through the user's own shell (`-l -c`), so it lands in the same $HOME the
//! terminal uses (MSYS2's on Windows).

use crate::shell::{self, Shell};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const BEGIN: &str = "# >>> termindows setup >>>";
const END: &str = "# <<< termindows setup <<<";

#[cfg(windows)]
fn hidden(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn hidden(c: &mut Command) -> &mut Command {
    c
}

/// First line of `<program> --version`, if the program runs.
fn version_of(program: &str, arg: &str) -> Option<String> {
    let path = shell::which(program)?;
    let out = hidden(Command::new(path).arg(arg).stdin(Stdio::null())).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

/// PSReadLine's history file and the PowerShell profiles (7 and Windows PowerShell).
fn ps_files() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut hist = vec![];
    let mut prof = vec![];
    if cfg!(windows) {
        if let Some(a) = env("APPDATA") {
            hist.push(a.join(r"Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt"));
        }
        let mut docs: Vec<PathBuf> = vec![];
        if let Some(h) = env("USERPROFILE") {
            docs.push(h.join("Documents"));
        }
        if let Some(o) = env("OneDrive") {
            docs.push(o.join("Documents"));
        }
        for d in docs {
            prof.push(d.join(r"PowerShell\Microsoft.PowerShell_profile.ps1"));
            prof.push(d.join(r"WindowsPowerShell\Microsoft.PowerShell_profile.ps1"));
        }
    } else {
        let h = shell::home();
        hist.push(h.join(".local/share/powershell/PSReadLine/ConsoleHost_history.txt"));
        prof.push(h.join(".config/powershell/Microsoft.PowerShell_profile.ps1"));
    }
    (hist.into_iter().filter(|p| p.is_file()).collect(), prof.into_iter().filter(|p| p.is_file()).collect())
}

/// The commands in PowerShell's history (PSReadLine: one per line, `` ` `` continues a line).
pub fn ps_history() -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for f in ps_files().0 {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        let mut cur = String::new();
        for l in t.lines() {
            if let Some(x) = l.strip_suffix('`') {
                cur.push_str(x);
                cur.push('\n');
                continue;
            }
            cur.push_str(l);
            let c = std::mem::take(&mut cur);
            if !c.trim().is_empty() && !c.contains('\n') {
                out.push(c);
            }
        }
    }
    out
}

/// `Set-Alias` / `New-Alias` (and `sal`/`nal`) in the PowerShell profiles, as (name, command).
pub fn ps_aliases() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for f in ps_files().1 {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        for l in t.lines() {
            let w = shell::split_command(l.trim());
            let Some(cmd) = w.first().map(|s| s.to_lowercase()) else { continue };
            if !matches!(cmd.as_str(), "set-alias" | "new-alias" | "sal" | "nal") {
                continue;
            }
            let (mut name, mut value, mut pos) = (None, None, vec![]);
            let mut i = 1;
            while i < w.len() {
                match w[i].to_lowercase().as_str() {
                    "-name" | "-n" => {
                        name = w.get(i + 1).cloned();
                        i += 1;
                    }
                    "-value" | "-v" => {
                        value = w.get(i + 1).cloned();
                        i += 1;
                    }
                    a if a.starts_with('-') => {}
                    _ => pos.push(w[i].trim_matches('\'').to_string()),
                }
                i += 1;
            }
            let mut pos = pos.into_iter();
            let name = name.or_else(|| pos.next());
            let value = value.or_else(|| pos.next());
            if let (Some(n), Some(v)) = (name, value) {
                let n = n.trim_matches('\'').to_string();
                let v = v.trim_matches('\'').to_string();
                if n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !out.iter().any(|(a, _)| *a == n) {
                    out.push((n, v));
                }
            }
        }
    }
    out
}

/// The aliases zsh can use: those that name a program (an alias of a PowerShell cmdlet, like
/// `ll` → `Get-ChildItem`, means nothing to zsh).
pub fn zsh_aliases() -> Vec<(String, String)> {
    ps_aliases().into_iter().filter(|(_, v)| shell::which(v).is_some()).collect()
}

/// What the wizard shows under "Found on this PC".
pub fn detect(sh: &Shell) -> Value {
    let mut found = vec![];
    let shell_v = shell::version(sh);
    found.push(json!({ "name": shell_v.clone(), "detail": sh.path.display().to_string() }));
    if let Some(v) = version_of("git", "--version") {
        found.push(json!({ "name": "Git", "detail": v }));
    }
    let hist = ps_history();
    let aliases = zsh_aliases();
    let ps = version_of("pwsh", "--version").or_else(|| if cfg!(windows) { shell::which("powershell.exe").map(|_| "Windows PowerShell".to_string()) } else { None });
    if let Some(v) = &ps {
        found.push(json!({ "name": v, "detail": format!("{} history entries · {} aliases for programs", hist.len(), aliases.len()) }));
    }
    if shell::which("code").is_some() {
        found.push(json!({ "name": "Visual Studio Code", "detail": "“code .” opens the current folder" }));
    }
    let claude = shell::which("claude").or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(r".local\bin\claude.exe")).filter(|p| p.is_file()));
    if let Some(c) = claude {
        found.push(json!({ "name": "Claude Code", "detail": c.display().to_string() }));
    }
    json!({
        "t": "setup-found",
        "found": found,
        "shellVersion": shell_v,
        "integrated": sh.kind != shell::Kind::Other,
        "hist": hist.len(),
        "aliases": aliases.iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
        "windows": cfg!(windows),
        "ohmyzsh": run_shell(sh, "[ -d \"$HOME/.oh-my-zsh\" ]", None).is_ok(),
    })
}

/// Runs a script in the user's shell (login, so $HOME and PATH are the terminal's).
fn run_shell(sh: &Shell, script: &str, stdin: Option<&str>) -> Result<String, String> {
    let (_, env) = shell::launch(sh);
    let mut c = Command::new(&sh.path);
    hidden(&mut c);
    if sh.kind == shell::Kind::Other {
        return Err("needs zsh or bash".into());
    }
    c.args(["-l", "-c", script]).current_dir(shell::home()).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in env {
        // Not termindows' startup files: a plain login shell.
        if k != "ZDOTDIR" && k != "TERMINDOWS_USER_ZDOTDIR" {
            c.env(k, v);
        }
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if let (Some(text), Some(mut w)) = (stdin, child.stdin.take()) {
        use std::io::Write;
        let _ = w.write_all(text.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        Ok(text)
    } else {
        Err(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("failed").trim().to_string())
    }
}

/// Single-quoted for sh.
fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The block termindows keeps in ~/.zshrc, between BEGIN and END.
fn zshrc_block(setup: &str, dotfiles: bool, aliases: &[(String, String)]) -> String {
    let mut b = vec![BEGIN.to_string(), "# Written by Termindows setup; edits between these lines are replaced when it runs again.".into()];
    if setup == "full" {
        b.push("export ZSH=\"$HOME/.oh-my-zsh\"".into());
        b.push("ZSH_THEME=\"\"  # Termindows draws the prompt".into());
        b.push("plugins=(git z colored-man-pages)".into());
        b.push("[ -f \"$ZSH/oh-my-zsh.sh\" ] && source \"$ZSH/oh-my-zsh.sh\"".into());
    }
    if dotfiles {
        b.push("[ -f \"$HOME/.dotfiles/.zshrc\" ] && source \"$HOME/.dotfiles/.zshrc\"".into());
    }
    if !aliases.is_empty() {
        b.push("# From your PowerShell profile".into());
        for (n, v) in aliases {
            b.push(format!("alias {n}={}", q(v)));
        }
    }
    b.push(END.into());
    b.join("\n") + "\n"
}

/// Windows: Explorer's "Open in Termindows" on folders and folder backgrounds.
#[cfg(windows)]
fn explorer_entry() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.display().to_string();
    for key in [r"HKCU\Software\Classes\Directory\shell\Termindows", r"HKCU\Software\Classes\Directory\Background\shell\Termindows"] {
        reg(&["add", key, "/ve", "/d", "Open in Termindows", "/f"])?;
        reg(&["add", key, "/v", "Icon", "/d", &format!("{exe},0"), "/f"])?;
        reg(&["add", &format!(r"{key}\command"), "/ve", "/d", &format!("\"{exe}\" --cwd \"%V\""), "/f"])?;
    }
    Ok("Right-click a folder › Open in Termindows".into())
}
#[cfg(not(windows))]
fn explorer_entry() -> Result<String, String> {
    Err("Windows only".into())
}

#[cfg(windows)]
fn reg(args: &[&str]) -> Result<(), String> {
    let out = hidden(Command::new("reg.exe").args(args)).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Starts Termindows when the user signs in (Windows: the Run key; elsewhere: an XDG autostart
/// entry), or stops doing so.
pub fn set_startup(on: bool) -> Result<String, String> {
    #[cfg(windows)]
    {
        const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            reg(&["add", KEY, "/v", "Termindows", "/d", &format!("\"{}\"", exe.display()), "/f"])?;
        } else {
            let _ = reg(&["delete", KEY, "/v", "Termindows", "/f"]);
        }
        Ok(if on { "Signs in › Termindows opens".into() } else { "Off".into() })
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| shell::home().join(".config")).join("autostart");
        let f = dir.join("termindows.desktop");
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            std::fs::write(&f, format!("[Desktop Entry]\nType=Application\nName=Termindows\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n", exe.display())).map_err(|e| e.to_string())?;
            Ok(f.display().to_string())
        } else {
            let _ = std::fs::remove_file(&f);
            Ok("Off".into())
        }
    }
}

/// Runs one step. Returns a short line for the wizard, or why it failed.
fn run_step(sh: &Shell, step: &Value) -> Result<String, String> {
    match step["id"].as_str().unwrap_or("") {
        "shell" => Ok(shell::version(sh)),
        "omz" => {
            let script = r#"set -e
command -v git >/dev/null || { echo "git is needed (pacman -S git)"; exit 1; }
if [ -d "$HOME/.oh-my-zsh/.git" ]; then git -C "$HOME/.oh-my-zsh" pull -q --ff-only || true; echo "updated $HOME/.oh-my-zsh";
else git clone -q --depth=1 https://github.com/ohmyzsh/ohmyzsh.git "$HOME/.oh-my-zsh"; echo "$HOME/.oh-my-zsh"; fi"#;
            run_shell(sh, script, None).map(|o| o.lines().last().unwrap_or("").to_string())
        }
        "dotfiles" => {
            let url = step["url"].as_str().unwrap_or("").trim();
            if url.is_empty() {
                return Err("no repository given".into());
            }
            let script = format!(
                r#"set -e
command -v git >/dev/null || {{ echo "git is needed (pacman -S git)"; exit 1; }}
if [ -d "$HOME/.dotfiles/.git" ]; then git -C "$HOME/.dotfiles" pull -q --ff-only; else git clone -q --depth=1 {} "$HOME/.dotfiles"; fi
[ -f "$HOME/.dotfiles/.zshrc" ] && echo "~/.dotfiles/.zshrc will be sourced" || echo "cloned to ~/.dotfiles (no .zshrc in it)""#,
                q(url)
            );
            run_shell(sh, &script, None).map(|o| o.lines().last().unwrap_or("").to_string())
        }
        "hist" => {
            let h = ps_history();
            if h.is_empty() {
                return Ok("no PowerShell history".into());
            }
            let text = h.join("\n") + "\n";
            run_shell(sh, r#"f="${HISTFILE:-$HOME/.zsh_history}"; cat >> "$f"; echo "$f""#, Some(&text)).map(|f| format!("{} commands → {}", h.len(), f.trim()))
        }
        "zshrc" => {
            let aliases: Vec<(String, String)> = if step["aliases"].as_bool() == Some(true) { zsh_aliases() } else { vec![] };
            let block = zshrc_block(step["setup"].as_str().unwrap_or("minimal"), step["dotfiles"].as_bool() == Some(true), &aliases);
            // Replace an earlier termindows block, keep everything else; back the file up first.
            let script = format!(
                r#"set -e
rc="$HOME/.zshrc"; new="$(cat)"
if [ -f "$rc" ]; then cp "$rc" "$rc.termindows-backup"; awk -v b={} -v e={} '$0==b{{s=1;next}} $0==e{{s=0;next}} !s' "$rc" > "$rc.tmp"; else : > "$rc.tmp"; fi
{{ cat "$rc.tmp"; printf '%s\n' "$new"; }} > "$rc"; rm -f "$rc.tmp"; echo "$rc""#,
                q(BEGIN),
                q(END)
            );
            run_shell(sh, &script, Some(&block)).map(|f| format!("{}{}", f.trim(), if aliases.is_empty() { String::new() } else { format!(" · {} aliases", aliases.len()) }))
        }
        "explorer" => explorer_entry(),
        "startup" => set_startup(true),
        other => Err(format!("unknown step {other}")),
    }
}

/// Runs the steps in order on a thread, reporting each.
pub fn run(sh: Shell, steps: Vec<Value>, notify: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        for (i, step) in steps.iter().enumerate() {
            notify(json!({ "t": "setup-task", "i": i, "st": "run" }).to_string());
            let t0 = std::time::Instant::now();
            let r = run_step(&sh, step);
            let ms = t0.elapsed().as_millis() as u64;
            match r {
                Ok(m) => notify(json!({ "t": "setup-task", "i": i, "st": "done", "ms": ms, "msg": m }).to_string()),
                Err(e) => notify(json!({ "t": "setup-task", "i": i, "st": "fail", "ms": ms, "msg": e }).to_string()),
            }
        }
        notify(json!({ "t": "setup-done" }).to_string());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block() {
        let b = zshrc_block("full", true, &[("ll".into(), "Get-ChildItem".into()), ("g".into(), "it's".into())]);
        assert!(b.starts_with(BEGIN) && b.trim_end().ends_with(END));
        assert!(b.contains("oh-my-zsh.sh") && b.contains(".dotfiles/.zshrc") && b.contains("alias g='it'\\''s'"));
    }
}
