//! A terminal emulator, written from scratch for termindows: a VT500/xterm parser driving a
//! character grid with scrollback, the alternate screen, scrolling regions, insert/delete,
//! SGR colours (16, 256, 24-bit), DEC line drawing, and the replies programs ask for
//! (cursor position, device attributes). It has no I/O: feed it the shell's output with
//! [`Terminal::feed`], read the screen back, send [`Terminal::take_replies`] to the shell.

mod keys;
mod width;

pub use keys::{encode_key, KeyMods};
pub use width::width;

use std::collections::VecDeque;

// ── Cells and lines ──

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    Default,
    /// 0–255: the 16 ANSI colours then the 256-colour cube and greys.
    Idx(u8),
    Rgb(u8, u8, u8),
}

pub const BOLD: u8 = 1;
pub const DIM: u8 = 2;
pub const ITALIC: u8 = 4;
pub const UNDERLINE: u8 = 8;
pub const INVERSE: u8 = 16;
pub const HIDDEN: u8 = 32;
pub const STRIKE: u8 = 64;
pub const BLINK: u8 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub flags: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    /// Combining marks after `ch`.
    pub comb: Option<Box<str>>,
    pub style: Style,
    /// 0: one column, 1: first half of a wide character, 2: its second half (renders nothing).
    pub wide: u8,
}

impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', comb: None, style: Style::default(), wide: 0 }
    }
}

impl Cell {
    fn blank(bg: Color) -> Cell {
        Cell { style: Style { bg, ..Style::default() }, ..Cell::default() }
    }
    pub fn is_blank(&self) -> bool {
        self.ch == ' ' && self.comb.is_none() && self.style.bg == Color::Default && self.style.flags & (INVERSE | UNDERLINE | STRIKE) == 0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// Only the written part; missing cells are blank.
    pub cells: Vec<Cell>,
    /// The line continues on the next one (autowrap), so copying joins them.
    pub wrapped: bool,
}

impl Line {
    pub fn text(&self) -> String {
        let mut s = String::new();
        for c in &self.cells {
            if c.wide == 2 {
                continue;
            }
            s.push(c.ch);
            if let Some(m) = &c.comb {
                s.push_str(m);
            }
        }
        s.trim_end().to_string()
    }
    pub fn is_blank(&self) -> bool {
        self.cells.iter().all(Cell::is_blank)
    }
    fn cell_mut(&mut self, col: usize) -> &mut Cell {
        if self.cells.len() <= col {
            self.cells.resize(col + 1, Cell::default());
        }
        &mut self.cells[col]
    }
}

// ── A screen: the grid plus its scrollback ──

#[derive(Clone, Debug)]
struct Cursor {
    row: usize,
    col: usize,
    style: Style,
    /// Set after writing the last column: the next character wraps first (xterm's "pending wrap").
    pending_wrap: bool,
    origin: bool,
    charsets: [bool; 2],
    gl: usize,
}

impl Default for Cursor {
    fn default() -> Self {
        Cursor { row: 0, col: 0, style: Style::default(), pending_wrap: false, origin: false, charsets: [false, false], gl: 0 }
    }
}

#[derive(Clone, Debug)]
pub struct Screen {
    /// Scrollback followed by the `rows` visible lines.
    lines: VecDeque<Line>,
    rows: usize,
    cols: usize,
    cur: Cursor,
    saved: Option<Cursor>,
    top: usize,
    bottom: usize,
    max_scrollback: usize,
    /// Lines dropped from the front of `lines`, so absolute line numbers stay valid.
    dropped: usize,
    tabs: Vec<bool>,
    /// Top line of the screen when a program last erased it whole (ED 2, or ED 0 from home) or
    /// moved the cursor to its top row, since `reset_marks`: a program redrawing the whole screen
    /// (top, watch) starts its output there.
    cleared: Option<usize>,
}

impl Screen {
    fn new(rows: usize, cols: usize, max_scrollback: usize) -> Screen {
        let mut s = Screen {
            lines: VecDeque::new(),
            rows,
            cols,
            cur: Cursor::default(),
            saved: None,
            top: 0,
            bottom: rows - 1,
            max_scrollback,
            dropped: 0,
            tabs: vec![],
            cleared: None,
        };
        for _ in 0..rows {
            s.lines.push_back(Line::default());
        }
        s.reset_tabs();
        s
    }
    fn reset_tabs(&mut self) {
        self.tabs = (0..self.cols).map(|i| i % 8 == 0 && i > 0).collect();
    }
    fn base(&self) -> usize {
        self.lines.len() - self.rows
    }
    fn vis(&mut self, row: usize) -> &mut Line {
        let b = self.base();
        &mut self.lines[b + row]
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    pub fn cols(&self) -> usize {
        self.cols
    }
    /// The visible line `row` (0 = top).
    pub fn row(&self, row: usize) -> &Line {
        &self.lines[self.base() + row]
    }
    /// Absolute number of the cursor's line (never reused, even after scrollback is trimmed).
    pub fn cursor_abs(&self) -> usize {
        self.dropped + self.base() + self.cur.row
    }
    pub fn cursor(&self) -> (usize, usize) {
        (self.cur.row, self.cur.col.min(self.cols - 1))
    }
    /// Absolute number one past the last line.
    pub fn end_abs(&self) -> usize {
        self.dropped + self.lines.len()
    }
    pub fn line_abs(&self, abs: usize) -> Option<&Line> {
        abs.checked_sub(self.dropped).and_then(|i| self.lines.get(i))
    }
    /// Top of the screen when it was last erased whole since [`reset_marks`](Self::reset_marks).
    pub fn cleared(&self) -> Option<usize> {
        self.cleared
    }
    pub fn reset_marks(&mut self) {
        self.cleared = None;
    }
    /// Forgets scrollback lines before absolute line `abs`.
    pub fn trim_before(&mut self, abs: usize) {
        while self.dropped < abs && self.lines.len() > self.rows {
            self.lines.pop_front();
            self.dropped += 1;
        }
    }
    fn trim(&mut self) {
        while self.lines.len() > self.rows + self.max_scrollback {
            self.lines.pop_front();
            self.dropped += 1;
        }
    }

    /// Scrolls the region `top..=bottom` up by `n`; on the full screen of the primary buffer the
    /// lines go to scrollback.
    fn scroll_up(&mut self, n: usize, bg: Color) {
        let (top, bottom) = (self.top, self.bottom);
        let n = n.min(bottom - top + 1);
        if top == 0 && bottom == self.rows - 1 && self.max_scrollback > 0 {
            for _ in 0..n {
                self.lines.push_back(blank_line(bg));
            }
            self.trim();
            return;
        }
        let b = self.base();
        for _ in 0..n {
            self.lines.remove(b + top);
            self.lines.insert(b + bottom, blank_line(bg));
        }
    }
    fn scroll_down(&mut self, n: usize, bg: Color) {
        let (top, bottom) = (self.top, self.bottom);
        let n = n.min(bottom - top + 1);
        let b = self.base();
        for _ in 0..n {
            self.lines.remove(b + bottom);
            self.lines.insert(b + top, blank_line(bg));
        }
    }

    fn resize(&mut self, rows: usize, cols: usize) {
        if rows > self.rows {
            let add = rows - self.rows;
            // Bring lines back from scrollback first, like xterm, so the cursor keeps its line.
            let from_back = add.min(self.base());
            self.cur.row += from_back;
            for _ in from_back..add {
                self.lines.push_back(Line::default());
            }
        } else if rows < self.rows {
            let mut remove = self.rows - rows;
            // Drop empty lines below the cursor before pushing lines into scrollback.
            while remove > 0 && self.cur.row < self.rows - 1 && self.lines.back().map(Line::is_blank).unwrap_or(false) {
                self.lines.pop_back();
                self.rows -= 1;
                remove -= 1;
            }
            self.cur.row = self.cur.row.saturating_sub(remove);
            if self.max_scrollback == 0 {
                for _ in 0..remove {
                    self.lines.pop_front();
                }
            }
        }
        self.rows = rows;
        while self.lines.len() < rows {
            self.lines.push_back(Line::default());
        }
        self.cols = cols;
        self.cur.row = self.cur.row.min(rows - 1);
        self.cur.col = self.cur.col.min(cols - 1);
        self.cur.pending_wrap = false;
        self.top = 0;
        self.bottom = rows - 1;
        self.reset_tabs();
        self.trim();
    }
}

fn blank_line(bg: Color) -> Line {
    if bg == Color::Default {
        Line::default()
    } else {
        Line { cells: vec![], wrapped: false }
    }
}

// ── The parser ──

#[derive(Clone, Debug, PartialEq)]
enum State {
    Ground,
    Esc,
    /// ESC followed by an intermediate byte (`(`, `)`, `#`, `%`, ` `…).
    EscInter(char),
    Csi,
    Osc,
    OscEsc,
    /// DCS, SOS, PM and APC strings: skipped up to ST.
    Str,
    StrEsc,
}

/// Something the shell asked for that is not drawn: a title, a working directory, a mark.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Title(String),
    /// Any other OSC, as `number;payload`.
    Osc(String),
    Bell,
}

pub struct Terminal {
    primary: Screen,
    alt: Screen,
    alt_on: bool,
    state: State,
    params: String,
    inter: String,
    osc: String,
    /// The last printed character, for REP.
    last: Option<char>,
    pub cursor_visible: bool,
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub bracketed_paste: bool,
    pub autowrap: bool,
    pub insert: bool,
    /// Mouse reporting requested (1000/1002/1003) and SGR encoding (1006).
    pub mouse: u16,
    pub mouse_sgr: bool,
    replies: Vec<u8>,
    events: Vec<Event>,
}

const DEC_GRAPHICS: &[char] = &[
    '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻', '─', '⎼', '⎽', '├', '┤', '┴', '┬', '│', '≤', '≥', 'π', '≠', '£', '·',
];

impl Terminal {
    pub fn new(rows: usize, cols: usize, scrollback: usize) -> Terminal {
        let (rows, cols) = (rows.max(1), cols.max(2));
        Terminal {
            primary: Screen::new(rows, cols, scrollback),
            alt: Screen::new(rows, cols, 0),
            alt_on: false,
            state: State::Ground,
            params: String::new(),
            inter: String::new(),
            osc: String::new(),
            last: None,
            cursor_visible: true,
            app_cursor: false,
            app_keypad: false,
            bracketed_paste: false,
            autowrap: true,
            insert: false,
            mouse: 0,
            mouse_sgr: false,
            replies: vec![],
            events: vec![],
        }
    }

    pub fn screen(&self) -> &Screen {
        if self.alt_on {
            &self.alt
        } else {
            &self.primary
        }
    }
    fn sc(&mut self) -> &mut Screen {
        if self.alt_on {
            &mut self.alt
        } else {
            &mut self.primary
        }
    }
    pub fn primary(&self) -> &Screen {
        &self.primary
    }
    pub fn primary_mut(&mut self) -> &mut Screen {
        &mut self.primary
    }
    /// Full-screen programs (vim, less, htop) draw on the alternate screen.
    pub fn alt_screen(&self) -> bool {
        self.alt_on
    }
    pub fn size(&self) -> (usize, usize) {
        (self.primary.rows, self.primary.cols)
    }
    pub fn resize(&mut self, rows: usize, cols: usize) {
        let (rows, cols) = (rows.max(1), cols.max(2));
        self.primary.resize(rows, cols);
        self.alt.resize(rows, cols);
    }
    /// Bytes to write back to the shell (answers to queries).
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn feed(&mut self, s: &str) {
        for c in s.chars() {
            self.step(c);
        }
    }

    /// Like [`feed`](Self::feed), but stops right after the first title/OSC/bell, so the caller
    /// sees the screen exactly as it was when the shell sent it. Returns the bytes consumed.
    pub fn feed_until_event(&mut self, s: &str) -> (usize, Option<Event>) {
        for (i, c) in s.char_indices() {
            self.step(c);
            if !self.events.is_empty() {
                let ev = self.events.remove(0);
                return (i + c.len_utf8(), Some(ev));
            }
        }
        (s.len(), None)
    }

    fn step(&mut self, c: char) {
        // C0 controls act in the middle of most sequences (except strings).
        match self.state {
            State::Osc => {
                match c {
                    '\x07' => self.end_osc(true),
                    '\x1b' => self.state = State::OscEsc,
                    '\x18' | '\x1a' => self.state = State::Ground,
                    _ => {
                        if self.osc.len() < 1 << 20 {
                            self.osc.push(c)
                        }
                    }
                }
                return;
            }
            State::OscEsc => {
                if c == '\\' {
                    self.end_osc(false);
                } else {
                    self.end_osc(false);
                    self.state = State::Esc;
                    self.step(c);
                }
                return;
            }
            State::Str => {
                match c {
                    '\x1b' => self.state = State::StrEsc,
                    '\x07' | '\x18' | '\x1a' => self.state = State::Ground,
                    _ => {}
                }
                return;
            }
            State::StrEsc => {
                self.state = if c == '\\' { State::Ground } else { State::Str };
                return;
            }
            _ => {}
        }
        if (c as u32) < 0x20 || c == '\x7f' {
            match c {
                '\x1b' => {
                    self.state = State::Esc;
                    self.params.clear();
                    self.inter.clear();
                }
                '\x18' | '\x1a' => self.state = State::Ground,
                '\x7f' => {}
                _ => self.control(c),
            }
            return;
        }
        match self.state.clone() {
            State::Ground => self.print(c),
            State::Esc => self.esc(c),
            State::EscInter(i) => {
                self.state = State::Ground;
                self.esc_inter(i, c);
            }
            State::Csi => {
                if ('0'..='?').contains(&c) {
                    if self.params.len() < 256 {
                        self.params.push(c);
                    }
                } else if (' '..='/').contains(&c) {
                    self.inter.push(c);
                } else if ('@'..='~').contains(&c) {
                    self.state = State::Ground;
                    self.csi(c);
                } else {
                    self.state = State::Ground;
                }
            }
            _ => {}
        }
    }

    fn control(&mut self, c: char) {
        match c {
            '\x07' => self.events.push(Event::Bell),
            '\x08' => {
                let s = self.sc();
                s.cur.pending_wrap = false;
                s.cur.col = s.cur.col.min(s.cols - 1).saturating_sub(1);
            }
            '\t' => self.tab(1),
            '\n' | '\x0b' | '\x0c' => self.linefeed(),
            '\r' => {
                let s = self.sc();
                s.cur.col = 0;
                s.cur.pending_wrap = false;
            }
            '\x0e' => self.sc().cur.gl = 1,
            '\x0f' => self.sc().cur.gl = 0,
            _ => {}
        }
    }

    fn tab(&mut self, n: usize) {
        let s = self.sc();
        for _ in 0..n {
            let mut c = s.cur.col + 1;
            while c < s.cols - 1 && !s.tabs.get(c).copied().unwrap_or(false) {
                c += 1;
            }
            s.cur.col = c.min(s.cols - 1);
        }
        s.cur.pending_wrap = false;
    }

    fn linefeed(&mut self) {
        let bg = self.sc().cur.style.bg;
        let s = self.sc();
        s.cur.pending_wrap = false;
        if s.cur.row == s.bottom {
            s.scroll_up(1, bg);
        } else if s.cur.row < s.rows - 1 {
            s.cur.row += 1;
        }
    }
    fn reverse_index(&mut self) {
        let bg = self.sc().cur.style.bg;
        let s = self.sc();
        if s.cur.row == s.top {
            s.scroll_down(1, bg);
        } else if s.cur.row > 0 {
            s.cur.row -= 1;
        }
    }

    fn print(&mut self, c: char) {
        let (autowrap, insert) = (self.autowrap, self.insert);
        let s = self.sc();
        let c = if s.cur.charsets[s.cur.gl] && ('`'..='~').contains(&c) { DEC_GRAPHICS[c as usize - '`' as usize] } else { c };
        let w = width(c);
        if w == 0 {
            // A combining mark joins the previous cell.
            let (row, col) = (s.cur.row, if s.cur.pending_wrap { s.cur.col } else { s.cur.col.saturating_sub(1) });
            let line = s.vis(row);
            if let Some(cell) = line.cells.get_mut(col) {
                let mut m = cell.comb.take().map(String::from).unwrap_or_default();
                m.push(c);
                cell.comb = Some(m.into_boxed_str());
            }
            return;
        }
        if s.cur.pending_wrap && autowrap {
            let r = s.cur.row;
            s.vis(r).wrapped = true;
            s.cur.col = 0;
            s.cur.pending_wrap = false;
            self.linefeed();
        }
        let s = self.sc();
        if w == 2 && s.cur.col == s.cols - 1 {
            if autowrap {
                let r = s.cur.row;
                s.vis(r).wrapped = true;
                s.cur.col = 0;
                self.linefeed();
            } else {
                return;
            }
        }
        let s = self.sc();
        let (row, col, cols, style) = (s.cur.row, s.cur.col, s.cols, s.cur.style);
        let line = s.vis(row);
        if insert {
            if line.cells.len() > col {
                for _ in 0..w {
                    line.cells.insert(col, Cell::default());
                }
                line.cells.truncate(cols);
            }
        }
        // Overwriting half of a wide character blanks the other half.
        if let Some(old) = line.cells.get(col) {
            if old.wide == 2 && col > 0 {
                line.cells[col - 1] = Cell::default();
            }
        }
        if let Some(old) = line.cells.get(col + w) {
            if old.wide == 2 {
                line.cells[col + w] = Cell::default();
            }
        }
        *line.cell_mut(col) = Cell { ch: c, comb: None, style, wide: if w == 2 { 1 } else { 0 } };

        if w == 2 {
            *line.cell_mut(col + 1) = Cell { ch: ' ', comb: None, style, wide: 2 };
        }
        let s = self.sc();
        if col + w >= cols {
            s.cur.col = cols - 1;
            s.cur.pending_wrap = true;
        } else {
            s.cur.col = col + w;
        }
        self.last = Some(c);
    }

    fn esc(&mut self, c: char) {
        self.state = State::Ground;
        match c {
            '[' => {
                self.state = State::Csi;
                self.params.clear();
                self.inter.clear();
            }
            ']' => {
                self.state = State::Osc;
                self.osc.clear();
            }
            'P' | 'X' | '^' | '_' => self.state = State::Str,
            ' '..='/' => self.state = State::EscInter(c),
            '7' => self.save_cursor(),
            '8' => self.restore_cursor(),
            'D' => self.linefeed(),
            'E' => {
                self.linefeed();
                self.sc().cur.col = 0;
            }
            'M' => self.reverse_index(),
            'H' => {
                let s = self.sc();
                let c = s.cur.col.min(s.cols - 1);
                if let Some(t) = s.tabs.get_mut(c) {
                    *t = true;
                }
            }
            'c' => self.full_reset(),
            '=' => self.app_keypad = true,
            '>' => self.app_keypad = false,
            'n' | 'o' | '|' | '}' | '~' => {}
            _ => {}
        }
    }

    fn esc_inter(&mut self, i: char, c: char) {
        match i {
            '(' | ')' => {
                let g = if i == '(' { 0 } else { 1 };
                self.sc().cur.charsets[g] = c == '0';
            }
            '#' if c == '8' => {
                // DECALN: fill the screen with E.
                let s = self.sc();
                for r in 0..s.rows {
                    let cols = s.cols;
                    let l = s.vis(r);
                    l.cells = vec![Cell { ch: 'E', ..Cell::default() }; cols];
                }
            }
            _ => {}
        }
    }

    fn full_reset(&mut self) {
        let (rows, cols) = self.size();
        let sb = self.primary.max_scrollback;
        let dropped = self.primary.end_abs();
        self.primary = Screen::new(rows, cols, sb);
        self.primary.dropped = dropped;
        self.alt = Screen::new(rows, cols, 0);
        self.alt_on = false;
        self.cursor_visible = true;
        self.app_cursor = false;
        self.app_keypad = false;
        self.bracketed_paste = false;
        self.autowrap = true;
        self.insert = false;
        self.mouse = 0;
        self.mouse_sgr = false;
    }

    fn save_cursor(&mut self) {
        let s = self.sc();
        s.saved = Some(s.cur.clone());
    }
    fn restore_cursor(&mut self) {
        let s = self.sc();
        if let Some(c) = s.saved.clone() {
            s.cur = c;
            s.cur.row = s.cur.row.min(s.rows - 1);
            s.cur.col = s.cur.col.min(s.cols - 1);
        } else {
            s.cur = Cursor::default();
        }
    }

    /// `bel`: the string ended with BEL rather than ST; answers end the same way (as xterm's do).
    fn end_osc(&mut self, bel: bool) {
        self.state = State::Ground;
        let osc = std::mem::take(&mut self.osc);
        let (num, rest) = osc.split_once(';').unwrap_or((osc.as_str(), ""));
        match num {
            "0" | "2" => self.events.push(Event::Title(rest.to_string())),
            "1" => {}
            "10" | "11" | "12" if rest == "?" => {
                // Foreground/background/cursor colour queries: answer a neutral dark theme.
                let rgb = match num {
                    "11" => "1e1e/1e1e/2e2e",
                    _ => "cdcd/d6d6/f4f4",
                };
                let end = if bel { "\x07" } else { "\x1b\\" };
                self.replies.extend(format!("\x1b]{num};rgb:{rgb}{end}").bytes());
            }
            _ => self.events.push(Event::Osc(osc)),
        }
    }

    fn set_mode(&mut self, private: bool, n: u16, on: bool) {
        if !private {
            if n == 4 {
                self.insert = on;
            }
            return;
        }
        match n {
            1 => self.app_cursor = on,
            6 => {
                let s = self.sc();
                s.cur.origin = on;
                s.cur.row = if on { s.top } else { 0 };
                s.cur.col = 0;
            }
            7 => self.autowrap = on,
            25 => self.cursor_visible = on,
            47 | 1047 | 1049 => {
                if on == self.alt_on {
                    return;
                }
                if on {
                    if n == 1049 {
                        self.save_cursor();
                    }
                    let (rows, cols) = self.size();
                    let cur = self.primary.cur.clone();
                    self.alt = Screen::new(rows, cols, 0);
                    self.alt.cur = cur;
                    self.alt.cur.pending_wrap = false;
                    self.alt_on = true;
                } else {
                    self.alt_on = false;
                    if n == 1049 {
                        self.restore_cursor();
                    }
                }
            }
            1000 | 1002 | 1003 => self.mouse = if on { n } else { 0 },
            1006 => self.mouse_sgr = on,
            2004 => self.bracketed_paste = on,
            _ => {}
        }
    }

    fn csi(&mut self, f: char) {
        let raw = std::mem::take(&mut self.params);
        let private = raw.starts_with(['?', '>', '<', '=']).then(|| raw.chars().next().unwrap());
        let body = if private.is_some() { &raw[1..] } else { &raw[..] };
        let p: Vec<u16> = if body.is_empty() { vec![] } else { body.split([';', ':']).map(|x| x.parse::<u32>().unwrap_or(0).min(65535) as u16).collect() };
        let a = |i: usize, d: u16| -> usize { p.get(i).copied().filter(|v| *v != 0).unwrap_or(d) as usize };
        let inter = std::mem::take(&mut self.inter);
        if !inter.is_empty() {
            // DECSCUSR (cursor shape), DECSTR (soft reset)…
            if inter == "!" && f == 'p' {
                self.cursor_visible = true;
                self.insert = false;
                self.autowrap = true;
                self.app_cursor = false;
                let s = self.sc();
                s.top = 0;
                s.bottom = s.rows - 1;
                s.cur.style = Style::default();
                s.cur.origin = false;
            }
            return;
        }
        let bg = self.sc().cur.style.bg;
        match (private, f) {
            (None, 'A') | (None, 'k') => {
                let n = a(0, 1);
                let s = self.sc();
                let min = if s.cur.row >= s.top { s.top } else { 0 };
                s.cur.row = s.cur.row.saturating_sub(n).max(min);
                s.cur.pending_wrap = false;
            }
            (None, 'B') | (None, 'e') => {
                let n = a(0, 1);
                let s = self.sc();
                let max = if s.cur.row <= s.bottom { s.bottom } else { s.rows - 1 };
                s.cur.row = (s.cur.row + n).min(max);
                s.cur.pending_wrap = false;
            }
            (None, 'C') | (None, 'a') => {
                let n = a(0, 1);
                let s = self.sc();
                s.cur.col = (s.cur.col.min(s.cols - 1) + n).min(s.cols - 1);
                s.cur.pending_wrap = false;
            }
            (None, 'D') | (None, 'j') => {
                let n = a(0, 1);
                let s = self.sc();
                s.cur.col = s.cur.col.min(s.cols - 1).saturating_sub(n);
                s.cur.pending_wrap = false;
            }
            (None, 'E') | (None, 'F') => {
                let n = a(0, 1);
                let s = self.sc();
                s.cur.row = if f == 'E' { (s.cur.row + n).min(s.bottom.max(s.cur.row)) } else { s.cur.row.saturating_sub(n).max(if s.cur.row >= s.top { s.top } else { 0 }) };
                s.cur.col = 0;
                s.cur.pending_wrap = false;
            }
            (None, 'G') | (None, '`') => {
                let n = a(0, 1);
                let s = self.sc();
                s.cur.col = (n - 1).min(s.cols - 1);
                s.cur.pending_wrap = false;
            }
            (None, 'H') | (None, 'f') => {
                let (r, c) = (a(0, 1), a(1, 1));
                let s = self.sc();
                let (off, max) = if s.cur.origin { (s.top, s.bottom) } else { (0, s.rows - 1) };
                s.cur.row = (off + r - 1).min(max);
                if s.cur.row == 0 {
                    // Back to the top of the screen: a program redrawing it whole (top, watch).
                    s.cleared = Some(s.dropped + s.base());
                }
                s.cur.col = (c - 1).min(s.cols - 1);
                s.cur.pending_wrap = false;
            }
            (None, 'd') => {
                let r = a(0, 1);
                let s = self.sc();
                let (off, max) = if s.cur.origin { (s.top, s.bottom) } else { (0, s.rows - 1) };
                s.cur.row = (off + r - 1).min(max);
                s.cur.pending_wrap = false;
            }
            (None, 'I') => self.tab(a(0, 1)),
            (None, 'Z') => {
                let n = a(0, 1);
                let s = self.sc();
                for _ in 0..n {
                    let mut c = s.cur.col.min(s.cols - 1);
                    c = c.saturating_sub(1);
                    while c > 0 && !s.tabs.get(c).copied().unwrap_or(false) {
                        c -= 1;
                    }
                    s.cur.col = c;
                }
            }
            (None, 'J') | (Some('?'), 'J') => {
                let mode = p.first().copied().unwrap_or(0);
                let s = self.sc();
                let (row, col, cols) = (s.cur.row, s.cur.col.min(s.cols - 1), s.cols);
                let rows = s.rows;
                match mode {
                    0 => {
                        erase_line(s.vis(row), col, usize::MAX, bg, cols);
                        for r in row + 1..rows {
                            erase_line(s.vis(r), 0, usize::MAX, bg, cols);
                        }
                        if row == 0 && col == 0 {
                            s.cleared = Some(s.dropped + s.base());
                        }
                    }
                    1 => {
                        for r in 0..row {
                            erase_line(s.vis(r), 0, usize::MAX, bg, cols);
                        }
                        erase_line(s.vis(row), 0, col + 1, bg, cols);
                    }
                    2 => {
                        for r in 0..rows {
                            erase_line(s.vis(r), 0, usize::MAX, bg, cols);
                        }
                        s.cleared = Some(s.dropped + s.base());
                    }
                    3 => {
                        let b = s.base();
                        for _ in 0..b {
                            s.lines.pop_front();
                            s.dropped += 1;
                        }
                    }
                    _ => {}
                }
            }
            (None, 'K') | (Some('?'), 'K') => {
                let mode = p.first().copied().unwrap_or(0);
                let s = self.sc();
                let (row, col, cols) = (s.cur.row, s.cur.col.min(s.cols - 1), s.cols);
                let l = s.vis(row);
                match mode {
                    0 => erase_line(l, col, usize::MAX, bg, cols),
                    1 => erase_line(l, 0, col + 1, bg, cols),
                    2 => erase_line(l, 0, usize::MAX, bg, cols),
                    _ => {}
                }
                l.wrapped = false;
            }
            (None, 'X') => {
                let n = a(0, 1);
                let s = self.sc();
                let (row, col, cols) = (s.cur.row, s.cur.col.min(s.cols - 1), s.cols);
                erase_line(s.vis(row), col, col + n, bg, cols);
            }
            (None, 'P') => {
                let n = a(0, 1);
                let s = self.sc();
                let (row, col) = (s.cur.row, s.cur.col.min(s.cols - 1));
                let l = s.vis(row);
                if col < l.cells.len() {
                    let end = (col + n).min(l.cells.len());
                    l.cells.drain(col..end);
                }
            }
            (None, '@') => {
                let n = a(0, 1);
                let s = self.sc();
                let (row, col, cols) = (s.cur.row, s.cur.col.min(s.cols - 1), s.cols);
                let l = s.vis(row);
                if col < l.cells.len() {
                    for _ in 0..n.min(cols) {
                        l.cells.insert(col, Cell::blank(bg));
                    }
                    l.cells.truncate(cols);
                }
            }
            (None, 'L') | (None, 'M') => {
                let n = a(0, 1);
                let s = self.sc();
                if s.cur.row < s.top || s.cur.row > s.bottom {
                    return;
                }
                let (top, b) = (s.top, s.base());
                s.top = s.cur.row;
                // Insert/delete lines = scroll the region from the cursor down, without scrollback.
                let max_sb = s.max_scrollback;
                s.max_scrollback = 0;
                if f == 'L' {
                    s.scroll_down(n, bg);
                } else {
                    s.scroll_up(n, bg);
                }
                s.max_scrollback = max_sb;
                s.top = top;
                let _ = b;
                s.cur.col = 0;
                s.cur.pending_wrap = false;
            }
            (None, 'S') => {
                let n = a(0, 1);
                let s = self.sc();
                let max_sb = s.max_scrollback;
                if s.top != 0 || s.bottom != s.rows - 1 {
                    s.max_scrollback = 0;
                }
                s.scroll_up(n, bg);
                s.max_scrollback = max_sb;
            }
            (None, 'T') if p.len() <= 1 => {
                let n = a(0, 1);
                self.sc().scroll_down(n, bg);
            }
            (None, 'b') => {
                if let Some(c) = self.last {
                    for _ in 0..a(0, 1).min(4096) {
                        self.print(c);
                    }
                }
            }
            (None, 'g') => {
                let s = self.sc();
                match p.first().copied().unwrap_or(0) {
                    0 => {
                        let c = s.cur.col.min(s.cols - 1);
                        if let Some(t) = s.tabs.get_mut(c) {
                            *t = false;
                        }
                    }
                    3 => s.tabs.iter_mut().for_each(|t| *t = false),
                    _ => {}
                }
            }
            (None, 'h') | (None, 'l') | (Some('?'), 'h') | (Some('?'), 'l') => {
                for n in &p {
                    self.set_mode(private.is_some(), *n, f == 'h');
                }
            }
            (None, 'm') => self.sgr(&p),
            (None, 'n') => match p.first().copied().unwrap_or(0) {
                5 => self.replies.extend(b"\x1b[0n"),
                6 => {
                    let s = self.screen();
                    let row = if s.cur.origin { s.cur.row - s.top } else { s.cur.row };
                    let r = format!("\x1b[{};{}R", row + 1, s.cur.col.min(s.cols - 1) + 1);
                    self.replies.extend(r.bytes());
                }
                _ => {}
            },
            (None, 'c') => self.replies.extend(b"\x1b[?62;22c"),
            (Some('>'), 'c') => self.replies.extend(b"\x1b[>0;10;1c"),
            (None, 'r') => {
                let rows = self.size().0;
                let (t, b) = (a(0, 1), a(1, rows.min(65535) as u16));
                let s = self.sc();
                if t < b && b <= rows {
                    s.top = t - 1;
                    s.bottom = b - 1;
                    s.cur.row = if s.cur.origin { s.top } else { 0 };
                    s.cur.col = 0;
                    s.cur.pending_wrap = false;
                }
            }
            (None, 's') => self.save_cursor(),
            (None, 'u') => self.restore_cursor(),
            (None, 't') => {
                // Window size in characters, for programs that ask.
                if p.first() == Some(&18) {
                    let (r, c) = self.size();
                    self.replies.extend(format!("\x1b[8;{r};{c}t").bytes());
                }
            }
            _ => {}
        }
    }

    fn sgr(&mut self, p: &[u16]) {
        let st = &mut self.sc().cur.style;
        if p.is_empty() {
            *st = Style::default();
            return;
        }
        let mut i = 0;
        while i < p.len() {
            match p[i] {
                0 => *st = Style::default(),
                1 => st.flags |= BOLD,
                2 => st.flags |= DIM,
                3 => st.flags |= ITALIC,
                4 => st.flags |= UNDERLINE,
                5 | 6 => st.flags |= BLINK,
                7 => st.flags |= INVERSE,
                8 => st.flags |= HIDDEN,
                9 => st.flags |= STRIKE,
                21 => st.flags |= UNDERLINE,
                22 => st.flags &= !(BOLD | DIM),
                23 => st.flags &= !ITALIC,
                24 => st.flags &= !UNDERLINE,
                25 => st.flags &= !BLINK,
                27 => st.flags &= !INVERSE,
                28 => st.flags &= !HIDDEN,
                29 => st.flags &= !STRIKE,
                30..=37 => st.fg = Color::Idx((p[i] - 30) as u8),
                39 => st.fg = Color::Default,
                40..=47 => st.bg = Color::Idx((p[i] - 40) as u8),
                49 => st.bg = Color::Default,
                90..=97 => st.fg = Color::Idx((p[i] - 90 + 8) as u8),
                100..=107 => st.bg = Color::Idx((p[i] - 100 + 8) as u8),
                38 | 48 | 58 => {
                    let sel = p[i];
                    let c = match p.get(i + 1) {
                        Some(5) => {
                            let c = p.get(i + 2).map(|n| Color::Idx(*n as u8));
                            i += 2;
                            c
                        }
                        Some(2) => {
                            // 38;2;r;g;b, or 38:2:colourspace:r:g:b when six values follow.
                            let skip = if p.len() - i >= 6 && p.len() - i == 6 { 1 } else { 0 };
                            let g = |k: usize| p.get(i + 2 + skip + k).copied().unwrap_or(0) as u8;
                            let c = Color::Rgb(g(0), g(1), g(2));
                            i += 4 + skip;
                            Some(c)
                        }
                        _ => None,
                    };
                    match (sel, c) {
                        (38, Some(c)) => st.fg = c,
                        (48, Some(c)) => st.bg = c,
                        _ => {}
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
}

/// Blanks columns `from..to` of a line, never past the screen's width `cols`. With the default
/// background, blanks at the end of a line are simply dropped; with a coloured one they are cells.
fn erase_line(l: &mut Line, from: usize, to: usize, bg: Color, cols: usize) {
    let to = to.min(cols);
    if from >= to {
        return;
    }
    if bg == Color::Default && to >= l.cells.len() {
        l.cells.truncate(from);
        return;
    }
    for c in from..to {
        *l.cell_mut(c) = Cell::blank(bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rows: usize, cols: usize, s: &str) -> Terminal {
        let mut t = Terminal::new(rows, cols, 100);
        t.feed(s);
        t
    }
    fn rows(t: &Terminal) -> Vec<String> {
        let s = t.screen();
        (0..s.rows()).map(|r| s.row(r).text()).collect()
    }

    #[test]
    fn text_and_newlines() {
        let t = t(3, 10, "hello\r\nworld");
        assert_eq!(rows(&t), ["hello", "world", ""]);
        assert_eq!(t.screen().cursor(), (1, 5));
    }
    #[test]
    fn scrollback() {
        let t = t(2, 10, "a\r\nb\r\nc\r\nd");
        assert_eq!(rows(&t), ["c", "d"]);
        assert_eq!(t.primary().line_abs(0).unwrap().text(), "a");
        assert_eq!(t.primary().cursor_abs(), 3);
    }
    #[test]
    fn autowrap_pending() {
        let t = t(3, 4, "abcd");
        assert_eq!(t.screen().cursor(), (0, 3));
        let mut t = t;
        t.feed("e");
        assert_eq!(rows(&t), ["abcd", "e", ""]);
        assert!(t.screen().row(0).wrapped);
    }
    #[test]
    fn carriage_return_overwrite() {
        let t = t(2, 20, "10%\r50%\r100%");
        assert_eq!(rows(&t)[0], "100%");
    }
    #[test]
    fn sgr_colors() {
        let t = t(1, 20, "\x1b[1;31mR\x1b[38;5;208mO\x1b[38;2;1;2;3mX\x1b[48;5;4mB\x1b[0mn");
        let l = t.screen().row(0);
        assert_eq!(l.cells[0].style.fg, Color::Idx(1));
        assert_eq!(l.cells[0].style.flags & BOLD, BOLD);
        assert_eq!(l.cells[1].style.fg, Color::Idx(208));
        assert_eq!(l.cells[2].style.fg, Color::Rgb(1, 2, 3));
        assert_eq!(l.cells[3].style.bg, Color::Idx(4));
        assert_eq!(l.cells[3].style.fg, Color::Rgb(1, 2, 3));
        assert_eq!(l.cells[4].style, Style::default());
    }
    #[test]
    fn cursor_moves_and_erase() {
        let mut t = t(3, 10, "abcdef\x1b[1;3H\x1b[K");
        assert_eq!(rows(&t)[0], "ab");
        t.feed("\x1b[2;1Hxyz\x1b[2D\x1b[1P");
        assert_eq!(rows(&t)[1], "xz");
        t.feed("\x1b[2J");
        assert_eq!(rows(&t), ["", "", ""]);
    }
    #[test]
    fn alt_screen() {
        let mut t = t(2, 10, "shell");
        t.feed("\x1b[?1049h\x1b[Hvim");
        assert!(t.alt_screen());
        assert_eq!(rows(&t)[0], "vim");
        t.feed("\x1b[?1049l");
        assert!(!t.alt_screen());
        assert_eq!(rows(&t)[0], "shell");
        assert_eq!(t.screen().cursor(), (0, 5));
    }
    #[test]
    fn scroll_region() {
        let mut t = t(4, 10, "1\r\n2\r\n3\r\n4");
        t.feed("\x1b[2;3r\x1b[3;1H\nX");
        assert_eq!(rows(&t), ["1", "3", "X", "4"]);
        t.feed("\x1b[2;1H\x1bM");
        assert_eq!(rows(&t), ["1", "", "3", "4"]);
    }
    #[test]
    fn insert_delete_lines() {
        let mut t = t(3, 10, "a\r\nb\r\nc\x1b[1;1H\x1b[L");
        assert_eq!(rows(&t), ["", "a", "b"]);
        t.feed("\x1b[M\x1b[M");
        assert_eq!(rows(&t), ["b", "", ""]);
    }
    #[test]
    fn replies() {
        let mut t = t(5, 20, "ab\x1b[6n\x1b[c");
        assert_eq!(t.take_replies(), b"\x1b[1;3R\x1b[?62;22c");
    }
    #[test]
    fn erase_with_a_background_colour_stops_at_the_screen_edge() {
        // EL, ED and ECH with a coloured background used to fill cells without end (the UI ran out
        // of memory: Claude Code's prompt line is drawn on a shaded background).
        let mut t = t(3, 10, "\x1b[48;5;236mab\x1b[K\r\n\x1b[2K\x1b[J\x1b[1;1H\x1b[0J\x1b[99X");
        for r in 0..3 {
            let l = t.screen().row(r);
            assert_eq!(l.cells.len(), 10, "row {r}");
            assert!(l.cells.iter().all(|c| c.style.bg == Color::Idx(236)), "row {r}");
        }
        t.feed("\x1b[0m\x1b[2J");
        assert!(t.screen().row(0).cells.is_empty());
    }
    #[test]
    fn colour_queries() {
        let mut t = t(1, 10, "\x1b]11;?\x07\x1b]10;?\x1b\\");
        assert_eq!(t.take_replies(), b"\x1b]11;rgb:1e1e/1e1e/2e2e\x07\x1b]10;rgb:cdcd/d6d6/f4f4\x1b\\");
    }
    #[test]
    fn osc_events() {
        let mut t = t(1, 10, "\x1b]0;title\x07\x1b]6973;D;0\x1b\\x");
        assert_eq!(t.take_events(), vec![Event::Title("title".into()), Event::Osc("6973;D;0".into())]);
        assert_eq!(rows(&t)[0], "x");
    }
    #[test]
    fn wide_and_combining() {
        let t = t(1, 10, "中e\u{301}");
        let l = t.screen().row(0);
        assert_eq!(l.cells[0].wide, 1);
        assert_eq!(l.cells[1].wide, 2);
        assert_eq!(l.text(), "中e\u{301}");
        assert_eq!(t.screen().cursor(), (0, 3));
    }
    #[test]
    fn dec_graphics() {
        let t = t(1, 10, "\x1b(0lqk\x1b(Bx");
        assert_eq!(rows(&t)[0], "┌─┐x");
    }
    #[test]
    fn resize_keeps_cursor_line() {
        let mut t = t(3, 10, "a\r\nb\r\nc\r\nd");
        t.resize(5, 10);
        assert_eq!(rows(&t), ["a", "b", "c", "d", ""]);
        assert_eq!(t.screen().cursor(), (3, 1));
        t.resize(2, 10);
        assert_eq!(rows(&t), ["c", "d"]);
    }
    #[test]
    fn stops_at_events() {
        let mut t = Terminal::new(3, 10, 10);
        let s = "ab\x1b]6973;C\x07cd";
        let (n, ev) = t.feed_until_event(s);
        assert_eq!(ev, Some(Event::Osc("6973;C".into())));
        assert_eq!(t.screen().cursor(), (0, 2));
        let (m, ev) = t.feed_until_event(&s[n..]);
        assert_eq!((n + m, ev), (s.len(), None));
    }
    #[test]
    fn cleared_screen() {
        let mut t = Terminal::new(4, 10, 10);
        t.feed("a\r\nb\r\nc\r\n");
        t.primary_mut().reset_marks();
        t.feed("\x1b[3;1Hredraw of a line");
        assert_eq!(t.primary().cleared(), None);
        t.feed("\x1b[Htop");
        assert_eq!(t.primary().cleared(), Some(t.primary().end_abs() - 4));
        t.primary_mut().reset_marks();
        t.feed("\x1b[2;1H\x1b[2Jtop");
        assert_eq!(t.primary().cleared(), Some(t.primary().end_abs() - 4));
    }
    #[test]
    fn tabs_and_backspace() {
        let t = t(1, 20, "a\tb\x08c");
        assert_eq!(rows(&t)[0], "a       c");
    }
}
