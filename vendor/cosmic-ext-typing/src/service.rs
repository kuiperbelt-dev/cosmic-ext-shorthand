//! The service: one thread with the desktop's connection that does what the apps ask, and one per app that reads.
//!
//! While snippets are on, every key press of the user passes through here. So nothing on this thread waits: not for an
//! app, a disk or a lock (see `guard`).

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustix::net::SendFlags;

use crate::ends::Ends;
use crate::engine::one_line;
use crate::proto::{self, Ask, FieldState, Line, Outcome, PROTOCOL, Request, Snippet};
use crate::target::{self, Kind};
use crate::wl::Desktop;
use crate::{COPY, guard};

/// How long a text waits for its field: a window switch leaves a moment without one.
const FIELD_BACK: Duration = Duration::from_millis(500);
/// How often to try for the input method's seat while another program has it. Each try disturbs that program a little.
const RETRY: Duration = Duration::from_secs(60);
/// An app that asks for something is a reason to try, but not more often than this.
const RETRY_ASKED: Duration = Duration::from_secs(5);
/// No app borrows the input method's seat for longer than this.
const LOAN: Duration = Duration::from_secs(120);
/// After a loan the borrower may need a moment to leave the seat: it is tried this often, for this long.
const RETURN_EVERY: Duration = Duration::from_millis(50);
const RETURN_FOR: Duration = Duration::from_secs(3);
/// Without any app for this long, the service ends.
const ALONE: Duration = Duration::from_secs(10);
enum In {
    New(u32, UnixStream),
    Request(u32, Request),
    /// A line that is no request of this version. Its number, if it has one.
    Unknown(u32, Option<u64>),
    Gone(u32),
    Kind(String, Kind),
}

/// Sends to the main thread and wakes it.
#[derive(Clone)]
struct Inbox {
    tx: Sender<In>,
    wake: Arc<UnixStream>,
}

impl Inbox {
    fn put(&self, what: In) {
        let _ = self.tx.send(what);
        // A full pipe wakes it as well.
        let _ = (&*self.wake).write(&[1]);
    }
}

struct App {
    id: u32,
    to: UnixStream,
    /// The number of the service that it ships.
    copy: u32,
    watches: bool,
    holds: bool,
    quiet: bool,
    snippets: Vec<Snippet>,
}

impl App {
    /// Never waits. False: the app does not read what it asked for, or is gone.
    fn tell(&self, what: &Line) -> bool {
        let Ok(mut line) = serde_json::to_vec(what) else {
            return true;
        };
        line.push(b'\n');
        let flags = SendFlags::DONTWAIT | SendFlags::NOSIGNAL;
        matches!(rustix::net::send(&self.to, &line, flags), Ok(n) if n == line.len())
    }
}

/// Text that waits for its field.
struct Waiting {
    app: u32,
    n: u64,
    text: String,
    window: Option<u32>,
    back: u32,
    careful: bool,
    /// By key presses.
    keys: bool,
    until: Instant,
}

/// What a text meets if it goes in now. None: it goes in.
fn obstacle(field: &FieldState, window: Option<u32>, keys: bool, held: bool) -> Option<Outcome> {
    if window.is_some_and(|w| w != field.window) {
        Some(Outcome::OtherWindow)
    } else if field.secret {
        Some(Outcome::Secret)
    } else if keys && !field.takes_keys || !keys && !field.active {
        Some(Outcome::NoField)
    } else if keys && held {
        Some(Outcome::Held)
    } else {
        None
    }
}

/// The app that has borrowed the input method's seat.
struct Loan {
    app: u32,
    /// None: the loan ran out, and the service wants its seat back.
    until: Option<Instant>,
}

struct Service {
    desk: Desktop,
    inbox: Inbox,
    apps: Vec<App>,
    waiting: VecDeque<Waiting>,
    /// The app whose text that is not final is at the cursor, and in which window.
    live: Option<(u32, u32)>,
    /// The snippets of the engine, each with the app it belongs to.
    shared: Vec<(u32, Snippet)>,
    told: FieldState,
    /// The app that is being looked up.
    looking_up: Option<String>,
    last_try: Option<Instant>,
    loan: Option<Loan>,
    /// The seat is wanted back from a borrower: when to try next, and when to stop trying this often.
    returning: Option<(Instant, Instant)>,
    successor: Successor,
    alone_since: Option<Instant>,
    retire: bool,
    keyboard_off: bool,
    /// The log was told that another program is the input method, and not yet that this is over.
    said_blocked: bool,
}

impl Service {
    fn app(&mut self, id: u32) -> Option<&mut App> {
        self.apps.iter_mut().find(|a| a.id == id)
    }

    fn tell(&mut self, id: u32, what: &Line) {
        if let Some(at) = self.apps.iter().position(|a| a.id == id)
            && !self.apps[at].tell(what)
        {
            // Its reading thread ends with this, and reports it gone.
            let _ = self.apps[at].to.shutdown(std::net::Shutdown::Both);
        }
    }

    fn tell_watching(&mut self, what: &Line) {
        let ids: Vec<u32> = self.apps.iter().filter(|a| a.watches).map(|a| a.id).collect();
        ids.iter().for_each(|id| self.tell(*id, what));
    }

    fn answer(&mut self, id: u32, n: u64, outcome: Outcome) {
        self.tell(id, &Line::Answer { n, outcome });
    }

    fn run(&mut self, inbox: Receiver<In>, mut woken: UnixStream) -> io::Result<()> {
        loop {
            self.desk.dispatch()?;
            while let Ok(what) = inbox.try_recv() {
                self.take(what)?;
            }
            self.time_passed()?;
            // Whatever round trips have brought.
            self.obey()?;
            self.desk.settle()?;
            // It may have read a key.
            self.obey()?;
            if self.retire && self.is_quiet() {
                cosmic_ext_log::debug!("taken-over", "A newer copy takes over");
                return self.desk.roundtrip();
            }
            if self.alone_since.is_some_and(|t| t.elapsed() >= ALONE) {
                cosmic_ext_log::debug!("no-app-left", "No app is left");
                return self.desk.roundtrip();
            }
            if self.desk.wait(self.deadline(), Some(&woken))? {
                let mut bytes = [0; 256];
                while matches!(woken.read(&mut bytes), Ok(n) if n > 0) {}
            }
        }
    }

    fn deadline(&self) -> Option<Instant> {
        [
            self.desk.wl.engine.deadline(),
            self.desk.gives_back(),
            self.waiting.front().map(|w| w.until),
            self.last_try.map(|t| t + RETRY),
            self.loan.as_ref().and_then(|l| l.until),
            self.returning.map(|(next, _)| next),
            self.alone_since.map(|t| t + ALONE),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Nothing is under way that the end of the service would spoil.
    fn is_quiet(&self) -> bool {
        !self.is_lent()
            && self.live.is_none()
            && self.waiting.is_empty()
            && self.desk.wl.all_up()
            && !self.apps.iter().any(|a| a.holds)
    }

    fn time_passed(&mut self) -> io::Result<()> {
        let now = Instant::now();
        let (window, app) = self.desk.wl.windows.focused();
        if !self.desk.wl.kinds.contains_key(app) && self.looking_up.as_deref() != Some(app) {
            self.looking_up = Some(app.to_string());
            let (inbox, app) = (self.inbox.clone(), app.to_string());
            std::thread::spawn(move || {
                let kind = target::kind(&app);
                inbox.put(In::Kind(app, kind));
            });
        }
        if self.live.is_some_and(|(_, w)| w != window) {
            self.live = None;
        }
        self.desk.wl.engine.tick(now);
        self.obey()?;

        if std::mem::take(&mut self.desk.wl.let_go) {
            let ids: Vec<u32> = self
                .apps
                .iter_mut()
                .filter_map(|a| std::mem::take(&mut a.holds).then_some(a.id))
                .collect();
            self.desk.set_hold(false);
            ids.iter().for_each(|id| self.tell(*id, &Line::LetGo));
            self.settle()?;
        }
        if self.last_try.is_some_and(|t| now >= t + RETRY) {
            self.try_for_seat()?;
        }
        if let Some(l) = &mut self.loan
            && l.until.is_some_and(|t| now >= t)
        {
            l.until = None;
            cosmic_ext_log::debug!("loan-ended", "The borrowed input method is wanted back");
            self.take_back();
        }
        self.come_back(now)?;
        self.deliver(now)?;
        let state = self.desk.wl.field_state();
        if state != self.told {
            self.told = state.clone();
            self.tell_watching(&Line::Field(state));
        }
        Ok(())
    }

    fn try_for_seat(&mut self) -> io::Result<()> {
        if self.desk.take_seat()? {
            self.last_try = None;
            if std::mem::take(&mut self.said_blocked) {
                cosmic_ext_log::info!(
                    "input-method-free",
                    "Typing service connected: it is the input method now"
                );
            } else {
                cosmic_ext_log::debug!("connected", "Connected as the input method");
            }
            self.tell_watching(&Line::Blocked { on: false });
            self.settle()?;
        } else {
            self.last_try = Some(Instant::now());
        }
        Ok(())
    }

    fn is_lent(&self) -> bool {
        self.loan.as_ref().is_some_and(|l| l.until.is_some())
    }

    /// Ends what is under way and leaves the input method's seat to an app.
    fn lend(&mut self, app: u32) -> io::Result<()> {
        let had = self.desk.has_seat() || self.loan.is_some() || self.returning.is_some();
        if had && !self.is_lent() {
            cosmic_ext_log::debug!("lending", "Lending the input method");
        }
        self.desk.wl.engine.drain();
        self.obey()?;
        while let Some(w) = self.waiting.pop_front() {
            self.answer(w.app, w.n, Outcome::Blocked);
        }
        self.clear_live();
        // Nobody watches for the shortcut any more, so it counts as let go.
        let holding: Vec<u32> = self
            .apps
            .iter_mut()
            .filter_map(|a| std::mem::take(&mut a.holds).then_some(a.id))
            .collect();
        holding.iter().for_each(|id| self.tell(*id, &Line::LetGo));
        self.desk.leave_seat()?;
        (self.last_try, self.returning) = (None, None);
        // Without the seat before, another program has it, and there is nothing to lend or to get back.
        if had {
            self.loan = Some(Loan {
                app,
                until: Some(Instant::now() + LOAN),
            });
        } else {
            self.last_try = Some(Instant::now());
        }
        Ok(())
    }

    fn take_back(&mut self) {
        let now = Instant::now();
        self.returning = Some((now, now + RETURN_FOR));
    }

    fn come_back(&mut self, now: Instant) -> io::Result<()> {
        let Some((next, end)) = self.returning else {
            return Ok(());
        };
        if now < next {
            return Ok(());
        }
        if !self.desk.has_seat() {
            self.try_for_seat()?;
        }
        if self.desk.has_seat() {
            self.returning = None;
        } else if now < end {
            // The quick tries stand in for the slow ones.
            self.last_try = None;
            self.returning = Some((now + RETURN_EVERY, end));
        } else {
            self.returning = None;
            self.said_blocked = true;
            cosmic_ext_log::warning!(
                "input-method-taken",
                "Another program kept the input method; trying again"
            );
            self.tell_watching(&Line::Blocked { on: true });
        }
        Ok(())
    }

    fn obey(&mut self) -> io::Result<()> {
        let (mut wanted, mut used) = (Vec::new(), Vec::new());
        self.desk.obey(
            |request, of, ending| wanted.push((request, of, ending)),
            |of| used.push(of),
        )?;
        for (request, of, ending) in wanted {
            let state = self.desk.wl.field_state();
            if let Some((app, id)) = self.shared.get(of).map(|(app, s)| (*app, s.id)) {
                let (app_id, terminal) = (state.app, state.terminal);
                let line = Line::Wanted {
                    request,
                    id,
                    app: app_id,
                    terminal,
                    ending,
                };
                self.tell(app, &line);
            }
        }
        for of in used {
            if let Some((app, id)) = self.shared.get(of).map(|(app, s)| (*app, s.id)) {
                self.tell(app, &Line::Used { id });
            }
        }
        Ok(())
    }

    /// Puts in the texts whose field is there, and gives up on those that waited too long.
    fn deliver(&mut self, now: Instant) -> io::Result<()> {
        while let Some(w) = self.waiting.front() {
            if !self.desk.wl.engine.is_idle() {
                return Ok(());
            }
            let (window, keys, late) = (w.window, w.keys, now >= w.until);
            let check = |s: &Service| {
                let wl = &s.desk.wl;
                obstacle(&wl.field_state(), window, keys, wl.holds_modifier())
            };
            if check(self).is_some() && !late {
                return Ok(());
            }
            // What the desktop has to say about the focus may still be on its way.
            if (keys || w.back > 0) && !self.keyboard_off {
                self.desk.prepare_typing()?;
            } else {
                self.desk.roundtrip()?;
            }
            let stopped = check(self);
            if stopped.is_some() && !late || !self.desk.wl.engine.is_idle() {
                return Ok(());
            }
            let Some(w) = self.waiting.pop_front() else {
                return Ok(());
            };
            let outcome = match stopped {
                Some(o) => o,
                None if w.keys => {
                    let (text, back) = one_line(&w.text, w.back);
                    let typed = self.desk.type_keys(&text)?;
                    if typed {
                        self.desk.left(back)?;
                    }
                    if typed { Outcome::Done } else { Outcome::NotDelivered }
                }
                None => {
                    // The text takes the place of the one that is not final.
                    self.live = None;
                    let (text, back) = if w.careful {
                        self.desk.wl.engine.fit(&w.text, w.back)
                    } else {
                        (w.text, w.back)
                    };
                    if self.desk.insert(&text)? {
                        if !self.keyboard_off {
                            self.desk.left(back)?;
                        }
                        Outcome::Done
                    } else {
                        Outcome::NotDelivered
                    }
                }
            };
            self.answer(w.app, w.n, outcome);
        }
        Ok(())
    }

    fn take(&mut self, what: In) -> io::Result<()> {
        match what {
            In::New(id, to) => {
                self.apps.push(App {
                    id,
                    to,
                    copy: 0,
                    watches: false,
                    holds: false,
                    quiet: false,
                    snippets: Vec::new(),
                });
                self.alone_since = None;
                let hello = Line::Hello {
                    protocol: PROTOCOL,
                    copy: COPY,
                };
                self.tell(id, &hello);
            }
            In::Gone(id) => {
                if self.live.is_some_and(|(app, _)| app == id) {
                    self.clear_live();
                }
                self.waiting.retain(|w| w.app != id);
                self.apps.retain(|a| a.id != id);
                if self.loan.take_if(|l| l.app == id).is_some() {
                    self.take_back();
                }
                if !self.apps.iter().any(|a| a.holds) {
                    self.desk.set_hold(false);
                }
                if self.apps.is_empty() {
                    self.alone_since = Some(Instant::now());
                }
                self.share_snippets()?;
                self.settle()?;
            }
            In::Kind(app, kind) => {
                self.desk.wl.kinds.insert(app, kind);
                self.looking_up = None;
                self.desk.wl.update_engine();
            }
            In::Unknown(id, n) => {
                if let Some(n) = n {
                    self.answer(id, n, Outcome::Unknown);
                }
            }
            In::Request(id, r) => {
                if let Some(outcome) = self.request(id, r.n, r.ask)? {
                    self.answer(id, r.n, outcome);
                }
            }
        }
        Ok(())
    }

    fn clear_live(&mut self) {
        if let Some((_, window)) = self.live.take()
            && self.desk.wl.field_state().window == window
        {
            self.desk.live("");
        }
    }

    /// None: the answer comes later.
    fn request(&mut self, id: u32, n: u64, ask: Ask) -> io::Result<Option<Outcome>> {
        let wants_seat = !matches!(ask, Ask::Hello { .. } | Ask::Watch | Ask::Retire | Ask::Lend { .. });
        if wants_seat && !self.is_lent() && self.last_try.is_some_and(|t| t.elapsed() >= RETRY_ASKED) {
            self.try_for_seat()?;
        }
        let blocked = !self.desk.has_seat();
        let done = Ok(Some(Outcome::Done));
        match ask {
            Ask::Hello { protocol, .. } if protocol != PROTOCOL => Ok(Some(Outcome::Unknown)),
            Ask::Hello { copy, .. } => {
                if let Some(a) = self.app(id) {
                    a.copy = copy;
                }
                done
            }
            Ask::Watch => {
                if let Some(a) = self.app(id) {
                    a.watches = true;
                }
                let field = Line::Field(self.desk.wl.field_state());
                self.tell(id, &field);
                // A loan is short, and no trouble to tell the user about.
                let trouble = blocked && self.loan.is_none() && self.returning.is_none();
                self.tell(id, &Line::Blocked { on: trouble });
                if self.keyboard_off {
                    self.tell(id, &Line::KeyboardOff);
                }
                done
            }
            Ask::Insert { .. } | Ask::Type { .. } | Ask::Live { .. } if blocked => Ok(Some(Outcome::Blocked)),
            Ask::Insert {
                ref text, window, back, ..
            }
            | Ask::Type { ref text, window, back } => {
                self.waiting.push_back(Waiting {
                    app: id,
                    n,
                    text: proto::clean(text),
                    window,
                    back,
                    careful: matches!(ask, Ask::Insert { careful: true, .. }),
                    keys: matches!(ask, Ask::Type { .. }),
                    until: Instant::now() + FIELD_BACK,
                });
                Ok(None)
            }
            Ask::Live { text, .. } if text.is_empty() => {
                if self.live.is_some_and(|(app, _)| app == id) {
                    self.clear_live();
                }
                done
            }
            Ask::Live { text, window } => {
                self.desk.roundtrip()?;
                let field = self.desk.wl.field_state();
                if let Some(o) = obstacle(&field, window, false, false) {
                    return Ok(Some(o));
                }
                self.desk.live(&proto::clean(&text));
                self.live = Some((id, field.window));
                done
            }
            Ask::Hold { on } => {
                if blocked || self.keyboard_off {
                    return Ok(Some(Outcome::Blocked));
                }
                if let Some(a) = self.app(id) {
                    a.holds = on;
                }
                let any = self.apps.iter().any(|a| a.holds);
                self.desk.set_hold(any);
                self.settle()?;
                done
            }
            Ask::Quiet { on } => {
                if let Some(a) = self.app(id) {
                    a.quiet = on;
                }
                let any = self.apps.iter().any(|a| a.quiet);
                self.desk.wl.engine.set_quiet(any);
                done
            }
            Ask::Snippets { list } => {
                if let Some(a) = self.app(id) {
                    a.snippets = list;
                    for s in &mut a.snippets {
                        s.text = s.text.as_deref().map(proto::clean);
                    }
                }
                self.share_snippets()?;
                self.settle()?;
                let off = blocked || self.keyboard_off;
                Ok(Some(if off { Outcome::Blocked } else { Outcome::Done }))
            }
            Ask::Text { request, text, back } => {
                let text = text.map(|t| (proto::clean(&t), back));
                self.desk.wl.engine.answer(request, text, Instant::now());
                done
            }
            Ask::Lend { on: true } => {
                self.lend(id)?;
                done
            }
            Ask::Lend { on: false } => {
                if self.loan.take_if(|l| l.app == id).is_some() {
                    self.take_back();
                }
                done
            }
            Ask::Retire => {
                self.retire = true;
                if let Some(copy) = self.app(id).map(|a| a.copy) {
                    self.successor.announce(copy);
                }
                done
            }
        }
    }

    /// Gives the engine the snippets of all apps, if they changed.
    fn share_snippets(&mut self) -> io::Result<()> {
        let all: Vec<(u32, Snippet)> = self
            .apps
            .iter()
            .flat_map(|a| a.snippets.iter().map(|s| (a.id, s.clone())))
            .collect();
        let quiet = self.apps.iter().any(|a| a.quiet);
        self.desk.wl.engine.set_quiet(quiet);
        if all == self.shared {
            return Ok(());
        }
        // What is under way still belongs to the old list.
        self.desk.wl.engine.drain();
        self.obey()?;
        let list = all.iter().map(|(_, s)| s.clone()).collect();
        self.shared = all;
        self.desk.wl.engine.set_snippets(list);
        Ok(())
    }

    /// Takes the keyboard while an app needs it, and only then.
    fn settle(&mut self) -> io::Result<()> {
        let needed = !self.shared.is_empty() || self.apps.iter().any(|a| a.holds);
        self.desk.set_grab(needed && !self.keyboard_off)
    }
}

/// A file with the number of a newer service that is about to start. The apps of the old one see their connection end
/// at the same moment as the newer app does, and would start the old one again.
pub(crate) struct Successor(PathBuf);

impl Successor {
    pub fn new(socket: &Path) -> Successor {
        Successor(socket.with_extension("next"))
    }
    fn announce(&self, copy: u32) {
        let _ = std::fs::write(&self.0, copy.to_string());
    }
    /// Whether an app with this copy should let another one start the service. It counts for as long as the newer app
    /// tries.
    pub fn is_newer_than(&self, copy: u32) -> bool {
        let fresh = std::fs::metadata(&self.0)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(2));
        let next = std::fs::read_to_string(&self.0).ok().and_then(|n| n.parse().ok());
        fresh && next.is_some_and(|n: u32| n > copy)
    }
    fn arrived(&self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn listen(listener: UnixListener, inbox: Inbox) {
    for (id, client) in listener.incoming().filter_map(Result::ok).enumerate() {
        let (id, inbox) = (id as u32, inbox.clone());
        std::thread::spawn(move || {
            let Ok(to) = client.try_clone() else { return };
            inbox.put(In::New(id, to));
            for line in proto::lines(client) {
                inbox.put(match serde_json::from_str(&line) {
                    Ok(r) => In::Request(id, r),
                    Err(_) => {
                        let any: Option<serde_json::Value> = serde_json::from_str(&line).ok();
                        In::Unknown(id, any.and_then(|v| v.get("n")?.as_u64()))
                    }
                });
            }
            inbox.put(In::Gone(id));
        });
    }
}

/// Runs until no app is left, a newer copy takes over or the desktop goes away.
pub fn serve() -> io::Result<()> {
    let Some((_lock, listener)) = proto::claim().inspect_err(cannot_start)? else {
        cosmic_ext_log::debug!("already-running", "A typing service is already running");
        return Ok(());
    };
    let socket = proto::socket_path().inspect_err(cannot_start)?;
    // Standard error is the system log's, or the terminal's; a file of this name is not written.
    let _ = std::fs::remove_file(socket.with_extension("log"));
    let successor = Successor::new(&socket);
    if !successor.is_newer_than(COPY) {
        successor.arrived();
    }
    let ends = Ends::new(&socket, &std::env::var("XDG_SESSION_ID").unwrap_or_default());
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let keyboard_off = ends.begin(now.as_secs());
    ends.count_signals_as_good();
    if keyboard_off {
        cosmic_ext_log::error!(
            "keyboard-left-alone",
            "The typing service ended badly too often; it leaves the keyboard alone"
        );
    }
    let desk = Desktop::connect()
        .inspect_err(|_| ends.ended_well())
        .inspect_err(cannot_start)?;
    let blocked = !desk.has_seat();
    if blocked {
        cosmic_ext_log::warning!(
            "input-method-taken",
            "Another program is the input method; trying again until it is gone"
        );
    }
    let (tx, rx) = channel();
    let (wake, woken) = UnixStream::pair()
        .and_then(|(wake, woken)| {
            wake.set_nonblocking(true)?;
            woken.set_nonblocking(true)?;
            Ok((wake, woken))
        })
        .inspect_err(cannot_start)?;
    let inbox = Inbox {
        tx,
        wake: Arc::new(wake),
    };
    let mut service = Service {
        desk,
        inbox: inbox.clone(),
        apps: Vec::new(),
        waiting: VecDeque::new(),
        live: None,
        shared: Vec::new(),
        told: FieldState::default(),
        looking_up: None,
        last_try: blocked.then(Instant::now),
        loan: None,
        returning: None,
        successor,
        alone_since: Some(Instant::now()),
        retire: false,
        keyboard_off,
        said_blocked: blocked,
    };
    std::thread::spawn(move || listen(listener, inbox));
    cosmic_ext_log::info!(
        "ready",
        "Typing service ready, version {}, copy {COPY}",
        env!("CARGO_PKG_VERSION")
    );
    let ended = service.run(rx, woken);
    guard::waiting();
    // A desktop that went away is no fault of this program.
    if !service.desk.is_at_fault() {
        ends.ended_well();
        if ended.is_err() {
            cosmic_ext_log::debug!("desktop-gone", "The desktop went away");
        }
    } else {
        cosmic_ext_log::error!(
            "service-failed",
            "The desktop ended the typing service for a wrong request"
        );
    }
    let _ = std::fs::remove_file(socket);
    ended
}

/// The error's kind alone: its text comes from other libraries.
fn cannot_start(e: &io::Error) {
    match e.kind() {
        io::ErrorKind::Unsupported => {
            cosmic_ext_log::error!("start-failed", "This desktop does not let programs insert text")
        }
        // The desktop's library and our own checks give no kind.
        io::ErrorKind::Other => {
            cosmic_ext_log::error!("start-failed", "The typing service could not reach the desktop session")
        }
        kind => cosmic_ext_log::error!("start-failed", "The typing service could not start: {kind:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_goes_only_where_it_was_meant_to() {
        let field = FieldState {
            window: 4,
            active: true,
            ..FieldState::default()
        };
        assert_eq!(obstacle(&field, None, false, true), None);
        assert_eq!(obstacle(&field, Some(4), false, false), None);
        let other = obstacle(&field, Some(5), false, false);
        assert_eq!(other, Some(Outcome::OtherWindow));
        let secret = FieldState {
            secret: true,
            ..field.clone()
        };
        assert_eq!(obstacle(&secret, None, false, false), Some(Outcome::Secret));
        let nothing = FieldState {
            active: false,
            ..field.clone()
        };
        assert_eq!(obstacle(&nothing, None, false, false), Some(Outcome::NoField));
        assert_eq!(obstacle(&nothing, None, true, false), Some(Outcome::NoField));
        let terminal = FieldState {
            takes_keys: true,
            ..nothing
        };
        assert_eq!(obstacle(&terminal, None, true, false), None);
        assert_eq!(obstacle(&terminal, None, true, true), Some(Outcome::Held));
    }

    #[test]
    fn an_older_app_waits_for_a_newer_service() {
        let dir = tempfile::tempdir().unwrap();
        let s = Successor::new(&dir.path().join("x.sock"));
        assert!(!s.is_newer_than(1));
        s.announce(3);
        assert!(s.is_newer_than(2) && !s.is_newer_than(3));
        s.arrived();
        assert!(!s.is_newer_than(2));
    }
}
