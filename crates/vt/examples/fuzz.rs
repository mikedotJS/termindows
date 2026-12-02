//! Random input against the emulator, looking for panics:
//!   cargo run --release -p termindows-vt --example fuzz [iterations] [seed]
use termindows_vt::Terminal;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "\x1b[", "\x1b]", "\x1bP", "\x1b\\", "\x1b", "\x07", ";", ":", "?", ">", "<", "=", "!", "$", " ", "\"", "0", "1", "2", "3", "5", "6", "9", "10", "11", "38",
    "48", "58", "65535", "99999", "4294967296", "m", "H", "f", "J", "K", "L", "M", "P", "@", "X", "S", "T", "A", "B", "C", "D", "E", "F", "G", "d", "e", "a", "`",
    "r", "h", "l", "s", "u", "t", "n", "c", "q", "b", "g", "I", "Z", "p", "x", "\r", "\n", "\t", "\x08", "\x0b", "\x0c", "\x0e", "\x0f", "a", "Z", "~", "é", "中",
    "😀", "👍🏽", "\u{301}", "\u{200d}", "\u{fe0f}", "▐", "─", "❯", "✻", "(", ")", "#8", "7", "8", "M", "D", "c", "?1049h", "?1049l", "?25l", "?2004h", "?6h",
    "?7l", "?7h", "4h", "4l", "2026h", "2026l", "1;1H", "999;999H", "0;0r", "5;2r", "2;5r", "38;2;255;0;0", "38:2::1:2:3", "48;5;300", "38;5", "38;2",
    "\x1b[48;5;236m", "\x1b[48;2;40;40;40m", "\x1b[K", "\x1b[1K", "\x1b[2K", "\x1b[J", "\x1b[1J", "\x1b[2J", "\x1b[5X", "\x1b[0m",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let iters: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(20000);
    let seed: u64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(0x9e3779b97f4a7c15);
    let mut rng = Rng(seed);
    for it in 0..iters {
        let (rows, cols) = (1 + rng.below(40), 1 + rng.below(140));
        let mut t = Terminal::new(rows, cols, rng.below(200));
        let mut log = format!("Terminal::new({rows}, {cols}, ..)\n");
        for _ in 0..1 + rng.below(30) {
            if rng.below(12) == 0 {
                let (r, c) = (rng.below(50), rng.below(160));
                log += &format!("resize({r}, {c})\n");
                t.resize(r, c);
                continue;
            }
            let mut s = String::new();
            for _ in 0..rng.below(60) {
                s += PIECES[rng.below(PIECES.len())];
            }
            log += &format!("feed({s:?})\n");
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                t.feed(&s);
                let _ = t.take_replies();
                let _ = t.take_events();
                let p = t.primary();
                let _ = (p.cursor_abs(), p.cursor(), p.end_abs(), p.cleared());
                for a in 0..p.end_abs() + 2 {
                    if let Some(l) = p.line_abs(a) {
                        let _ = l.text();
                    }
                }
                let s = t.screen();
                for r in 0..s.rows() {
                    let _ = s.row(r).text();
                }
            }));
            if r.is_err() {
                eprintln!("PANIC at iteration {it}:\n{log}");
                std::process::exit(1);
            }
        }
    }
    println!("{iters} iterations, no panic");
}
