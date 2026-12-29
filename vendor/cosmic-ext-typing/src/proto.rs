//! What goes over the socket. Each line is one JSON object. A connection stays open as long as the app wants something:
//! when it closes, its live text is cleared, its hold ends and its snippets are off.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Requests and events are only ever added. This number goes up if one has to change.
pub const PROTOCOL: u32 = 1;

/// A request with a number of the app's choice. The answer has the same one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub n: u64,
    #[serde(flatten)]
    pub ask: Ask,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Ask {
    /// Comes first. `copy`: the number of the service the app has with it.
    Hello { protocol: u32, copy: u32 },
    /// From now on `Field` and `Blocked` events come whenever something changes.
    Watch,
    /// Puts text into the focused field. `window`: only if this window (from `Field`) still has the focus.
    /// `back`: how often to press Left afterward, to bring the cursor to its place. `careful`: line breaks become
    /// spaces where one may run a command, as with snippets.
    Insert {
        text: String,
        #[serde(default)]
        window: Option<u32>,
        #[serde(default)]
        back: u32,
        #[serde(default)]
        careful: bool,
    },
    /// The same by key presses, for a program that `takes_keys`. Line breaks become spaces.
    Type {
        text: String,
        #[serde(default)]
        window: Option<u32>,
        #[serde(default)]
        back: u32,
    },
    /// Text that is not final, at the cursor. An empty one clears it.
    Live {
        text: String,
        #[serde(default)]
        window: Option<u32>,
    },
    /// The shortcut that started this is down. `LetGo` comes when one of its modifiers goes up.
    Hold { on: bool },
    /// No snippet expands meanwhile.
    Quiet { on: bool },
    /// All snippets of this app that are on.
    Snippets { list: Vec<Snippet> },
    /// The answer to `Wanted`. No text: the abbreviation stays as it is.
    Text {
        request: u64,
        text: Option<String>,
        /// How often to press Left afterward, to bring the cursor to its place.
        #[serde(default)]
        back: u32,
    },
    /// A newer copy wants to take over. The service ends at the next quiet moment.
    Retire,
    /// On: the service stops being the input method, so that the app can be it. What is under way ends first. It
    /// comes back with `on: false`, when this connection closes, or after two minutes. Snippets and holds rest
    /// meanwhile, and texts are answered with `Blocked`.
    Lend { on: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: u32,
    pub abbreviation: String,
    /// None: the app is asked for it each time, with `Wanted`.
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub back: u32,
    #[serde(default)]
    pub when: When,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    /// With its last letter.
    #[default]
    AtOnce,
    /// With the space, the punctuation or the Enter after it.
    AfterWord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Done,
    /// There is no text field, or for `Type` no program that takes keys.
    NoField,
    OtherWindow,
    /// A password field.
    Secret,
    /// The field went away while the text was on its way, or the program cannot read all of its characters as keys.
    NotDelivered,
    /// The user still holds the keys of a shortcut.
    Held,
    /// Another program is the input method.
    Blocked,
    /// This service does not know the request, or speaks another protocol.
    Unknown,
}

/// What is in front of the cursor. The letter itself is nobody's business: one after the other, they are what the user
/// types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Before {
    /// The field does not say, or it is a password field.
    #[default]
    Unknown,
    /// The cursor is at the start.
    Start,
    Space,
    /// An opening bracket or a quotation mark. No space belongs after it.
    Opening,
    Text,
}

impl Before {
    pub fn of(text: &str) -> Before {
        match text.chars().next_back() {
            None => Before::Start,
            Some(c) if c.is_whitespace() => Before::Space,
            Some(c) if "([{“‘\"'".contains(c) => Before::Opening,
            Some(_) => Before::Text,
        }
    }
}

/// The focused text field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldState {
    /// The service's own number for the window with the focus. 0: none is known.
    pub window: u32,
    pub app: String,
    pub active: bool,
    pub secret: bool,
    /// The field says what is in it.
    pub reports_text: bool,
    pub before: Before,
    pub terminal: bool,
    /// There is no field, but the program takes text as key presses: a terminal or a code editor.
    #[serde(default)]
    pub takes_keys: bool,
    /// The user typed, moved the cursor or changed the field since the last text from an app.
    pub touched: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Line {
    Hello {
        protocol: u32,
        copy: u32,
    },
    Answer {
        n: u64,
        outcome: Outcome,
    },
    Field(FieldState),
    /// Another program is the input method, or no longer.
    Blocked {
        on: bool,
    },
    LetGo,
    /// An abbreviation was typed whose text the app makes. Answer with `Ask::Text` within a second.
    /// An empty text takes the abbreviation away and leaves out what was typed after it. The app can then ask the
    /// user something, and put its text and the `ending` in with `Ask::Insert`.
    Wanted {
        request: u64,
        id: u32,
        app: String,
        terminal: bool,
        /// What was typed after an abbreviation that waits for the end of the word.
        #[serde(default)]
        ending: String,
    },
    /// A snippet went in.
    Used {
        id: u32,
    },
    /// The service had to be started again too often. It does without the keyboard: snippets and holds do not work.
    KeyboardOff,
    #[serde(other)]
    Unknown,
}

/// Gives a test a service of its own.
const SOCKET: &str = "COSMIC_EXT_TYPING_SOCKET";

pub fn socket_path() -> io::Result<PathBuf> {
    if let Some(p) = std::env::var_os(SOCKET) {
        return Ok(p.into());
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    // A desktop nested in a window can share the folder. Each has its own service.
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let display = display.rsplit('/').next().unwrap_or_default();
    Ok(PathBuf::from(dir).join(format!("cosmic-ext-typing.{display}.sock")))
}

/// Makes this process the service. None: there is one. The lock is held as long as the file lives.
pub fn claim() -> io::Result<Option<(std::fs::File, UnixListener)>> {
    use std::os::unix::fs::PermissionsExt;
    let socket = socket_path()?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(socket.with_extension("lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
        Err(std::fs::TryLockError::Error(e)) => return Err(e),
    }
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    Ok(Some((lock, listener)))
}

/// The text without what no program should get: a zero ends a text early, and Escape starts a command in a terminal.
pub fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

pub fn send(mut to: &UnixStream, what: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    to.write_all(&line)
}

/// The lines that arrive on `from`, until it closes.
pub fn lines(from: UnixStream) -> impl Iterator<Item = String> {
    BufReader::new(from).lines().map_while(Result::ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_from_another_program_is_understood() {
        let r: Request = serde_json::from_str(r#"{"n":3,"do":"insert","text":"a\nb"}"#).unwrap();
        let ask = Ask::Insert {
            text: "a\nb".into(),
            window: None,
            back: 0,
            careful: false,
        };
        assert_eq!(r, Request { n: 3, ask });
        let r = r#"{"n":4,"do":"snippets","list":[{"id":7,"abbreviation":";a","text":"x"}]}"#;
        let r: Request = serde_json::from_str(r).unwrap();
        let Ask::Snippets { list } = r.ask else { panic!("{r:?}") };
        assert_eq!((list[0].id, list[0].when), (7, When::AtOnce));
    }

    #[test]
    fn control_characters_are_left_out() {
        assert_eq!(clean("a\r\nb\rc\u{0}\u{1b}[31m\td"), "a\nb\nc[31m\td");
    }

    #[test]
    fn an_event_this_version_does_not_know_is_no_error() {
        let l: Line = serde_json::from_str(r#"{"is":"something-new","x":1}"#).unwrap();
        assert_eq!(l, Line::Unknown);
    }
}
