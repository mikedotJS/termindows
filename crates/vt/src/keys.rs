//! Keyboard → bytes for the shell, as xterm sends them.

#[derive(Clone, Copy, Default, Debug)]
pub struct KeyMods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// `key` is a DOM `KeyboardEvent.key` value. `app_cursor` is DECCKM (arrows as `ESC O A`).
pub fn encode_key(key: &str, m: KeyMods, app_cursor: bool) -> Option<String> {
    let modn = 1 + (m.shift as u8) + 2 * (m.alt as u8) + 4 * (m.ctrl as u8);
    let csi = |c: char| -> String {
        if modn > 1 {
            format!("\x1b[1;{modn}{c}")
        } else if app_cursor {
            format!("\x1bO{c}")
        } else {
            format!("\x1b[{c}")
        }
    };
    let tilde = |n: u8| -> String { if modn > 1 { format!("\x1b[{n};{modn}~") } else { format!("\x1b[{n}~") } };
    let s = match key {
        "Enter" => "\r".to_string(),
        "Backspace" => if m.ctrl { "\x08".into() } else if m.alt { "\x1b\x7f".into() } else { "\x7f".into() },
        "Tab" => if m.shift { "\x1b[Z".into() } else { "\t".into() },
        "Escape" => "\x1b".into(),
        "ArrowUp" => csi('A'),
        "ArrowDown" => csi('B'),
        "ArrowRight" => csi('C'),
        "ArrowLeft" => csi('D'),
        "Home" => csi('H'),
        "End" => csi('F'),
        "Insert" => tilde(2),
        "Delete" => tilde(3),
        "PageUp" => tilde(5),
        "PageDown" => tilde(6),
        "F1" => if modn > 1 { format!("\x1b[1;{modn}P") } else { "\x1bOP".into() },
        "F2" => if modn > 1 { format!("\x1b[1;{modn}Q") } else { "\x1bOQ".into() },
        "F3" => if modn > 1 { format!("\x1b[1;{modn}R") } else { "\x1bOR".into() },
        "F4" => if modn > 1 { format!("\x1b[1;{modn}S") } else { "\x1bOS".into() },
        "F5" => tilde(15),
        "F6" => tilde(17),
        "F7" => tilde(18),
        "F8" => tilde(19),
        "F9" => tilde(20),
        "F10" => tilde(21),
        "F11" => tilde(23),
        "F12" => tilde(24),
        k if k.chars().count() == 1 => {
            let c = k.chars().next().unwrap();
            let mut out = String::new();
            if m.alt {
                out.push('\x1b');
            }
            if m.ctrl {
                let ctl = match c.to_ascii_lowercase() {
                    c @ 'a'..='z' => Some(((c as u8) - b'a' + 1) as char),
                    '@' | ' ' | '2' => Some('\0'),
                    '[' | '3' => Some('\x1b'),
                    '\\' | '4' => Some('\x1c'),
                    ']' | '5' => Some('\x1d'),
                    '^' | '6' => Some('\x1e'),
                    '_' | '-' | '7' => Some('\x1f'),
                    '?' | '8' => Some('\x7f'),
                    _ => None,
                };
                out.push(ctl?);
            } else {
                out.push(c);
            }
            out
        }
        _ => return None,
    };
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys() {
        let n = KeyMods::default();
        let ctrl = KeyMods { ctrl: true, ..n };
        assert_eq!(encode_key("a", n, false).unwrap(), "a");
        assert_eq!(encode_key("c", ctrl, false).unwrap(), "\x03");
        assert_eq!(encode_key("ArrowUp", n, false).unwrap(), "\x1b[A");
        assert_eq!(encode_key("ArrowUp", n, true).unwrap(), "\x1bOA");
        assert_eq!(encode_key("ArrowLeft", ctrl, true).unwrap(), "\x1b[1;5D");
        assert_eq!(encode_key("Delete", n, false).unwrap(), "\x1b[3~");
        assert_eq!(encode_key("x", KeyMods { alt: true, ..n }, false).unwrap(), "\x1bx");
        assert_eq!(encode_key("Shift", n, false), None);
    }
}
