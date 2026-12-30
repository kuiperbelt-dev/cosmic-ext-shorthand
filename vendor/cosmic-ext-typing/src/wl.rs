//! The connection to the desktop: the input method, its hold on the keyboard, and a virtual keyboard that passes the
//! keys on.

use std::collections::{HashMap, HashSet};
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::backend::WaylandError;
use wayland_client::protocol::{
    wl_callback::{self, WlCallback},
    wl_keyboard::KeyState,
    wl_registry,
    wl_seat::WlSeat,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1;
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as idle, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{ContentHint, ContentPurpose};
use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_keyboard_grab_v2::{Event as GrabEvent, ZwpInputMethodKeyboardGrabV2},
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
        zwp_input_method_v2::{self as im, ZwpInputMethodV2},
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    },
};
use xkbcommon::xkb::{self, compose};

use crate::engine::{Act, Engine, Field, Input, Lines, Said, Takes};
use crate::focus::{Windows, is_cosmic};
use crate::proto::{Before, FieldState};
use crate::target::Kind;
use crate::type_out::parts;
use crate::{grab, guard};

const BACKSPACE: u32 = 14;
const LEFT_SHIFT: u32 = 42;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;
/// A key that no keyboard has.
const NO_KEY: u32 = 240;
/// Longer texts go in pieces. Older programs cannot take more in one message.
const PIECE: usize = 4000;
/// The keyboard is given back after this long without a key.
const PAUSE: Duration = Duration::from_millis(500);
/// Input after a rest of this many milliseconds is looked at: a key or the mouse?
const SHORT_REST: u32 = 20;
/// The mouse is done after this many milliseconds without any input. A program needs time to open its menu.
const LONG_REST: u32 = 120;
/// So many keys are typed before the program gets time to take them.
const BURST: usize = 50;
/// Shift, Ctrl, Alt and Super in the masks of a key map.
const HOLDABLE: u32 = 1 | 4 | 8 | 64;
/// What a field says within this time of getting text is its answer to that.
const ECHO: Duration = Duration::from_millis(500);

/// What the text field said. It counts from the next `Done`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Reported {
    active: bool,
    secret: bool,
    /// The end of the text before the cursor, no longer than an abbreviation. None: the field does not say.
    before: Option<String>,
    /// How many bytes before the cursor it reports.
    reported: usize,
    /// Some text is selected.
    selection: bool,
}

/// Tells from the modifiers when a shortcut is let go: any that was down at the start is up again.
#[derive(Debug, Default)]
struct Hold {
    first: Option<u32>,
}
impl Hold {
    fn let_go(&mut self, depressed: u32) -> bool {
        let now = depressed & HOLDABLE;
        let first = *self.first.get_or_insert(now);
        first == 0 || now & first != first
    }
}

/// The user's key map, and what the keys mean by it.
struct Keys {
    map: xkb::Keymap,
    state: xkb::State,
    compose: Option<compose::State>,
    /// The characters of the layout with this number.
    typeable: (u32, Rc<HashSet<char>>),
}

impl Keys {
    fn new(map: xkb::Keymap, context: &xkb::Context) -> Keys {
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(std::env::var_os)
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "C".into());
        let table = compose::Table::new_from_locale(context, &locale, compose::COMPILE_NO_FLAGS);
        Keys {
            state: xkb::State::new(&map),
            typeable: (0, Rc::new(typeable(&map, 0))),
            map,
            compose: table.ok().map(|t| compose::State::new(&t, compose::STATE_NO_FLAGS)),
        }
    }

    fn is_modifier(&self, code: u32) -> bool {
        let sym = self.state.key_get_one_sym((code + 8).into());
        sym.is_modifier_key() || sym == xkb::Keysym::ISO_Level3_Shift
    }

    /// The modifiers that this key alone holds down.
    fn mask(&self, code: u32) -> u32 {
        let mut alone = xkb::State::new(&self.map);
        alone.update_key((code + 8).into(), xkb::KeyDirection::Down);
        alone.serialize_mods(xkb::STATE_MODS_DEPRESSED)
    }

    /// Alt with a letter, F10 and the menu key open menus.
    fn calls_menu(&self, code: u32) -> bool {
        use xkb::Keysym;
        let alt = self
            .state
            .mod_name_is_active(xkb::MOD_NAME_ALT, xkb::STATE_MODS_EFFECTIVE);
        let sym = self.state.key_get_one_sym((code + 8).into());
        alt && !self.is_modifier(code) || matches!(sym, Keysym::F10 | Keysym::Menu)
    }

    fn said(&mut self, code: u32) -> Said {
        use xkb::Keysym;
        let held = |name: &str| self.state.mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE);
        let shortcut = held(xkb::MOD_NAME_CTRL) || held(xkb::MOD_NAME_ALT) || held(xkb::MOD_NAME_LOGO);
        if self.is_modifier(code) {
            return Said::Nothing;
        }
        let sym = self.state.key_get_one_sym((code + 8).into());
        if shortcut {
            return Said::Other;
        }
        if let Some(c) = &mut self.compose
            && c.feed(sym) == compose::FeedResult::Accepted
        {
            match c.status() {
                compose::Status::Composing => return Said::Nothing,
                compose::Status::Composed => {
                    let text = c.utf8().unwrap_or_default();
                    c.reset();
                    return Said::Composed(text);
                }
                compose::Status::Cancelled => {
                    c.reset();
                    return Said::Other;
                }
                compose::Status::Nothing => {}
            }
        }
        if sym == Keysym::BackSpace {
            return Said::Backspace;
        }
        if matches!(sym, Keysym::Return | Keysym::KP_Enter) {
            return Said::Enter;
        }
        let text = self.state.key_get_utf8((code + 8).into());
        if text.is_empty() || text.chars().any(char::is_control) {
            Said::Other
        } else {
            Said::Text(text)
        }
    }

    /// The key and whether it takes Shift, for a character that the layout has.
    fn find(&self, c: char, layout: u32) -> Option<(u32, bool)> {
        let sym = xkb::utf32_to_keysym(c as u32);
        (9..200u32).find_map(|k| {
            (0..2)
                .find(|l| {
                    let syms = self.map.key_get_syms_by_level(k.into(), layout, *l);
                    syms == [sym]
                })
                .map(|l| (k - 8, l == 1))
        })
    }
}

/// The characters that a key gives alone or with Shift.
fn typeable(map: &xkb::Keymap, layout: u32) -> HashSet<char> {
    (9..200u32)
        .flat_map(|k| (0..2).map(move |level| (k, level)))
        .filter_map(|(k, level)| match map.key_get_syms_by_level(k.into(), layout, level) {
            [sym] => sym.key_char().filter(|c| !c.is_control()),
            _ => None,
        })
        .collect()
}

pub struct Wl {
    seat: Option<WlSeat>,
    methods: Option<ZwpInputMethodManagerV2>,
    keyboards: Option<ZwpVirtualKeyboardManagerV1>,
    list: Option<ExtForeignToplevelListV1>,
    idle: Option<ExtIdleNotifierV1>,
    /// There was input after a rest, and no key of it has come yet.
    stirred: bool,
    /// The sync after the last keys sent from here. The desktop reports those as input too.
    own_keys: u32,
    /// The mouse is in use, or a menu was called with a key.
    aside: bool,
    /// Not even the keys that are down wait for their way up.
    at_once: bool,
    pub windows: Windows,
    /// Of each app that had the focus. The service looks them up.
    pub kinds: HashMap<String, Kind>,
    said: Reported,
    field: Reported,
    serial: u32,
    unavailable: bool,
    forward: Option<ZwpVirtualKeyboardV1>,
    context: xkb::Context,
    keys: Option<Keys>,
    /// The keys that are down, of those pressed since the keyboard was taken.
    down: HashSet<u32>,
    last_key: Instant,
    /// The modifiers held by keys pressed before that.
    held_before: u32,
    /// Held, latched, locked, and the layout. What is held comes from the keys: the desktop's own idea of it is wrong
    /// for a moment whenever `seat_mods` was set from here.
    mods: [u32; 4],
    /// What the desktop gives a program along with the next key.
    seat_mods: [u32; 4],
    /// Modifiers went up or down since `seat_mods` was sent last.
    mods_moved: bool,
    /// The desktop has said which modifiers are held.
    mods_known: bool,
    /// The virtual keyboard uses the user's key map itself. A copy would do, but COSMIC forgets Caps Lock and the layout
    /// each time it changes between two maps.
    shares_map: bool,
    synced: u32,
    hold: Option<Hold>,
    pub let_go: bool,
    committed: Option<Instant>,
    touched: bool,
    pub engine: Engine,
}

impl Wl {
    /// What the watching apps are told.
    pub fn field_state(&self) -> FieldState {
        let (window, app) = self.windows.focused();
        let secret = self.field.secret;
        FieldState {
            window,
            app: app.to_string(),
            active: self.field.active,
            secret,
            reports_text: self.field.before.is_some(),
            before: match &self.field.before {
                Some(b) if !secret => Before::of(b),
                _ => Before::Unknown,
            },
            terminal: self.kind() == Some(Kind::Terminal),
            takes_keys: self.takes_keys(),
            touched: self.touched,
        }
    }

    /// None: it was not looked up yet.
    fn kind(&self) -> Option<Kind> {
        self.kinds.get(self.windows.focused().1).copied()
    }

    /// There is no text field, but every key press is text.
    fn takes_keys(&self) -> bool {
        !self.field.active && matches!(self.kind(), Some(Kind::Terminal | Kind::Editor | Kind::CodeEditor))
    }

    /// Tells the engine about the field and the window.
    pub fn update_engine(&mut self) {
        let (window, app) = self.windows.focused();
        let kind = self.kind();
        let f = &self.field;
        let takes = match (kind, &self.keys) {
            _ if f.active => Takes::All,
            (Some(Kind::CodeEditor), _) => Takes::NoEmoji,
            // Most other programs without a text field are X11 ones, which read keys by a key map of their own.
            (_, Some(k)) => Takes::Only(k.typeable.1.clone()),
            _ => Takes::All,
        };
        let field = Field {
            window,
            active: f.active,
            keys: self.takes_keys(),
            secret: f.secret,
            before: f.before.clone().filter(|_| !f.selection),
            reported: f.reported,
            selection: f.selection,
            takes,
            lines: match kind {
                _ if !f.active => Lines::No,
                None | Some(Kind::Terminal) => Lines::No,
                Some(Kind::CodeEditor) => Lines::IfSeen,
                // A program that does not report its text may be a terminal.
                _ if f.before.is_some() || is_cosmic(app) => Lines::Yes,
                _ => Lines::No,
            },
        };
        self.engine.set_field(field, Instant::now());
    }

    pub fn holds_modifier(&self) -> bool {
        self.mods[0] & HOLDABLE != 0
    }

    fn set_mods(&mut self, mods: [u32; 4]) {
        self.mods = mods;
        let [depressed, latched, locked, group] = mods;
        if let Some(k) = &mut self.keys {
            k.state.update_mask(depressed, latched, locked, 0, 0, group);
            if k.typeable.0 != group {
                k.typeable = (group, Rc::new(typeable(&k.map, group)));
                self.update_engine();
            }
        }
        self.engine.input(Input::Mods(mods), Instant::now());
        if let Some(h) = &mut self.hold {
            self.let_go |= h.let_go(depressed);
        }
    }

    /// The modifiers that are held.
    fn held(&self) -> u32 {
        let Some(k) = &self.keys else { return self.held_before };
        let codes = self.down.iter().filter(|c| k.is_modifier(**c));
        codes.fold(self.held_before, |all, c| all | k.mask(*c))
    }

    /// Nothing is down that the program with the focus has heard of from here.
    pub fn all_up(&self) -> bool {
        self.down.is_empty() && self.mods[0] == 0 && self.engine.is_idle()
    }
}

pub struct Desktop {
    conn: Connection,
    queue: EventQueue<Wl>,
    pub wl: Wl,
    method: Option<ZwpInputMethodV2>,
    grab: Option<ZwpInputMethodKeyboardGrabV2>,
    wants_grab: bool,
    syncs: u32,
    /// The modifiers that go with the next key, by the order of what was typed.
    shown_mods: [u32; 4],
    /// The sync that tells when the last modifiers sent have arrived.
    mods_sync: Option<u32>,
}

fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// `text` in pieces of at most `most` bytes, one of them at least: an empty text still completes a deletion.
fn pieces(mut text: &str, most: usize) -> Vec<&str> {
    let mut out = Vec::new();
    loop {
        let (piece, rest) = text.split_at(text.floor_char_boundary(most));
        out.push(piece);
        text = rest;
        if text.is_empty() {
            return out;
        }
    }
}

impl Desktop {
    pub fn connect() -> io::Result<Desktop> {
        let shares_map = Desktop::open()?.can_share_map().unwrap_or(false);
        let mut d = Desktop::open()?;
        if d.wl.windows.info.is_none() || d.wl.list.is_none() {
            cosmic_ext_log::warning!(
                "windows-not-watched",
                "This desktop does not say which window has the focus"
            );
        }
        if shares_map {
            d.share_map()?;
        } else {
            cosmic_ext_log::warning!(
                "key-map-copied",
                "This desktop needs a copy of the key map; Caps Lock may not last while snippets are on"
            );
        }
        d.roundtrip()?;
        d.take_seat()?;
        Ok(d)
    }

    fn open() -> io::Result<Desktop> {
        let conn = Connection::connect_to_env().map_err(other)?;
        let queue = conn.new_event_queue();
        let qh = queue.handle();
        conn.display().get_registry(&qh, ());
        let wl = Wl {
            seat: None,
            methods: None,
            keyboards: None,
            list: None,
            idle: None,
            stirred: false,
            own_keys: 0,
            aside: false,
            at_once: false,
            windows: Windows::default(),
            kinds: HashMap::new(),
            said: Reported::default(),
            field: Reported::default(),
            serial: 0,
            unavailable: false,
            forward: None,
            context: xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            keys: None,
            down: HashSet::new(),
            last_key: Instant::now(),
            held_before: 0,
            mods: [0; 4],
            seat_mods: [0; 4],
            mods_moved: false,
            mods_known: false,
            shares_map: false,
            synced: 0,
            hold: None,
            let_go: false,
            committed: None,
            touched: true,
            engine: Engine::new(Instant::now()),
        };
        let mut d = Desktop {
            conn,
            queue,
            wl,
            method: None,
            grab: None,
            wants_grab: false,
            syncs: 0,
            shown_mods: [0; 4],
            mods_sync: None,
        };
        d.roundtrip()?;
        let (Some(seat), Some(_), Some(keyboards)) = (&d.wl.seat, &d.wl.methods, &d.wl.keyboards) else {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "no input method or virtual keyboard",
            ));
        };
        d.wl.forward = Some(keyboards.create_virtual_keyboard(seat, &qh, ()));
        match &d.wl.idle {
            Some(i) => [SHORT_REST, LONG_REST]
                .into_iter()
                .for_each(|rest| drop(i.get_input_idle_notification(rest, seat, &qh, rest))),
            None => cosmic_ext_log::warning!(
                "mouse-not-watched",
                "This desktop does not say when the mouse is used; menus may stay shut while snippets are on"
            ),
        }
        Ok(d)
    }

    /// Has the virtual keyboard use the user's own key map.
    fn share_map(&mut self) -> io::Result<()> {
        if let Some(forward) = &self.wl.forward {
            let nothing = rustix::fs::memfd_create("no-keymap", rustix::fs::MemfdFlags::CLOEXEC)?;
            forward.keymap(0, nothing.as_fd(), 0);
        }
        self.wl.shares_map = true;
        Ok(())
    }

    /// A desktop that cannot do this ends the connection, so it is tried on one of its own.
    fn can_share_map(mut self) -> io::Result<bool> {
        self.share_map()?;
        if let Some(forward) = &self.wl.forward {
            forward.key(0, NO_KEY, 0);
        }
        self.roundtrip().map(|()| true)
    }

    /// Connects as the desktop's input method. False: another program is that already.
    pub fn take_seat(&mut self) -> io::Result<bool> {
        let (Some(seat), Some(methods)) = (&self.wl.seat, &self.wl.methods) else {
            return Ok(false);
        };
        self.wl.unavailable = false;
        (self.wl.said, self.wl.field, self.wl.serial) = Default::default();
        let method = methods.get_input_method(seat, &self.queue.handle(), ());
        self.roundtrip()?;
        if self.wl.unavailable {
            method.destroy();
        } else {
            self.method = Some(method);
        }
        Ok(self.has_seat())
    }

    pub fn has_seat(&self) -> bool {
        self.method.is_some()
    }

    /// Stops being the input method. On return the desktop has let go, so another program can be it.
    pub fn leave_seat(&mut self) -> io::Result<()> {
        if let Some(g) = self.grab.take() {
            grab::give_back(&self.conn, &g).map_err(other)?;
            self.mods_sync = None;
            // Keys that were on their way have to be passed on, and COSMIC takes them only from the input method.
            self.roundtrip()?;
            self.wl.engine.drain();
            self.obey(|_, _, _| {}, |_| {})?;
        }
        if let Some(method) = self.method.take() {
            method.destroy();
            self.roundtrip()?;
        }
        (self.wl.said, self.wl.field, self.wl.hold) = Default::default();
        // What is let go from here on is not heard of.
        self.wl.down.clear();
        (self.wl.mods, self.wl.held_before) = Default::default();
        self.wl.engine.forget();
        self.wl.update_engine();
        Ok(())
    }

    /// The desktop ended the connection because this program did something wrong.
    pub fn is_at_fault(&self) -> bool {
        self.conn.protocol_error().is_some()
    }

    /// Handles what has arrived.
    pub fn dispatch(&mut self) -> io::Result<()> {
        self.queue.dispatch_pending(&mut self.wl).map(|_| ()).map_err(other)
    }

    fn flush(&self) -> io::Result<()> {
        loop {
            match self.conn.flush() {
                Ok(()) => return Ok(()),
                // The desktop is behind with reading.
                Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                    let backend = self.conn.backend();
                    let fd = backend.poll_fd();
                    guard::waiting();
                    let polled = poll(&mut [PollFd::new(&fd, PollFlags::OUT)], None);
                    guard::working();
                    match polled {
                        Ok(_) | Err(rustix::io::Errno::INTR) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                Err(e) => return Err(other(e)),
            }
        }
    }

    /// Sends what there is to send and sleeps until the desktop has news, `until` has come or `also` can be read.
    /// Returns whether it can.
    pub fn wait(&mut self, until: Option<Instant>, also: Option<&UnixStream>) -> io::Result<bool> {
        self.flush()?;
        let Some(read) = self.queue.prepare_read() else {
            return Ok(false);
        };
        let left = until.map(|t| {
            let left = t.saturating_duration_since(Instant::now()) + Duration::from_micros(200);
            Timespec {
                tv_sec: left.as_secs() as _,
                tv_nsec: left.subsec_nanos() as _,
            }
        });
        let (news, also) = {
            let fd = read.connection_fd();
            let mut fds = vec![PollFd::new(&fd, PollFlags::IN)];
            fds.extend(also.map(|a| PollFd::new(a, PollFlags::IN)));
            guard::waiting();
            let polled = poll(&mut fds, left.as_ref());
            guard::working();
            match polled {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(e) => return Err(e.into()),
            }
            let ready = |f: &PollFd| !f.revents().is_empty();
            (ready(&fds[0]), fds.get(1).is_some_and(ready))
        };
        if news {
            match read.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(other(e)),
            }
        }
        Ok(also)
    }

    /// `Wl::synced` reaches this number when the desktop has handled everything sent so far.
    fn sync(&mut self) -> u32 {
        self.syncs += 1;
        self.conn.display().sync(&self.queue.handle(), ());
        self.syncs
    }

    /// Has the desktop give these modifiers along with the next key, if it would not by itself.
    fn show_mods(&mut self) {
        let mods = self.shown_mods;
        if self.wl.seat_mods != mods
            && let Some(forward) = &self.wl.forward
        {
            forward.modifiers(mods[0], mods[1], mods[2], mods[3]);
            self.wl.seat_mods = mods;
            self.wl.mods_moved = false;
            if self.wl.shares_map {
                self.mods_sync = Some(self.sync());
            }
        }
    }

    /// If the user pressed or released a modifier while others were on their way to the desktop, those have overwritten
    /// it. Then they are sent again.
    fn check_mods(&mut self) {
        if self.mods_sync.is_some_and(|n| self.wl.synced >= n) {
            self.mods_sync = None;
            if self.wl.mods_moved {
                self.forget_seat_mods();
                self.show_mods();
            }
        }
    }

    fn forget_seat_mods(&mut self) {
        self.wl.seat_mods = [u32::MAX; 4];
    }

    /// Waits until the desktop has handled everything sent so far, and handles what it says to it.
    pub fn roundtrip(&mut self) -> io::Result<()> {
        let sync = self.sync();
        loop {
            self.dispatch()?;
            if self.wl.synced >= sync {
                return Ok(());
            }
            self.wait(None, None)?;
        }
    }

    /// Whether all keys come here first. `settle` takes the keyboard or gives it back.
    pub fn set_grab(&mut self, on: bool) -> io::Result<()> {
        self.wants_grab = on;
        self.settle()
    }

    /// The desktop opens no menu while somebody has the keyboard. So it is held only where abbreviations work, and given
    /// back as soon as the mouse is used or a key calls a menu.
    fn has_reason(&self) -> bool {
        self.wants_grab && (self.wl.hold.is_some() || self.wl.engine.is_open() && !self.wl.aside)
    }

    /// Input that brings no key is the mouse, a touchpad or a finger. The desktop sends the key along with the news of
    /// input, so there is nothing to wait for. A program may open its menu within a few milliseconds.
    fn look_for_mouse(&mut self) -> io::Result<()> {
        if self.wl.stirred && self.grab.is_some() {
            // The rest of a message that was cut in two.
            self.wait(Some(Instant::now()), None)?;
            self.dispatch()?;
        }
        if std::mem::take(&mut self.wl.stirred) {
            // The desktop takes the keyboard away without a word when the switcher or the launcher opens. What seems to
            // be held then may be up.
            (self.wl.aside, self.wl.at_once) = (true, true);
            self.wl.engine.forget();
        }
        Ok(())
    }

    fn take(&mut self) -> io::Result<()> {
        if self.grab.is_none()
            && let Some(method) = &self.method
        {
            self.wl.keys = None;
            self.wl.down.clear();
            (self.wl.last_key, self.wl.at_once) = (Instant::now(), false);
            self.wl.mods = [0; 4];
            (self.wl.mods_known, self.wl.held_before) = (false, 0);
            (self.wl.seat_mods, self.shown_mods) = ([0; 4], [0; 4]);
            let data = self.queue.handle().make_data::<ZwpInputMethodKeyboardGrabV2, _>(());
            self.grab = Some(grab::take(&self.conn, method, data).map_err(other)?);
        }
        Ok(())
    }

    /// Gives the keyboard back when nobody wants it any more, all keys are up and the user pauses.
    pub fn settle(&mut self) -> io::Result<()> {
        self.look_for_mouse()?;
        if self.has_reason() {
            self.take()?;
        } else if self.gives_back().is_some_and(|t| Instant::now() >= t)
            && let Some(g) = self.grab.take()
        {
            grab::give_back(&self.conn, &g).map_err(other)?;
            self.mods_sync = None;
        }
        Ok(())
    }

    /// When `settle` can give the keyboard back, if no key comes before.
    pub fn gives_back(&self) -> Option<Instant> {
        let up = self.wl.all_up() && self.mods_sync.is_none() || self.wl.at_once && self.wl.engine.is_idle();
        let can = !self.has_reason() && self.grab.is_some() && up;
        let pause = if self.wl.aside { Duration::ZERO } else { PAUSE };
        can.then(|| self.wl.last_key + pause)
    }

    /// Starts or stops watching for the way up of a shortcut. `settle` takes the keyboard for it.
    pub fn set_hold(&mut self, on: bool) {
        self.wl.let_go = false;
        self.wl.hold = on.then(Hold::default);
        // Without the keyboard, what is known of the modifiers is old.
        if self.grab.is_some()
            && self.wl.mods_known
            && let Some(h) = &mut self.wl.hold
        {
            self.wl.let_go = h.let_go(self.wl.mods[0]);
        }
    }

    fn wrote(&mut self) {
        (self.wl.committed, self.wl.touched) = (Some(Instant::now()), false);
    }

    /// False when the field went away before all of it was in.
    fn commit(&mut self, text: &str) -> io::Result<bool> {
        let window = self.wl.windows.focused().0;
        for (i, piece) in pieces(text, PIECE).into_iter().enumerate() {
            if i > 0 {
                self.roundtrip()?;
            }
            let here = self.wl.field.active && self.wl.windows.focused().0 == window;
            let Some(method) = self.method.as_ref().filter(|_| here) else {
                return Ok(false);
            };
            method.commit_string(piece.to_string());
            method.commit(self.wl.serial);
            self.wrote();
        }
        Ok(true)
    }

    /// Puts text into the focused field, which must be there. True when it still was afterwards.
    pub fn insert(&mut self, text: &str) -> io::Result<bool> {
        let window = self.wl.windows.focused().0;
        self.wl.engine.forget();
        let sent = self.commit(text)?;
        self.roundtrip()?;
        Ok(sent && self.wl.field.active && self.wl.windows.focused().0 == window)
    }

    /// Shows text that is not final at the cursor. An empty one clears it.
    pub fn live(&mut self, text: &str) {
        let Some(method) = self.method.as_ref().filter(|_| self.wl.field.active) else {
            return;
        };
        if !text.is_empty() {
            self.wl.engine.forget();
            let text = &text[text.ceil_char_boundary(text.len().saturating_sub(PIECE))..];
            let end = text.len() as i32;
            method.set_preedit_string(text.to_string(), end, end);
        }
        method.commit(self.wl.serial);
        self.wrote();
    }

    /// Has all keys come here first and learns which modifiers are down, before `type_keys` and `left`.
    pub fn prepare_typing(&mut self) -> io::Result<()> {
        self.take()?;
        self.roundtrip()
    }

    /// Puts text into a program without a text field. False: it cannot read all characters.
    pub fn type_keys(&mut self, text: &str) -> io::Result<bool> {
        if !self.wl.engine.takes(text) {
            return Ok(false);
        }
        if !self.type_with_layout(text)? {
            self.type_text(text)?;
        }
        self.wl.engine.forget();
        self.wrote();
        Ok(true)
    }

    /// Presses Left so often.
    pub fn left(&mut self, times: u32) -> io::Result<()> {
        if times > 0 {
            self.show_mods();
            if let Some(forward) = &self.wl.forward {
                press(forward, LEFT, times);
            }
            self.wl.own_keys = self.sync();
        }
        self.flush()
    }

    /// Types with a key map made for this text.
    fn type_text(&mut self, text: &str) -> io::Result<()> {
        let (Some(keyboards), Some(seat)) = (self.wl.keyboards.clone(), self.wl.seat.clone()) else {
            return Ok(());
        };
        let [_, _, locked, group] = self.wl.mods;
        let keyboard = keyboards.create_virtual_keyboard(&seat, &self.queue.handle(), ());
        let mut time = 0;
        for part in parts(text) {
            let (file, length) = part.map()?;
            keyboard.keymap(1, file.as_fd(), length);
            for (i, c) in part.text.chars().enumerate() {
                if i % BURST == 0 {
                    self.roundtrip()?;
                }
                let Some(code) = part.key(c) else { continue };
                keyboard.key(time, code, 1);
                keyboard.key(time + 1, code, 0);
                time += 2;
                self.flush()?;
                guard::working();
                std::thread::sleep(Duration::from_millis(1));
            }
            self.roundtrip()?;
        }
        keyboard.destroy();
        if self.wl.shares_map
            && let Some(forward) = &self.wl.forward
        {
            // With the next key, the desktop goes back to the user's key map and forgets Caps Lock and the layout.
            forward.key(0, NO_KEY, 0);
            self.wl.set_mods([self.wl.held(), 0, locked, group]);
            self.forget_seat_mods();
        }
        self.wl.engine.forget();
        self.wrote();
        self.roundtrip()
    }

    /// Types with the keys of the user's own layout, which X11 programs understand as well. False: it lacks a
    /// character.
    fn type_with_layout(&mut self, text: &str) -> io::Result<bool> {
        let (Some(keys), Some(forward)) = (&self.wl.keys, self.wl.forward.clone()) else {
            return Ok(false);
        };
        let [_, _, locked, layout] = self.wl.mods;
        let Some(found) = text.chars().map(|c| keys.find(c, layout)).collect::<Option<Vec<_>>>() else {
            return Ok(false);
        };
        // Caps Lock would turn the letters around. The engine sets it again.
        let caps = 2;
        for (i, (code, shift)) in found.into_iter().enumerate() {
            if i % BURST == BURST - 1 {
                self.roundtrip()?;
                guard::working();
            }
            forward.modifiers(shift.into(), 0, locked & !caps, layout);
            if shift {
                forward.key(0, LEFT_SHIFT, 1);
            }
            forward.key(0, code, 1);
            forward.key(0, code, 0);
            if shift {
                forward.key(0, LEFT_SHIFT, 0);
            }
        }
        self.forget_seat_mods();
        Ok(true)
    }

    /// Does what the engine says, until it says no more. `want` and `used` are for the apps.
    pub fn obey(&mut self, mut want: impl FnMut(u64, usize, String), mut used: impl FnMut(usize)) -> io::Result<()> {
        loop {
            let acts = self.wl.engine.acts();
            if acts.is_empty() {
                self.show_mods();
                self.check_mods();
                return Ok(());
            }
            for a in acts {
                let is_modifier = |code| self.wl.keys.as_ref().is_some_and(|k| k.is_modifier(code));
                match a {
                    // The desktop has seen the key itself. A program hears of its modifier with the next one.
                    Act::Key { code, .. } if is_modifier(code) => {}
                    Act::Key { .. } | Act::Erase(_) | Act::Left(_) | Act::Right(_) => self.show_mods(),
                    _ => {}
                }
                let Some(forward) = self.wl.forward.clone() else {
                    return Ok(());
                };
                match a {
                    Act::Key { time, code, down } => {
                        let pass_on = || forward.key(time, code, down.into());
                        match &self.method {
                            // It came while the keyboard was given back.
                            Some(m) if self.grab.is_none() => grab::lend(&self.conn, m, pass_on).map_err(other)?,
                            _ => pass_on(),
                        }
                    }
                    Act::Mods(m) => self.shown_mods = m,
                    Act::Erase(n) => press(&forward, BACKSPACE, n as u32),
                    Act::Left(n) => press(&forward, LEFT, n),
                    Act::Right(n) => press(&forward, RIGHT, n),
                    Act::Cut(before, after) => {
                        if let Some(m) = &self.method {
                            m.delete_surrounding_text(before as u32, after as u32);
                        }
                    }
                    Act::Put(text) if self.wl.field.active => {
                        self.commit(&text)?;
                    }
                    Act::Put(text) => {
                        if !self.type_with_layout(&text)? {
                            self.type_text(&text)?;
                        }
                        self.wrote();
                    }
                    Act::Want { request, of, ending } => want(request, of, ending),
                    Act::Used(of) => used(of),
                }
            }
            self.wl.own_keys = self.sync();
        }
    }
}

fn press(keyboard: &ZwpVirtualKeyboardV1, code: u32, times: u32) {
    for _ in 0..times {
        keyboard.key(0, code, 1);
        keyboard.key(0, code, 0);
    }
}

impl Dispatch<WlCallback, ()> for Wl {
    fn event(s: &mut Self, _: &WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        s.synced += 1;
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Wl {
    fn event(
        s: &mut Self,
        r: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = e
        else {
            return;
        };
        match interface.as_str() {
            "wl_seat" if s.seat.is_none() => s.seat = Some(r.bind(name, 1, q, ())),
            "zwp_input_method_manager_v2" => s.methods = Some(r.bind(name, 1, q, ())),
            "zwp_virtual_keyboard_manager_v1" => s.keyboards = Some(r.bind(name, 1, q, ())),
            "zcosmic_toplevel_info_v1" if version >= 2 => {
                s.windows.info = Some(r.bind(name, version.min(3), q, ()));
            }
            "ext_idle_notifier_v1" if version >= 2 => s.idle = Some(r.bind(name, 2, q, ())),
            "ext_foreign_toplevel_list_v1" => s.list = Some(r.bind(name, 1, q, ())),
            _ => {}
        }
    }
}

impl Dispatch<ZwpInputMethodV2, ()> for Wl {
    fn event(s: &mut Self, _: &ZwpInputMethodV2, e: im::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            im::Event::Activate => {
                s.said = Reported {
                    active: true,
                    ..Reported::default()
                }
            }
            im::Event::Deactivate => s.said = Reported::default(),
            im::Event::SurroundingText { text, cursor, anchor } => {
                let before = text.get(..cursor as usize).unwrap_or_default();
                s.said.before = Some(s.engine.end_of(before).to_string());
                s.said.reported = before.len();
                s.said.selection = cursor != anchor;
            }
            im::Event::ContentType { hint, purpose } => {
                let hint = match hint {
                    WEnum::Value(h) => h.bits(),
                    WEnum::Unknown(bits) => bits,
                };
                let hidden = ContentHint::HiddenText | ContentHint::SensitiveData;
                s.said.secret = hint & hidden.bits() != 0
                    || matches!(purpose, WEnum::Value(ContentPurpose::Password | ContentPurpose::Pin));
            }
            im::Event::Done => {
                s.touched |= s.committed.is_none_or(|t| t.elapsed() > ECHO);
                s.serial += 1;
                if s.said.secret
                    && let Some(before) = &mut s.said.before
                {
                    before.clear();
                }
                s.field = s.said.clone();
                s.update_engine();
            }
            im::Event::Unavailable => s.unavailable = true,
            _ => {}
        }
    }
}

impl Dispatch<ZwpInputMethodKeyboardGrabV2, ()> for Wl {
    fn event(
        s: &mut Self,
        _: &ZwpInputMethodKeyboardGrabV2,
        e: GrabEvent,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Everything is passed on: a program that never hears Super go up ignores typing afterwards.
        let Some(forward) = &s.forward else { return };
        let now = Instant::now();
        match e {
            GrabEvent::Keymap { format, fd, size } => {
                if !s.shares_map {
                    forward.keymap(format.into(), fd.as_fd(), size);
                }
                // SAFETY: the desktop's key map does not change after it was sent.
                let map = unsafe {
                    xkb::Keymap::new_from_fd(
                        &s.context,
                        fd,
                        size as usize,
                        xkb::KEYMAP_FORMAT_TEXT_V1,
                        xkb::KEYMAP_COMPILE_NO_FLAGS,
                    )
                };
                s.keys = map.ok().flatten().map(|m| Keys::new(m, &s.context));
                if s.keys.is_none() {
                    cosmic_ext_log::warning!("key-map-unreadable", "The key map could not be read");
                }
                s.update_engine();
            }
            GrabEvent::Key { time, key, state, .. } => {
                let down = state == WEnum::Value(KeyState::Pressed);
                (s.last_key, s.stirred) = (now, false);
                if down {
                    s.down.insert(key);
                } else if !s.down.remove(&key)
                    && let Some(k) = &s.keys
                    && k.is_modifier(key)
                {
                    s.held_before &= !k.mask(key);
                }
                let code = key;
                let said = match &mut s.keys {
                    Some(k) if down => k.said(key),
                    _ => Said::Nothing,
                };
                if down && s.keys.as_ref().is_some_and(|k| k.calls_menu(code)) {
                    (s.aside, s.at_once) = (true, true);
                }
                let key = Input::Key {
                    time,
                    code: key,
                    down,
                    said,
                };
                s.engine.input(key, now);
                if s.keys.as_ref().is_some_and(|k| k.is_modifier(code)) {
                    s.mods_moved = true;
                    s.set_mods([s.held(), s.mods[1], s.mods[2], s.mods[3]]);
                }
            }
            GrabEvent::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if !std::mem::replace(&mut s.mods_known, true) || s.keys.is_none() {
                    s.held_before = mods_depressed;
                }
                s.mods_moved = true;
                if s.shares_map {
                    s.seat_mods = [mods_depressed, mods_latched, mods_locked, group];
                }
                s.set_mods([s.held(), mods_latched, mods_locked, group]);
            }
            GrabEvent::RepeatInfo { rate, delay } => {
                let never = rate <= 0;
                s.engine.set_repeat(if never { u32::MAX } else { delay.max(1) as u32 });
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, u32> for Wl {
    fn event(
        s: &mut Self,
        _: &ExtIdleNotificationV1,
        e: idle::Event,
        rest: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            idle::Event::Idled if *rest == LONG_REST => s.aside = false,
            idle::Event::Resumed if *rest == SHORT_REST => s.stirred = s.synced >= s.own_keys,
            _ => {}
        }
    }
}
delegate_noop!(Wl: ExtIdleNotifierV1);
delegate_noop!(Wl: ignore WlSeat);
delegate_noop!(Wl: ZwpInputMethodManagerV2);
delegate_noop!(Wl: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Wl: ZwpVirtualKeyboardV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letting_go_of_any_held_modifier_counts() {
        let mut h = Hold::default();
        assert!(!h.let_go(64), "Super is down");
        assert!(!h.let_go(64 | 1), "Shift joined");
        assert!(!h.let_go(64 | 2), "Caps Lock says nothing");
        assert!(h.let_go(1), "Super went up");
        assert!(Hold::default().let_go(0), "a quick tap: all up already");
    }

    #[test]
    fn keys_mean_what_the_layout_says() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let german = xkb::Keymap::new_from_names(&context, "", "", "de", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS);
        let mut k = Keys::new(german.unwrap(), &context);
        assert_eq!(k.said(21), Said::Text("z".into()), "where Y is in the US");
        assert_eq!(k.said(42), Said::Nothing, "Shift");
        assert_eq!(k.said(14), Said::Backspace);
        assert_eq!(k.said(28), Said::Enter);
        assert_eq!(k.said(105), Said::Other, "an arrow");
        k.state.update_mask(4, 0, 0, 0, 0, 0);
        assert_eq!(k.said(46), Said::Other, "Ctrl+C");
        assert_eq!(k.find('Z', 0), Some((21, true)));
        assert_eq!(k.find('漢', 0), None);
    }

    #[test]
    fn no_control_character_is_typeable() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let us = xkb::Keymap::new_from_names(&context, "", "", "us", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS).unwrap();
        let all = typeable(&us, 0);
        assert!(all.contains(&'a') && all.contains(&'A') && all.contains(&'!'));
        assert!(!all.iter().any(|c| c.is_control()));
    }

    #[test]
    fn long_texts_are_cut_between_letters() {
        assert_eq!(pieces("abcde", 2), ["ab", "cd", "e"]);
        assert_eq!(pieces("aüü", 4), ["aü", "ü"]);
        assert_eq!(pieces("", 4), [""], "the deletion before it still takes effect");
    }

    #[test]
    fn each_modifier_key_holds_its_own() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let us = xkb::Keymap::new_from_names(&context, "", "", "us", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS).unwrap();
        let k = Keys::new(us, &context);
        assert_eq!([42, 29, 56, 125, 30].map(|c| k.mask(c)), [1, 4, 8, 64, 0]);
    }
}
