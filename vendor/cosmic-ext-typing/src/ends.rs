//! Counts how often the service ended badly, over its restarts within one login.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// After this many bad ends within the seconds below, the keyboard is left alone.
const TOO_MANY: usize = 3;
const WITHIN: u64 = 600;

/// There while the service runs. A service that finds it knows that the one before ended badly.
pub struct Ends {
    running: PathBuf,
    /// The times of bad ends, in seconds since 1970, one per line.
    bad: PathBuf,
}

impl Ends {
    /// `session`: of the login. The folder of the socket can outlive it.
    pub fn new(socket: &Path, session: &str) -> Ends {
        let session: String = session.chars().filter(char::is_ascii_alphanumeric).collect();
        Ends {
            running: socket.with_extension(format!("{session}.running")),
            bad: socket.with_extension(format!("{session}.ends")),
        }
    }

    /// Notes that the service runs. True when it ended badly too often.
    pub fn begin(&self, now: u64) -> bool {
        let known = std::fs::read_to_string(&self.bad).unwrap_or_default();
        let mut recent: Vec<u64> = known
            .lines()
            .filter_map(|l| l.parse().ok())
            .filter(|t| now.saturating_sub(*t) < WITHIN)
            .collect();
        if self.running.exists() {
            recent.push(now);
        }
        let lines: String = recent.iter().map(|t| format!("{t}\n")).collect();
        let _ = std::fs::write(&self.bad, lines);
        let _ = std::fs::write(&self.running, "");
        recent.len() >= TOO_MANY
    }

    pub fn ended_well(&self) {
        let _ = std::fs::remove_file(&self.running);
    }

    /// From now on, being told to stop is a good end: at logout, or when the app that started the service is stopped.
    pub fn count_signals_as_good(&self) {
        static RUNNING: OnceLock<CString> = OnceLock::new();
        extern "C" fn stop(_: libc::c_int) {
            if let Some(path) = RUNNING.get() {
                // SAFETY: both calls are allowed in a signal handler, and the path lives as long as the process.
                unsafe {
                    libc::unlink(path.as_ptr());
                }
            }
            unsafe { libc::_exit(0) }
        }
        let Ok(path) = CString::new(self.running.as_os_str().as_bytes()) else {
            return;
        };
        let _ = RUNNING.set(path);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            // SAFETY: the handler only makes the two calls above.
            unsafe {
                libc::signal(signal, stop as extern "C" fn(libc::c_int) as libc::sighandler_t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_is_left_alone_after_three_bad_ends() {
        let dir = tempfile::tempdir().unwrap();
        let e = Ends::new(&dir.path().join("x.sock"), "2");
        assert!(!e.begin(1000), "the first start");
        e.ended_well();
        assert!(!e.begin(5000));
        assert!(!e.begin(5001) && !e.begin(5002), "two bad ends");
        e.ended_well();
        assert!(!e.begin(5003), "a good end does not hide them, but adds none");
        assert!(e.begin(5004));
        e.ended_well();
        assert!(!e.begin(6000), "long ago");
    }
}
