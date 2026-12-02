//! Application state. One `App` lives in a thread-local; every DOM event and timer goes through `with`.

use crate::cfg::Cfg;
use crate::fsys::FNode;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

#[derive(Clone, Default)]
pub struct Block {
    pub cmd: String,
    pub code: i32,
    pub prompt: String,
    pub out: String,
    /// Real terminal (desktop app): the running command's id and the prompt it started under.
    pub run_id: Option<u64>,
    /// Real terminal: the command's id, kept after it ends (0 in the simulation).
    pub real_id: u64,
    pub snap: Option<Snap>,
}

/// What a prompt showed when a real command started, to redraw it with the exit code and duration.
#[derive(Clone, Default)]
pub struct Snap {
    pub cwd: Vec<String>,
    pub branch: Option<String>,
    pub t: f64,
}

/// The desktop host: a real shell behind the UI.
#[derive(Clone)]
pub struct Real {
    pub shell: String,
    pub home: String,
    pub home_disp: Vec<String>,
    /// The shell marks its commands (zsh/bash integration); without it panes show a plain screen.
    pub integrated: bool,
    /// Where settings.json is.
    pub settings_path: String,
}

pub struct Comp {
    pub full: Vec<String>,
    pub i: i32,
    pub base: String,
    pub tail: String,
}

pub struct Session {
    pub id: u32,
    pub cwd: Vec<String>,
    pub hist: Vec<String>,
    pub hi: i32,
    pub buf: String,
    pub pos: usize,
    pub last: i32,
    pub dur: i32,
    pub blocks: Vec<Block>,
    pub comp: Option<Comp>,
    pub untracked: Vec<String>,
    pub modified: Vec<String>,
    pub motd: String,
    pub draft: String,
    pub cc: Option<Cc>,
    /// Desktop app: the real working directory and git branch.
    pub rcwd: Option<String>,
    pub branch: Option<String>,
    /// Desktop app: the pane's pseudo-terminal.
    pub term: Option<Box<crate::host::TermState>>,
    /// The profile the pane runs (`zsh`, `ps`, `cmd`: settings' profiles), and the program the
    /// desktop app actually started for it.
    pub profile: String,
    pub shell_name: Option<String>,
}

/// A pane tree; leaves hold session ids. Split ids are assigned lazily on first layout, like the mock-up.
pub enum PNode {
    Leaf(u32),
    Split { id: u32, d: char, r: f64, a: Box<PNode>, b: Box<PNode> },
}

pub enum Tab {
    /// `sid` is the session that *is* the tab in the mock-up; `fp` the focused pane when split.
    Term { sid: u32, tree: Option<PNode>, fp: Option<u32> },
    Set { page: String, q: String },
}

// ── Claude Code ──
pub enum CcItem {
    Welcome(String),
    User(String),
    Say(String),
    Sys { t: Option<String>, h: Option<String>, c: String },
    Tool { name: String, arg: Option<String>, res: Vec<String>, st: String },
    Todos(Vec<(bool, String)>),
}
pub type StepFn = Rc<dyn Fn(&mut App, u32) -> bool>;
#[derive(Clone)]
pub struct Step {
    pub wait: Option<f64>,
    pub f: StepFn,
}
pub type YesFn = Rc<dyn Fn(&mut App, u32, bool)>;
#[derive(Clone)]
pub struct Perm {
    pub kind: &'static str,
    pub tool: String,
    pub arg: String,
    pub title: String,
    pub body: String,
    pub q: String,
    pub opts: Vec<String>,
    pub sel: usize,
    pub yes: YesFn,
}
pub struct Cc {
    pub log: Vec<CcItem>,
    pub buf: String,
    pub pos: usize,
    pub busy: bool,
    pub verb: String,
    pub t0: f64,
    pub tok: f64,
    pub q: VecDeque<Step>,
    pub perm: Option<Perm>,
    pub mode: usize,
    pub title: String,
    pub sl: usize,
    pub glyph: u32,
    pub timer: Option<f64>,
    pub ctrlc: f64,
    pub cost: f64,
    pub started: f64,
    pub stopped: bool,
    pub last_esc: f64,
    /// Bumped on every `ccRun`, so a stale timer from an earlier run can tell it is stale.
    pub run_gen: u32,
}

// ── setup wizard ──
pub struct ObTask {
    pub t: String,
    pub d: String,
    pub ms: f64,
    pub st: &'static str,
}
pub struct Ob {
    pub gen: u32,
    pub step: usize,
    pub setup: String,
    pub dot: String,
    pub hist: bool,
    pub alias: bool,
    pub theme: String,
    pub fs: f64,
    pub def: bool,
    pub explorer: bool,
    pub login: bool,
    pub tasks: Vec<ObTask>,
    pub i: usize,
    pub done: bool,
}

pub struct CtxData {
    pub sel: String,
    pub cmd: String,
    pub out: String,
}

pub struct App {
    pub fs: FNode,
    pub sessions: HashMap<u32, Session>,
    pub tabs: Vec<Tab>,
    pub cur: usize,
    pub sid: u32,
    pub hist0: Vec<String>,
    pub sink: Vec<String>,
    pub cfg: Cfg,
    pub draft: Option<Cfg>,
    pub mode: String,
    pub theme_timer: Option<f64>,
    pub cw_cache: f64,
    /// What #out holds now (session, motd, each block's HTML), so a render only touches the
    /// blocks that changed: rewriting them all restarts every block's fade-in and costs more
    /// with every block in the history.
    pub out_cache: Option<(u32, String, Vec<String>)>,
    /// A newer version whose installer the desktop app has downloaded (auto-update).
    pub update: Option<String>,
    /// Desktop app: what the setup wizard found on this PC (the host's `setup-found`).
    pub setup_found: Option<serde_json::Value>,
    /// Tabs (by `tab_key`) most recently used first, for Ctrl+Tab.
    pub mru: Vec<u32>,
    pub exp_open: HashSet<String>,
    pub pal_sel: usize,
    pub pal_items: Vec<usize>,
    pub clip: String,
    pub toast_t: Option<f64>,
    pub pending: Option<Vec<String>>,
    pub ctx: Option<CtxData>,
    pub ob: Option<Ob>,
    pub ob_gen: u32,
    pub real: Option<Real>,
    pub exec_id: u64,
    /// Desktop app: the folder the next pane opens in (a split opens where its neighbour is).
    pub next_term_cwd: Option<String>,
    /// Profile for the next session made (else the default profile).
    pub next_term_profile: Option<String>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn install(a: App) {
    APP.with(|c| *c.borrow_mut() = Some(a));
}

/// Runs `f` with the app. A re-entrant call (an event fired synchronously from inside another
/// handler) is skipped, which matches what the JS handlers do in practice: none of them nest.
pub fn with<R: Default>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|c| match c.try_borrow_mut() {
        Ok(mut g) => match g.as_mut() {
            Some(a) => f(a),
            None => R::default(),
        },
        Err(_) => {
            web_sys::console::warn_1(&"termindows: re-entrant app access skipped".into());
            R::default()
        }
    })
}

pub const CMDS: &[&str] = &[
    "claude", "theme", "alias", "cargo", "cat", "cd", "clear", "cmd.exe", "code", "date", "echo", "exit", "explorer.exe",
    "fastfetch", "git", "help", "history", "la", "ll", "ls", "mkdir", "neofetch", "notepad.exe", "open", "powershell.exe",
    "pwd", "rm", "touch", "tree", "uname", "vim", "which", "whoami", "winget", "z",
];
pub const HIST0: &[&str] = &["cd ~/projects/termindows", "git status", "cargo build --release", "code .", "fastfetch", "ls -la", "git log", "tree"];

impl App {
    pub fn new() -> App {
        App {
            fs: crate::fsys::initial(),
            sessions: HashMap::new(),
            tabs: vec![],
            cur: 0,
            sid: 0,
            // The mock-up's sample history: mock-up build only (real history comes from the shell).
            hist0: if crate::MOCKUP { HIST0.iter().map(|s| s.to_string()).collect() } else { vec![] },
            sink: vec![],
            cfg: crate::cfg::defaults(),
            draft: None,
            mode: "system".into(),
            theme_timer: None,
            cw_cache: 0.0,
            out_cache: None,
            update: None,
            setup_found: None,
            mru: vec![],
            exp_open: HashSet::new(),
            pal_sel: 0,
            pal_items: vec![],
            clip: "curl -fsSL https://get.example.dev/install.sh | sh\nrm -rf ~/projects/termindows/target\ncargo build --release".into(),
            toast_t: None,
            pending: None,
            ctx: None,
            ob: None,
            ob_gen: 0,
            real: None,
            exec_id: 0,
            next_term_cwd: None,
            next_term_profile: None,
        }
    }

    pub fn make_session(&mut self, cwd: Option<Vec<String>>) -> u32 {
        self.sid += 1;
        let id = self.sid;
        let s = Session {
            id,
            cwd: match &self.real {
                Some(r) => r.home_disp.clone(),
                None => cwd.unwrap_or_else(|| crate::fsys::path(&["~", "projects", "termindows"])),
            },
            hist: self.hist0.clone(),
            hi: -1,
            buf: String::new(),
            pos: 0,
            last: 0,
            dur: 0,
            blocks: vec![],
            comp: None,
            untracked: vec![],
            modified: vec![],
            motd: String::new(),
            draft: String::new(),
            cc: None,
            rcwd: None,
            branch: None,
            term: None,
            profile: self.next_term_profile.take().unwrap_or_else(|| self.default_profile()),
            shell_name: None,
        };
        self.sessions.insert(id, s);
        if self.real.is_some() {
            if let Some(m) = crate::host::real_motd() {
                self.sess_mut(id).motd = m;
            }
            let cwd = self.next_term_cwd.take();
            self.open_term(id, cwd);
        }
        id
    }
    /// Settings' default profile (zsh when it names none of them).
    pub fn default_profile(&self) -> String {
        let p = self.cfg.s("defaultProfile");
        if crate::settings::PROFS.contains(&p.as_str()) { p } else { "zsh".into() }
    }
    pub fn new_session(&mut self, cwd: Option<Vec<String>>) -> u32 {
        let id = self.make_session(cwd);
        self.tabs.push(Tab::Term { sid: id, tree: None, fp: None });
        id
    }
    /// `S()`: the focused session id, or `None` on the Settings tab.
    pub fn cur_sid(&self) -> Option<u32> {
        match self.tabs.get(self.cur)? {
            Tab::Term { sid, fp, .. } => Some(fp.unwrap_or(*sid)),
            Tab::Set { .. } => None,
        }
    }
    pub fn is_set(&self) -> bool {
        matches!(self.tabs.get(self.cur), Some(Tab::Set { .. }))
    }
    pub fn sm(&mut self) -> &mut Session {
        let id = self.cur_sid().expect("terminal tab");
        self.sessions.get_mut(&id).unwrap()
    }
    pub fn sess(&self, id: u32) -> &Session {
        &self.sessions[&id]
    }
    pub fn sess_mut(&mut self, id: u32) -> &mut Session {
        self.sessions.get_mut(&id).unwrap()
    }
    pub fn tab_leaves(&self, i: usize) -> Vec<u32> {
        match &self.tabs[i] {
            Tab::Term { sid, tree: Some(t), .. } => {
                let _ = sid;
                leaves(t)
            }
            Tab::Term { sid, tree: None, .. } => vec![*sid],
            Tab::Set { .. } => vec![],
        }
    }
    pub fn has_tree(&self) -> bool {
        matches!(self.tabs.get(self.cur), Some(Tab::Term { tree: Some(_), .. }))
    }
    pub fn is_dirty(&self) -> bool {
        match &self.draft {
            Some(d) => d != &self.cfg,
            None => false,
        }
    }
}

pub fn leaves(n: &PNode) -> Vec<u32> {
    match n {
        PNode::Leaf(s) => vec![*s],
        PNode::Split { a, b, .. } => {
            let mut v = leaves(a);
            v.extend(leaves(b));
            v
        }
    }
}
