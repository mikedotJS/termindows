//! Folder paths as the UI keeps them: segments from the shell's reports, `~` for home.

/// How a folder is shown in tabs and prompts: `~`, `~/projects/x`, or `/c/Windows` outside home.
pub fn show(p: &[String]) -> String {
    if p.first().map(|r| r == "/").unwrap_or(false) {
        return format!("/{}", p[1..].join("/"));
    }
    if p.len() <= 1 { "~".into() } else { format!("~/{}", p[1..].join("/")) }
}

pub fn path(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
