//! In-memory filesystem; `~` is `C:\Users\user`. Directories keep insertion order like JS objects.

#[derive(Clone, Debug)]
pub enum FNode {
    File(String),
    Dir(Vec<(String, FNode)>),
}
use FNode::*;

impl FNode {
    pub fn is_dir(&self) -> bool {
        matches!(self, Dir(_))
    }
    pub fn entries(&self) -> &[(String, FNode)] {
        match self {
            Dir(v) => v,
            File(_) => &[],
        }
    }
    pub fn get(&self, k: &str) -> Option<&FNode> {
        self.entries().iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut FNode> {
        match self {
            Dir(v) => v.iter_mut().find(|(n, _)| n == k).map(|(_, v)| v),
            File(_) => None,
        }
    }
    pub fn set(&mut self, k: &str, n: FNode) {
        if let Dir(v) = self {
            if let Some(slot) = v.iter_mut().find(|(x, _)| x == k) {
                slot.1 = n;
            } else {
                v.push((k.to_string(), n));
            }
        }
    }
    pub fn remove(&mut self, k: &str) {
        if let Dir(v) = self {
            v.retain(|(x, _)| x != k);
        }
    }
}

fn f(s: &str) -> FNode {
    File(s.to_string())
}
fn d(v: Vec<(&str, FNode)>) -> FNode {
    Dir(v.into_iter().map(|(k, n)| (k.to_string(), n)).collect())
}

pub fn initial() -> FNode {
    d(vec![
        (".zshrc", f("export ZSH=\"$HOME/.oh-my-zsh\"\nZSH_THEME=\"powerlevel10k/powerlevel10k\"\nplugins=(git zsh-autosuggestions zsh-syntax-highlighting z)\nsource $ZSH/oh-my-zsh.sh\n\n# interop Windows\nalias explorer=\"explorer.exe\"\nalias open=\"start\"\nexport PATH=\"$PATH:/c/Windows/System32\"")),
        (".gitconfig", f("[user]\n\tname = user\n[core]\n\tautocrlf = input\n\teditor = code --wait")),
        ("Desktop", d(vec![
            ("todo.txt", f("- finish the termindows mock-up\n- try zsh-autosuggestions\n- configure powerlevel10k")),
            ("Terminal.lnk", f("[shortcut]")),
        ])),
        ("Documents", d(vec![
            ("notes.md", f("# Notes\n\nzsh runs natively on Windows, no WSL.\nDrives are mounted under /c/, /d/…")),
            ("invoices", d(vec![("2026-11.pdf", f("%PDF-1.7"))])),
        ])),
        ("Downloads", d(vec![("Git-2.47.0-64-bit.exe", f("MZ")), ("wallpaper.jpg", f("JFIF"))])),
        ("projects", d(vec![
            ("termindows", d(vec![
                ("README.md", f("# termindows\n\nA zsh terminal for Windows.\n\n- rounded powerline prompt\n- command blocks\n- autosuggestions + syntax highlighting\n- Tab completion with a menu\n- command palette")),
                ("Cargo.toml", f("[package]\nname = \"termindows\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nconpty = \"0.6\"\ncrossterm = \"0.28\"")),
                ("src", d(vec![
                    ("main.rs", f("fn main() {\n    let pty = conpty::spawn(\"zsh.exe -l\").unwrap();\n    termindows::run(pty);\n}")),
                    ("shell.rs", f("// pont ConPTY <-> zsh")),
                ])),
                (".gitignore", f("/target")),
            ])),
            ("dotfiles", d(vec![("install.ps1", f("winget install zsh\nchsh -s zsh"))])),
        ])),
    ])
}

/// Walks a `['~', ...]` path.
pub fn node<'a>(root: &'a FNode, p: &[String]) -> Option<&'a FNode> {
    let mut n = root;
    for k in &p[1..] {
        if !n.is_dir() {
            return None;
        }
        n = n.get(k)?;
    }
    Some(n)
}
pub fn node_mut<'a>(root: &'a mut FNode, p: &[String]) -> Option<&'a mut FNode> {
    let mut n = root;
    for k in &p[1..] {
        if !n.is_dir() {
            return None;
        }
        n = n.get_mut(k)?;
    }
    Some(n)
}

/// `resolve(cwd,arg)` from the mock-up, including `C:\` and `/c/Users/user` forms.
pub fn resolve(cwd: &[String], arg: &str) -> Vec<String> {
    let mut parts: Vec<String> = if arg.starts_with('~') || arg.starts_with('/') { vec!["~".into()] } else { cwd.to_vec() };
    let strip_ci = |s: &str, pre: &str| -> Option<String> {
        if s.len() >= pre.len() && s.is_char_boundary(pre.len()) && s[..pre.len()].eq_ignore_ascii_case(pre) { Some(s[pre.len()..].to_string()) } else { None }
    };
    // arg.replace(/^\/c\/Users\/user\/?/i,'').replace(/^~\/?/,'').replace(/^\//,'')
    let mut rest = arg.to_string();
    if let Some(r) = strip_ci(&rest, "/c/Users/user") {
        rest = r.strip_prefix('/').map(str::to_string).unwrap_or(r);
    }
    if let Some(r) = rest.strip_prefix('~') {
        rest = r.strip_prefix('/').unwrap_or(r).to_string();
    }
    if let Some(r) = rest.strip_prefix('/') {
        rest = r.to_string();
    }
    let b = arg.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
        parts = vec!["~".into()];
        let mut r = arg.to_string();
        if let Some(x) = strip_ci(&r, "c:\\Users\\user") {
            r = x.strip_prefix('\\').map(str::to_string).unwrap_or(x);
        }
        rest = r.replace('\\', "/");
    }
    for k in rest.split('/').filter(|x| !x.is_empty()) {
        if k == "." {
            continue;
        }
        if k == ".." {
            if parts.len() > 1 {
                parts.pop();
            }
            continue;
        }
        parts.push(k.to_string());
    }
    parts
}
pub fn show(p: &[String]) -> String {
    if p.first().map(|r| r == "/").unwrap_or(false) {
        // Real paths outside home (desktop app): `["/", "c", "Windows"]` → `/c/Windows`.
        return format!("/{}", p[1..].join("/"));
    }
    if p.len() == 1 { "~".into() } else { format!("~/{}", p[1..].join("/")) }
}
pub fn win_path(p: &[String]) -> String {
    format!("C:\\Users\\user{}", if p.len() > 1 { format!("\\{}", p[1..].join("\\")) } else { String::new() })
}
pub fn in_repo(p: &[String]) -> bool {
    p.get(1).map(|x| x == "projects").unwrap_or(false) && p.get(2).map(|x| x == "termindows").unwrap_or(false)
}
pub fn path(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
