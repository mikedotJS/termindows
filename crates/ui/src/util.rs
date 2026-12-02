//! String helpers mirroring the JS behaviour exactly (escaping, padding, number formatting).

use regex::Regex;
use std::sync::OnceLock;

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        pub fn $name() -> &'static Regex {
            static R: OnceLock<Regex> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).unwrap())
        }
    };
}
// JS `\w`, `\s`, `\b` are ASCII-ish; spell them out so Unicode never widens a match.
re!(re_code, r"`([^`]+)`");
re!(re_bold, r"\*\*([^*]+)\*\*");
re!(re_flag, r"(^|[ \t\n\r\f\v])(--?[A-Za-z0-9_-]+)");
re!(re_str, r"(&quot;.*?&quot;|&#39;.*?&#39;)");
re!(re_path, r"(^|[ \t\n\r\f\v])((?:~|\.{1,2})?/[A-Za-z0-9_./-]*)");
re!(re_argv, r#""[^"]*"|'[^']*'|[^ \t\n\r\f\v]+"#);
re!(re_ws, r"[ \t\n\r\f\v]+");
re!(re_commit_msg, r#"-m[ \t]+["']?(.*?)["']?$"#);

/// `esc(t).replace(/`([^`]+)`/g,'<code>$1</code>').replace(/\*\*([^*]+)\*\*/g,'<b>$1</b>')`
pub fn md(t: &str) -> String {
    let e = esc(t);
    let e = re_code().replace_all(&e, "<code>$1</code>");
    re_bold().replace_all(&e, "<b>$1</b>").into_owned()
}

/// Char-based helpers (JS strings index by UTF-16 unit; everything typed here is BMP).
pub fn clen(s: &str) -> usize {
    s.chars().count()
}
pub fn cslice(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}
pub fn cfrom(s: &str, a: usize) -> String {
    s.chars().skip(a).collect()
}
pub fn cat(s: &str, i: usize) -> Option<char> {
    s.chars().nth(i)
}
pub fn pad_start(s: &str, n: usize) -> String {
    let l = clen(s);
    if l >= n { s.to_string() } else { format!("{}{}", " ".repeat(n - l), s) }
}
pub fn pad_end(s: &str, n: usize) -> String {
    let l = clen(s);
    if l >= n { s.to_string() } else { format!("{}{}", s, " ".repeat(n - l)) }
}
pub fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c' | '\u{a0}' | '\u{feff}') || c.is_whitespace()
}
/// JS `String.prototype.trim`.
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}
/// JS `Number#toString()` for the values this UI prints (shortest round-trip, like JS).
pub fn num(n: f64) -> String {
    if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}
/// JS `toFixed(d)`: rounds the exact binary value, ties going up (Rust's `{:.N}` would go to even).
pub fn fixed(n: f64, d: usize) -> String {
    let exact = format!("{:.60}", n.abs());
    let (ip, fp) = exact.split_once('.').unwrap();
    let mut digits: Vec<u8> = ip.bytes().chain(fp.bytes().take(d)).map(|b| b - b'0').collect();
    if fp.as_bytes()[d] >= b'5' {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let il = digits.len() - d;
    let s: String = digits.iter().map(|x| (x + b'0') as char).collect();
    let body = if d == 0 { s } else { format!("{}.{}", &s[..il], &s[il..]) };
    if n < 0.0 && body.bytes().any(|b| b != b'0' && b != b'.') { format!("-{body}") } else { body }
}
/// JS `Math.round` (half rounds up).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}
