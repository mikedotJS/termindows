//! Settings: an ordered key → value map (the JS `cfg`/`draft` objects), persisted as JSON.

use crate::dom;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    B(bool),
    N(f64),
    S(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cfg(pub Vec<(String, Val)>);

pub const KEY: &str = "termindows-cfg-v2";

pub fn defaults() -> Cfg {
    use Val::*;
    let s = |x: &str| S(x.to_string());
    let v: Vec<(&str, Val)> = vec![
        ("theme", s("system")), ("defaultProfile", s("zsh")), ("defTerm", s("wt")), ("startOnLogin", B(false)),
        ("firstWindow", s("defaultProfile")), ("launchMode", s("default")), ("windowing", s("useNew")), ("cols", N(120.0)),
        ("rows", N(30.0)), ("center", B(false)), ("copyOnSelect", B(false)), ("copyFormat", s("text")),
        ("wordDelims", s(" /\\()\"'-.,:;<>~!@#$%^&*|+=[]{}~?│")), ("confirmClose", B(true)), ("warnMultiPaste", B(true)),
        ("warnLargePaste", B(true)), ("warnRiskyPaste", B(true)), ("tabSwitcher", s("mru")), ("alwaysTabs", B(true)),
        ("tabWidth", s("equal")), ("statusBar", B(true)), ("acrylicTabs", B(false)), ("anim", B(true)), ("renderer", s("atlas")),
        ("warp", B(false)), ("fullRepaint", B(false)), ("zshName", s("zsh")), ("zshCmd", s("C:\\msys64\\usr\\bin\\zsh.exe -l")),
        ("zshDir", s(if crate::MOCKUP { "%USERPROFILE%\\projects\\termindows" } else { "~" })), ("zshHidden", B(false)), ("font", s("Cascadia Code")),
        ("fontSize", N(14.0)), ("cursor", s("bar")), ("autosuggest", B(true)), ("highlight", B(true)), ("psName", s("PowerShell")),
        ("psCmd", s("pwsh.exe -NoLogo")), ("psDir", s("%USERPROFILE%")), ("psHidden", B(false)), ("cmdName", s("Command Prompt")),
        ("cmdCmd", s("%SystemRoot%\\System32\\cmd.exe")), ("cmdDir", s("%USERPROFILE%")), ("cmdHidden", B(false)),
    ];
    Cfg(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

impl Cfg {
    pub fn get(&self, k: &str) -> Option<&Val> {
        self.0.iter().find(|(x, _)| x == k).map(|(_, v)| v)
    }
    pub fn set(&mut self, k: &str, v: Val) {
        if let Some(slot) = self.0.iter_mut().find(|(x, _)| x == k) {
            slot.1 = v;
        } else {
            self.0.push((k.to_string(), v));
        }
    }
    pub fn b(&self, k: &str) -> bool {
        matches!(self.get(k), Some(Val::B(true)))
    }
    pub fn n(&self, k: &str) -> f64 {
        match self.get(k) {
            Some(Val::N(n)) => *n,
            _ => 0.0,
        }
    }
    pub fn s(&self, k: &str) -> String {
        match self.get(k) {
            Some(Val::S(s)) => s.clone(),
            Some(Val::N(n)) => crate::util::num(*n),
            Some(Val::B(b)) => b.to_string(),
            None => String::new(),
        }
    }
    /// Truthiness like `!!draft[k]`.
    pub fn truthy(&self, k: &str) -> bool {
        match self.get(k) {
            Some(Val::B(b)) => *b,
            Some(Val::N(n)) => *n != 0.0,
            Some(Val::S(s)) => !s.is_empty(),
            None => false,
        }
    }
    pub fn to_json(&self) -> String {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.0 {
            m.insert(k.clone(), match v {
                Val::B(b) => serde_json::Value::Bool(*b),
                Val::N(n) => serde_json::Number::from_f64(*n).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null),
                Val::S(s) => serde_json::Value::String(s.clone()),
            });
        }
        serde_json::Value::Object(m).to_string()
    }
    /// The defaults, overridden by the keys of a JSON object (settings.json, or the browser copy).
    pub fn from_value(v: &serde_json::Value) -> Cfg {
        let mut c = defaults();
        if let serde_json::Value::Object(m) = v {
            for (k, v) in m {
                // Only known keys, with the type each one has.
                let val = match (c.get(k), v) {
                    (Some(Val::B(_)), serde_json::Value::Bool(b)) => Val::B(*b),
                    (Some(Val::N(_)), serde_json::Value::Number(n)) => Val::N(n.as_f64().unwrap_or(0.0)),
                    (Some(Val::S(_)), serde_json::Value::String(s)) => Val::S(s.clone()),
                    _ => continue,
                };
                c.set(k, val);
            }
        }
        c
    }
    /// `Object.assign(cfg, JSON.parse(localStorage...))`
    pub fn load() -> Cfg {
        let v = dom::storage_get(KEY).and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok()).unwrap_or(serde_json::Value::Null);
        Cfg::from_value(&v)
    }
    /// Keeps the settings: in the browser, and in the desktop app in settings.json too.
    pub fn save(&self) {
        dom::storage_set(KEY, &self.to_json());
        crate::host::save_settings_file(&self.to_json());
    }
}
