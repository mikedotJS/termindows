//! settings.json: the app's settings as a file. On Windows `%LOCALAPPDATA%\Termindows\settings.json`,
//! elsewhere `$XDG_CONFIG_HOME/termindows/settings.json` (or `~/.config/...`);
//! `TERMINDOWS_CONFIG_DIR` overrides the folder (tests). The page reads it at start, writes it
//! when settings are saved, and is told when someone else (an editor) changes it.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

/// Modification time of our own last write, so the watcher does not echo it back.
static OURS: Mutex<Option<SystemTime>> = Mutex::new(None);

pub fn path() -> PathBuf {
    let dir = if let Some(d) = std::env::var_os("TERMINDOWS_CONFIG_DIR") {
        PathBuf::from(d)
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(crate::shell::home).join("Termindows")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| crate::shell::home().join(".config")).join("termindows")
    };
    dir.join("settings.json")
}

fn mtime() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

/// The file's settings: `Ok(None)` when there is no file yet, `Err` when it does not parse.
pub fn read() -> Result<Option<Value>, String> {
    match std::fs::read_to_string(path()) {
        Err(_) => Ok(None),
        Ok(t) => match serde_json::from_str::<Value>(&t) {
            Ok(v @ Value::Object(_)) => Ok(Some(v)),
            Ok(_) => Err("settings.json: expected an object { ... }".into()),
            Err(e) => Err(format!("settings.json: {e}")),
        },
    }
}

/// Writes the settings (pretty, keys sorted), through a temporary file so an editor or a crash
/// never sees half a file.
pub fn write(v: &Value) -> std::io::Result<()> {
    let p = path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let sorted: serde_json::Map<String, Value> = v.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<std::collections::BTreeMap<_, _>>().into_iter().collect()).unwrap_or_default();
    let text = serde_json::to_string_pretty(&Value::Object(sorted)).unwrap_or_default() + "\n";
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &p)?;
    *OURS.lock().unwrap() = mtime();
    Ok(())
}

/// Polls the file and sends `{"t":"cfg-file", "settings"|"error"}` when it changes on disk.
pub fn watch(notify: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        let mut last = mtime();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(800));
            let now = mtime();
            if now == last {
                continue;
            }
            last = now;
            if now.is_some() && now == *OURS.lock().unwrap() {
                continue;
            }
            match read() {
                Ok(Some(v)) => notify(json!({ "t": "cfg-file", "settings": v }).to_string()),
                Ok(None) => {}
                Err(e) => notify(json!({ "t": "cfg-file", "error": e }).to_string()),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("tw-cfg-{}", std::process::id()));
        std::env::set_var("TERMINDOWS_CONFIG_DIR", &dir);
        assert_eq!(read(), Ok(None));
        write(&json!({ "theme": "dark", "fontSize": 15 })).unwrap();
        assert_eq!(read().unwrap().unwrap()["theme"], "dark");
        std::fs::write(path(), "{ nope").unwrap();
        assert!(read().is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
