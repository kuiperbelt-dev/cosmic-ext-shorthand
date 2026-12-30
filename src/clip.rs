//! The clipboard, for processes without a window that has the keyboard.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use wl_clipboard_rs::{copy, paste};

/// How long the program that owns the clipboard gets to hand over its text.
const PATIENCE: Duration = Duration::from_millis(600);
/// A clipboard longer than this is cut.
const MOST: u64 = 1024 * 1024;

pub const HOLD: &str = "hold-clipboard";

/// The text on the clipboard. None: it has none, or its owner does not answer in time.
pub fn read() -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let got = paste::get_contents(
            paste::ClipboardType::Regular,
            paste::Seat::Unspecified,
            paste::MimeType::Text,
        );
        let text = got.ok().and_then(|(pipe, _)| {
            let mut bytes = Vec::new();
            pipe.take(MOST).read_to_end(&mut bytes).ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        });
        let _ = tx.send(text);
    });
    rx.recv_timeout(PATIENCE).ok().flatten()
}

/// Puts `text` on the clipboard. A process of its own holds it there until something else is copied.
pub fn copy(text: &str) -> bool {
    use std::os::unix::process::CommandExt;
    let child = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg(HOLD)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
    });
    let Ok(mut child) = child else { return false };
    let Some(mut stdin) = child.stdin.take() else {
        return false;
    };
    stdin.write_all(text.as_bytes()).is_ok()
}

/// The `hold-clipboard` process.
pub fn hold() {
    let mut text = Vec::new();
    if std::io::stdin().read_to_end(&mut text).is_err() {
        return;
    }
    let mut options = copy::Options::new();
    options.foreground(true);
    if options
        .copy(copy::Source::Bytes(text.into()), copy::MimeType::Text)
        .is_err()
    {
        cosmic_ext_log::error!(
            "clipboard-failed",
            "The text could not be put on the clipboard"
        );
    }
}
