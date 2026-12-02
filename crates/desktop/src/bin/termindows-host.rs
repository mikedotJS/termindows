//! termindows-host: the desktop app's terminal host without the window. It reads the UI's JSON
//! messages on stdin, one per line, and writes the host's answers on stdout, one per line, so a
//! test can run the real UI (in a browser) against real shells on real pseudo-terminals.

#[path = "../config.rs"]
mod config;
#[path = "../host.rs"]
mod host;
#[path = "../pty.rs"]
mod pty;
#[path = "../setup.rs"]
mod setup;
#[path = "../shell.rs"]
mod shell;

use std::io::{BufRead, Write};

fn main() {
    let stdout = std::sync::Mutex::new(std::io::stdout());
    let out: host::Sender = std::sync::Arc::new(move |s| {
        let mut o = stdout.lock().unwrap();
        let _ = writeln!(o, "{s}");
        let _ = o.flush();
    });
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        host::on_message(&line, &out);
    }
    host::kill_all();
}
