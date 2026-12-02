//! Auto-update (Windows). A few seconds after start, and every 30 minutes after that, the app asks
//! GitHub for the latest release
//! of termindows; when it is newer than this build, it downloads that release's installer in the
//! background and tells the page, which offers "Restart to update". Restarting runs the installer
//! silently (`/S /RUN`: it relaunches the app when done) and closes the app.
//!
//! curl.exe, part of Windows 10 1803 and later, does the HTTPS: no TLS stack in the app.
//! TERMINDOWS_NO_UPDATE turns the check off; TERMINDOWS_UPDATE_URL points it at another
//! "latest release" document (tests).

#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const LATEST: &str = "https://api.github.com/repos/mikedotJS/termindows/releases/latest";
const ASSET: &str = "termindows-setup.exe";

/// The installer downloaded for the update, once it is ready.
static READY: Mutex<Option<PathBuf>> = Mutex::new(None);

/// `1.2.3` (a leading `v` allowed) as numbers, for comparing.
fn parse(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches('v');
    let v = v.split(['-', '+']).next()?;
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// True when `remote` is a later version than `local`.
pub fn newer(remote: &str, local: &str) -> bool {
    match (parse(remote), parse(local)) {
        (Some(mut r), Some(mut l)) => {
            let n = r.len().max(l.len());
            r.resize(n, 0);
            l.resize(n, 0);
            r > l
        }
        _ => false,
    }
}

#[cfg(windows)]
fn curl() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("curl.exe");
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c.args(["-fsSL", "--retry", "2", "-A", "termindows-updater"]);
    c
}

/// Starts the background check. `notify` gets `{"t":"update","version":...}` when an installer
/// is ready to run.
#[cfg(windows)]
pub fn start(notify: impl Fn(String) + Send + 'static) {
    if std::env::var_os("TERMINDOWS_NO_UPDATE").is_some() {
        return;
    }
    std::thread::spawn(move || {
        // A few seconds after start, then every 30 minutes while the app stays open.
        std::thread::sleep(std::time::Duration::from_secs(5));
        loop {
            if check(&notify) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(30 * 60));
        }
    });
}

/// One look at the latest release; true once an update is downloaded and announced.
#[cfg(windows)]
fn check(notify: &impl Fn(String)) -> bool {
    let url = std::env::var("TERMINDOWS_UPDATE_URL").unwrap_or_else(|_| LATEST.to_string());
    let Ok(out) = curl().arg(&url).output() else { return false };
    if !out.status.success() {
        return false;
    }
    let Ok(rel) = serde_json::from_slice::<Value>(&out.stdout) else { return false };
    let tag = rel["tag_name"].as_str().unwrap_or("");
    if !newer(tag, env!("CARGO_PKG_VERSION")) {
        return false;
    }
    let Some(dl) = rel["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"] == ASSET)).and_then(|x| x["browser_download_url"].as_str()) else { return false };
    let version = tag.trim_start_matches('v').to_string();
    let file = std::env::temp_dir().join(format!("termindows-setup-{version}.exe"));
    let ok = curl().arg("-o").arg(&file).arg(dl).status().map(|s| s.success()).unwrap_or(false);
    if !ok || std::fs::metadata(&file).map(|m| m.len() < 100_000).unwrap_or(true) {
        let _ = std::fs::remove_file(&file);
        return false;
    }
    *READY.lock().unwrap() = Some(file);
    notify(json!({ "t": "update", "version": version }).to_string());
    true
}

#[cfg(not(windows))]
pub fn start(_notify: impl Fn(String) + Send + 'static) {}

/// Runs the downloaded installer silently (it asks for administrator rights, then relaunches the
/// app). Returns false when there is nothing to install.
#[cfg(windows)]
pub fn apply() -> bool {
    use std::os::windows::process::CommandExt;
    let Some(file) = READY.lock().unwrap().clone() else { return false };
    // `start` goes through ShellExecute, which shows the elevation prompt the installer needs.
    std::process::Command::new("cmd.exe")
        .creation_flags(0x0800_0000)
        .raw_arg(format!("/C start \"\" \"{}\" /S /RUN", file.display()))
        .spawn()
        .is_ok()
}

#[cfg(not(windows))]
pub fn apply() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::newer;
    #[test]
    fn versions() {
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("v1.0", "0.9.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("v0.1.0", "0.2.0"));
        assert!(!newer("garbage", "0.1.0"));
    }
}
