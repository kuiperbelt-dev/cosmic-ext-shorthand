//! Text snippets for the COSMIC desktop: the window, the search popup, and the small process that keeps the
//! abbreviations expanding.

#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;
pub mod app;
mod chips;
pub mod clip;
mod dialogs;
mod editor;
pub mod fl;
mod form;
pub mod help;
mod journal;
pub mod keys;
pub mod popup;
mod recent;
pub mod serve;
pub mod settings;
mod tokens;
mod transfer;
mod view;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_ID: &str = "dev.kuiperbelt.Shorthand";
pub const NAME: &str = "cosmic-ext-shorthand";

/// UTC time of day with milliseconds, for log lines. They never hold snippets, abbreviations or typed text.
pub fn clock() -> String {
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let s = t.as_secs() % 86_400;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        s / 3600,
        s / 60 % 60,
        s % 60,
        t.subsec_millis()
    )
}

/// A folder named by the desktop's variable, or the usual one under home.
fn xdg(var: &str, usual: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
            Some(PathBuf::from(home).join(usual))
        })
}

/// Where the snippets are kept.
pub fn snippet_file() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
        .unwrap_or_else(|| PathBuf::from("/nonexistent"))
        .join(NAME)
        .join(shorthand_core::store::FILE)
}

/// The typing service that was shipped with this program: in the package's own folder, or beside a program that was
/// built here.
pub fn typing_program() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().unwrap_or(std::path::Path::new("/usr/bin"));
    let packaged = dir.join("../lib").join(NAME).join("typing");
    if packaged.exists() {
        packaged
    } else {
        dir.join("typing")
    }
}

/// Starts this program with `args`, on its own: it lives on when the starter ends.
pub fn start(args: &[&str]) -> bool {
    use std::os::unix::process::CommandExt;
    let started = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()
    });
    match started {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(e) => {
            say!("{} could not start: {e}", clock());
            false
        }
    }
}

/// A lock only one process of its kind can hold, per desktop. None: another has it.
pub fn claim(kind: &str) -> Option<std::fs::File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    // A desktop nested in a window can share the folder.
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let display = display.rsplit('/').next().unwrap_or_default();
    let path = PathBuf::from(dir).join(format!("{NAME}.{display}.{kind}.lock"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}
