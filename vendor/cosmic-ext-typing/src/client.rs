//! For the apps: finds the service, or starts it.

use std::io::{self, BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::COPY;
use crate::proto::{self, Ask, Line, PROTOCOL, Request};
use crate::service::Successor;

/// How long the service gets to start, or an older one to end.
const PATIENCE: Duration = Duration::from_secs(3);

/// The sending half of a connection. When both halves are gone, the service forgets the app.
pub struct Client {
    to: UnixStream,
    next: AtomicU64,
    /// The number of the service at the other end.
    pub copy: u32,
}

/// The receiving half. It ends when the service does; then `open` again and repeat what was asked for.
pub struct Lines(BufReader<UnixStream>);

impl Iterator for Lines {
    type Item = Line;
    fn next(&mut self) -> Option<Line> {
        loop {
            let mut line = String::new();
            if self.0.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if let Ok(l) = serde_json::from_str(&line) {
                return Some(l);
            }
        }
    }
}

impl Client {
    /// Connects, and starts `program` first if no service runs. An older one than `program` is asked to make room. Waits
    /// up to a few seconds, so not for the thread that draws.
    pub fn open(program: &Path) -> io::Result<(Client, Lines)> {
        let end = Instant::now() + PATIENCE;
        let successor = Successor::new(&proto::socket_path()?);
        let mut started: Option<Instant> = None;
        loop {
            match Client::connect() {
                Ok((c, lines)) if c.copy >= COPY || Instant::now() >= end => return Ok((c, lines)),
                Ok((c, lines)) => {
                    // It ends the connection when it ends. An error is as good a sign.
                    let _ = c.ask(Ask::Retire);
                    let left = end.saturating_duration_since(Instant::now());
                    let _ = c.to.set_read_timeout(Some(left.max(Duration::from_millis(1))));
                    lines.for_each(drop);
                    continue;
                }
                Err(e) if Instant::now() >= end => return Err(e),
                Err(_) if successor.is_newer_than(COPY) => {}
                Err(_) => {
                    // The last one may have met a service that was about to end.
                    if started.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
                        start(program)?;
                        started = Some(Instant::now());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn connect() -> io::Result<(Client, Lines)> {
        let to = UnixStream::connect(proto::socket_path()?)?;
        let mut lines = Lines(BufReader::new(to.try_clone()?));
        to.set_read_timeout(Some(PATIENCE))?;
        let Some(Line::Hello { copy, .. }) = lines.next() else {
            return Err(io::Error::other("the typing service does not answer"));
        };
        to.set_read_timeout(None)?;
        let next = AtomicU64::new(1);
        let c = Client { to, next, copy };
        c.ask(Ask::Hello {
            protocol: PROTOCOL,
            copy: COPY,
        })?;
        Ok((c, lines))
    }

    /// The number that the answer will have.
    pub fn ask(&self, ask: Ask) -> io::Result<u64> {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        proto::send(&self.to, &Request { n, ask })?;
        Ok(n)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.to.shutdown(std::net::Shutdown::Both);
    }
}

/// In a systemd scope of its own. Otherwise it would end with the app that happened to start it, and the other apps
/// would lose it.
fn start(program: &Path) -> io::Result<()> {
    let log = std::fs::File::create(proto::socket_path()?.with_extension("log"))?;
    let spawn = |mut c: Command| {
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log.try_clone()?)
            .process_group(0)
            .spawn()
    };
    let mut scope = Command::new("systemd-run");
    scope.args([
        "--user",
        "--scope",
        "--quiet",
        "--collect",
        "--description=Typing service",
        "--",
    ]);
    scope.arg(program);
    let direct = || spawn(Command::new(program));
    let (mut child, scoped) = match spawn(scope) {
        Ok(c) => (c, true),
        Err(_) => (direct()?, false),
    };
    // Without a systemd of the user, `systemd-run` fails at once.
    let until = Instant::now() + Duration::from_millis(200);
    while scoped && Instant::now() < until {
        if child.try_wait()?.is_some_and(|s| s.code().is_some_and(|c| c != 0)) {
            child = direct()?;
            break;
        }
        if UnixStream::connect(proto::socket_path()?).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::spawn(move || child.wait());
    Ok(())
}
