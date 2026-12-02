//! The real shell, in the desktop app. Command lines typed in a zsh tab go to the native host
//! (`crates/desktop`), which runs them in zsh and streams the output back; this module turns that
//! output (ANSI colours included) into the same blocks the simulated shell draws.
//!
//! None of this runs on the web: without the host, `real` stays `None` and the simulation is used.

use crate::app::*;
use crate::dom;
use crate::shell::Meta;
use crate::util::esc;
use serde_json::{json, Value};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsValue;

/// Commands the UI keeps for itself even with a real shell behind it.
const UI_BUILTINS: &[&str] = &["claude", "theme", "clear", "exit", "help", "history"];

/// Upper bound on the output kept per block, so a runaway command cannot freeze the page.
const MAX_RAW: usize = 400_000;

thread_local! {
    static MOTD: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static CMDS: std::cell::RefCell<Option<std::collections::HashSet<String>>> = const { std::cell::RefCell::new(None) };
}

/// With a real shell: whether `c` is a command it can run (a path, or a name the host listed).
/// `None` without one, so the simulation's own list applies.
pub fn real_known(c: &str) -> Option<bool> {
    CMDS.with(|k| k.borrow().as_ref().map(|set| set.contains(c) || c.contains('/') || c.contains('\\') || c.contains('=')))
}

/// The welcome line once the real shell is known (replaces the simulated "Last login").
pub fn real_motd() -> Option<String> {
    MOTD.with(|m| m.borrow().clone())
}

/// With a real shell: the command names starting with `w`, for Tab on the first word.
pub fn real_commands(w: &str) -> Option<Vec<String>> {
    CMDS.with(|k| {
        k.borrow().as_ref().map(|set| {
            let mut v: Vec<String> = set.iter().filter(|c| c.starts_with(w)).cloned().collect();
            v.sort();
            v.truncate(200);
            v
        })
    })
}

pub fn install_listener() {
    let cb = Closure::<dyn FnMut(JsValue)>::new(|v: JsValue| {
        let text = js_sys::JSON::stringify(&v).ok().and_then(|s| s.as_string()).unwrap_or_default();
        if let Ok(msg) = serde_json::from_str::<Value>(&text) {
            with(|a| a.host_msg(&msg));
        }
    });
    js_sys::Reflect::set(&dom::win(), &"__termindowsHost".into(), cb.as_ref()).unwrap();
    cb.forget();
    dom::ipc(&json!({ "t": "init" }).to_string());
}

fn disp(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

impl App {
    /// Sends `line` to the real shell when there is one. Returns false to fall back to the simulation.
    pub fn real_exec(&mut self, id: u32, line: &str, snap_cwd: &[String], snap_branch: Option<String>) -> bool {
        if self.real.is_none() {
            return false;
        }
        let Some(rcwd) = self.sess(id).rcwd.clone() else { return false };
        let t = crate::util::trim(line);
        let first = t.split_whitespace().next().unwrap_or("");
        if t.is_empty() || UI_BUILTINS.contains(&first) {
            return false;
        }
        self.exec_id += 1;
        let run_id = self.exec_id;
        let now = dom::now();
        let body = self.hl(line);
        let prompt = App::prompt_html(snap_cwd, snap_branch.as_deref(), 0, 0, &body, &Meta { code: 0, dur: 0, t: now });
        self.sess_mut(id).blocks.push(Block {
            cmd: line.to_string(),
            code: 0,
            prompt,
            out: String::new(),
            run_id: Some(run_id),
            raw: String::new(),
            snap: Some(Snap { cwd: snap_cwd.to_vec(), branch: snap_branch, t: now }),
        });
        self.render_all();
        dom::ipc(&json!({ "t": "exec", "id": run_id, "cwd": rcwd, "cmd": line }).to_string());
        true
    }

    pub fn host_msg(&mut self, m: &Value) {
        match m["t"].as_str() {
            Some("init") => self.host_init(m),
            Some("comp") => {
                let sid = m["sid"].as_u64().unwrap_or(0) as u32;
                if !self.sessions.contains_key(&sid) {
                    return;
                }
                let items = m["items"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                self.complete_with(sid, m["buf"].as_str().unwrap_or(""), m["pos"].as_u64().unwrap_or(0) as usize, items);
                if self.cur_sid() == Some(sid) {
                    self.render_live();
                }
            }
            Some("out") => {
                let id = m["id"].as_u64().unwrap_or(0);
                let data = m["data"].as_str().unwrap_or("");
                if let Some((sid, bi)) = self.find_run(id) {
                    let b = &mut self.sess_mut(sid).blocks[bi];
                    b.raw.push_str(data);
                    if b.raw.len() > MAX_RAW {
                        let cut = b.raw.len() - MAX_RAW;
                        let cut = (cut..b.raw.len()).find(|i| b.raw.is_char_boundary(*i)).unwrap_or(b.raw.len());
                        b.raw.drain(..cut);
                    }
                    b.out = ansi_html(&b.raw);
                    self.refresh_session(sid);
                }
            }
            Some("done") => {
                let id = m["id"].as_u64().unwrap_or(0);
                let Some((sid, bi)) = self.find_run(id) else { return };
                let code = m["code"].as_i64().unwrap_or(1) as i32;
                let ms = m["ms"].as_u64().unwrap_or(0).max(1) as i32;
                let (cmd, snap) = {
                    let b = &self.sess(sid).blocks[bi];
                    (b.cmd.clone(), b.snap.clone().unwrap_or_default())
                };
                let body = self.hl(&cmd);
                let prompt = App::prompt_html(&snap.cwd, snap.branch.as_deref(), 0, 0, &body, &Meta { code, dur: ms, t: snap.t });
                let s = self.sess_mut(sid);
                let b = &mut s.blocks[bi];
                b.code = code;
                b.prompt = prompt;
                b.run_id = None;
                s.last = code;
                s.dur = ms;
                if let Some(c) = m["cwd"].as_str() {
                    s.rcwd = Some(c.to_string());
                    s.cwd = disp(&m["disp"]);
                }
                if m.get("branch").is_some() {
                    s.branch = m["branch"].as_str().map(str::to_string);
                }
                self.refresh_session(sid);
            }
            _ => {}
        }
    }

    fn host_init(&mut self, m: &Value) {
        let real = Real {
            shell: m["shell"].as_str().unwrap_or("sh").to_string(),
            home: m["cwd"].as_str().unwrap_or("").to_string(),
            home_disp: disp(&m["disp"]),
            home_branch: m["branch"].as_str().map(str::to_string),
        };
        let motd = format!(
            r#"<div class="motd">{} · {}<br><b>{}</b> · real shell · <b>help</b> for termindows commands, <b>Ctrl+Shift+P</b> for the palette</div>"#,
            esc(&dom::date_time(&dom::date_at(dom::now()))),
            esc(m["home"].as_str().unwrap_or("")),
            esc(&real.shell)
        );
        MOTD.with(|m| *m.borrow_mut() = Some(motd.clone()));
        let mut cmds: std::collections::HashSet<String> = m["cmds"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        cmds.extend(UI_BUILTINS.iter().map(|s| s.to_string()));
        CMDS.with(|k| *k.borrow_mut() = Some(cmds));
        self.real = Some(real.clone());
        // Every terminal session switches to the real shell, starting in the home folder.
        for s in self.sessions.values_mut() {
            if s.rcwd.is_none() {
                s.rcwd = Some(real.home.clone());
                s.cwd = real.home_disp.clone();
                s.branch = real.home_branch.clone();
                s.motd = motd.clone();
            }
        }
        if !self.tabs.is_empty() {
            self.render_all();
            self.focus_kb();
        }
    }

    fn find_run(&self, id: u64) -> Option<(u32, usize)> {
        for (sid, s) in &self.sessions {
            if let Some(i) = s.blocks.iter().position(|b| b.run_id == Some(id)) {
                return Some((*sid, i));
            }
        }
        None
    }
}

// ── ANSI → HTML ──

#[derive(Clone, Default, PartialEq)]
struct Sgr {
    fg: Option<String>,
    bg: Option<String>,
    bold: bool,
    dim: bool,
    italic: bool,
    under: bool,
}
impl Sgr {
    fn style(&self) -> String {
        let mut s = String::new();
        if let Some(c) = &self.fg {
            s += &format!("color:{c};");
        }
        if let Some(c) = &self.bg {
            s += &format!("background:{c};");
        }
        if self.bold {
            s += "font-weight:700;";
        }
        if self.dim {
            s += "opacity:.7;";
        }
        if self.italic {
            s += "font-style:italic;";
        }
        if self.under {
            s += "text-decoration:underline;";
        }
        s
    }
}

/// The 16 ANSI colours, mapped onto the active Catppuccin flavour.
fn ansi16(i: u32) -> String {
    let v = ["--s1", "--red", "--green", "--yellow", "--blue", "--pink", "--teal", "--sub1", "--s2", "--red", "--green", "--yellow", "--blue", "--pink", "--teal", "--text"];
    format!("var({})", v[(i as usize).min(15)])
}
fn ansi256(n: u32) -> String {
    match n {
        0..=15 => ansi16(n),
        16..=231 => {
            let n = n - 16;
            let c = |x: u32| if x == 0 { 0 } else { 55 + x * 40 };
            format!("rgb({},{},{})", c(n / 36), c((n / 6) % 6), c(n % 6))
        }
        _ => {
            let g = 8 + (n - 232) * 10;
            format!("rgb({g},{g},{g})")
        }
    }
}

fn apply_sgr(st: &mut Sgr, params: &[u32]) {
    let p: Vec<u32> = if params.is_empty() { vec![0] } else { params.to_vec() };
    let mut i = 0;
    while i < p.len() {
        match p[i] {
            0 => *st = Sgr::default(),
            1 => st.bold = true,
            2 => st.dim = true,
            3 => st.italic = true,
            4 => st.under = true,
            22 => {
                st.bold = false;
                st.dim = false;
            }
            23 => st.italic = false,
            24 => st.under = false,
            30..=37 => st.fg = Some(ansi16(p[i] - 30)),
            90..=97 => st.fg = Some(ansi16(p[i] - 90 + 8)),
            39 => st.fg = None,
            40..=47 => st.bg = Some(ansi16(p[i] - 40)),
            100..=107 => st.bg = Some(ansi16(p[i] - 100 + 8)),
            49 => st.bg = None,
            38 | 48 => {
                let is_bg = p[i] == 48;
                let c = match p.get(i + 1) {
                    Some(5) => {
                        let c = p.get(i + 2).map(|n| ansi256(*n));
                        i += 2;
                        c
                    }
                    Some(2) => {
                        let c = (p.get(i + 2), p.get(i + 3), p.get(i + 4));
                        i += 4;
                        match c {
                            (Some(r), Some(g), Some(b)) => Some(format!("rgb({r},{g},{b})")),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if c.is_some() {
                    if is_bg {
                        st.bg = c;
                    } else {
                        st.fg = c;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// Converts terminal output to HTML: SGR colours and styles become inline styles, other escape
/// sequences are dropped, and a carriage return lets the rest of the line overwrite it (progress bars).
pub fn ansi_html(raw: &str) -> String {
    let mut out = String::new();
    let mut st = Sgr::default();
    let lines: Vec<&str> = raw.split('\n').collect();
    let n = lines.len();
    for (li, line) in lines.into_iter().enumerate() {
        // Keep what follows the last carriage return that still has text after it.
        let line = match line.trim_end_matches('\r').rfind('\r') {
            Some(i) => &line[i + 1..],
            None => line.trim_end_matches('\r'),
        };
        let mut run = String::new();
        let mut run_style = st.clone();
        let flush = |out: &mut String, run: &mut String, style: &Sgr| {
            if run.is_empty() {
                return;
            }
            let css = style.style();
            if css.is_empty() {
                out.push_str(&esc(run));
            } else {
                out.push_str(&format!(r#"<span style="{css}">{}</span>"#, esc(run)));
            }
            run.clear();
        };
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\x1b' {
                match chars.get(i + 1) {
                    Some('[') => {
                        let mut j = i + 2;
                        while j < chars.len() && !('@'..='~').contains(&chars[j]) {
                            j += 1;
                        }
                        if j < chars.len() && chars[j] == 'm' {
                            let params: Vec<u32> = chars[i + 2..j].iter().collect::<String>().split(';').filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
                            flush(&mut out, &mut run, &run_style);
                            apply_sgr(&mut st, &params);
                            run_style = st.clone();
                        }
                        i = j + 1;
                    }
                    Some(']') => {
                        // OSC: up to BEL or ST.
                        let mut j = i + 2;
                        while j < chars.len() && chars[j] != '\x07' && !(chars[j] == '\x1b' && chars.get(j + 1) == Some(&'\\')) {
                            j += 1;
                        }
                        i = if j < chars.len() && chars[j] == '\x1b' { j + 2 } else { j + 1 };
                    }
                    Some(_) => i += 2,
                    None => i += 1,
                }
                continue;
            }
            if c == '\x08' {
                run.pop();
            } else if c != '\x07' && (c >= ' ' || c == '\t') {
                run.push(c);
            }
            i += 1;
        }
        flush(&mut out, &mut run, &run_style);
        if li + 1 < n {
            out.push('\n');
        }
    }
    // Commands end with a newline; the block's <pre> already ends the line.
    out.trim_end_matches('\n').to_string()
}
