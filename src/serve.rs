//! `serve`: the resident process without a window. It gives the typing service the snippets that are on, answers when
//! one needs today's date, the clipboard or a cursor place, and ends when no snippet is on, when abbreviations are
//! switched off, or when the desktop is gone.

use std::ops::ControlFlow;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use cosmic_ext_typing::client::Client;
use cosmic_ext_typing::proto::{Ask, Line, Snippet as Wire, When};
use notify::{RecursiveMode, Watcher};
use shorthand_core::check::{after_word, expands, letters};
use shorthand_core::render::{Answers, render};
use shorthand_core::{Dates, Library, store};

use crate::settings::Config;
use crate::{claim, clip, popup};

/// The wait after the service could not be reached, doubled each time up to the longest.
const AGAIN: Duration = Duration::from_millis(500);
const AGAIN_MOST: Duration = Duration::from_secs(30);
/// How often it is asked whether the desktop is still there.
const LOOK: Duration = Duration::from_secs(1);

enum In {
    /// The snippet file, or the setting that switches expanding.
    Changed,
    /// From the connection with this number.
    Line(u32, Line),
    Closed(u32),
}

/// What the service is told: the snippets that expand, with their text when it is the same every time.
pub fn wire(library: &Library) -> Vec<Wire> {
    library
        .snippets
        .iter()
        .filter(|s| expands(library, s))
        .filter_map(|s| {
            let abbreviation = letters(s)?;
            Some(Wire {
                id: s.id,
                abbreviation: abbreviation.to_string(),
                text: library.fixed_text(s),
                back: 0,
                when: if after_word(abbreviation) {
                    When::AfterWord
                } else {
                    When::AtOnce
                },
            })
        })
        .collect()
}

/// The same, or nothing while abbreviations are switched off.
fn offered(library: &Library) -> Vec<Wire> {
    if Config::load().expand {
        wire(library)
    } else {
        Vec::new()
    }
}

/// The text for a snippet the service asked for. The clipboard is read only for a snippet that uses it.
pub fn answer(
    library: &Library,
    id: u32,
    dates: &Dates,
    clipboard: impl FnOnce() -> Option<String>,
) -> (Option<String>, u32) {
    let Some(s) = library.get(id).filter(|s| expands(library, s)) else {
        return (None, 0);
    };
    // The form makes the text later. An empty one now takes the abbreviation away.
    if !library.fields(s).is_empty() {
        return (Some(String::new()), 0);
    }
    let copied = library.uses_clipboard(s).then(clipboard).flatten();
    let (text, back) = render(library, s, dates, copied.as_deref(), &Answers::new());
    (Some(text), back)
}

/// Puts `text` in where the focus is.
fn put(client: &Client, text: String) {
    if !text.is_empty() {
        let _ = client.ask(Ask::Insert {
            text,
            window: None,
            back: 0,
            careful: true,
        });
    }
}

pub fn run() {
    let file = crate::snippet_file();
    loop {
        // The one before may be on its way out.
        let Some(lock) = claim_within("serve", Duration::from_secs(2)) else {
            return;
        };
        let desktop = serve(&file);
        drop(lock);
        if desktop.is_break() {
            return;
        }
        // A snippet switched on while this one was ending found the lock taken.
        if store::read(&file).map_or(true, |l| offered(&l).is_empty()) {
            return;
        }
    }
}

/// Becomes the program an update put in this one's place. A program whose file is gone can't start its own popup.
/// Comes back when there was no update, or when the new one does not start.
fn renew() {
    use std::os::unix::process::CommandExt;
    let Ok(running) = std::env::current_exe() else {
        return;
    };
    let gone = running.to_string_lossy();
    let Some(program) = gone.strip_suffix(" (deleted)").map(Path::new) else {
        return;
    };
    if program.is_file() {
        cosmic_ext_log::debug!("updated", "Updated; starting again");
        let e = std::process::Command::new(program).arg("serve").exec();
        cosmic_ext_log::warning!(
            "update-not-started",
            "The updated program does not start: {:?}",
            e.kind()
        );
    }
}

pub(crate) fn claim_within(kind: &str, patience: Duration) -> Option<std::fs::File> {
    let end = Instant::now() + patience;
    loop {
        match claim(kind) {
            Some(lock) => return Some(lock),
            None if Instant::now() >= end => return None,
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn watch(file: &Path, tx: Sender<In>) -> notify::Result<notify::RecommendedWatcher> {
    let dir = file.parent().unwrap_or(Path::new("/"));
    let _ = std::fs::create_dir_all(dir);
    let name = file.file_name().map(ToOwned::to_owned);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let ours = event.is_ok_and(|e| {
            !e.kind.is_access() && e.paths.iter().any(|p| p.file_name() == name.as_deref())
        });
        if ours {
            let _ = tx.send(In::Changed);
        }
    })?;
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

/// The compositor's socket, named as Wayland's own programs find it.
fn desktop_socket() -> Option<PathBuf> {
    let display = std::env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    // An absolute name stands for itself.
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(display))
}

/// Whether the desktop this was started on still takes connections. The typing service coming and going says nothing
/// about that.
fn desktop_there() -> bool {
    desktop_socket().is_some_and(|path| UnixStream::connect(path).is_ok())
}

/// Waits, and breaks as soon as the desktop is gone.
fn pause(wait: Duration) -> ControlFlow<()> {
    let end = Instant::now() + wait;
    while desktop_there() {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return ControlFlow::Continue(());
        }
        std::thread::sleep(left.min(LOOK));
    }
    ControlFlow::Break(())
}

/// Runs until no snippet is on. Breaks when the desktop is gone.
fn serve(file: &Path) -> ControlFlow<()> {
    let (tx, rx) = mpsc::channel();
    let _watcher = match watch(file, tx.clone()) {
        Ok(w) => w,
        Err(_) => {
            cosmic_ext_log::error!(
                "watch-failed",
                "The snippet file cannot be watched, so no abbreviation expands"
            );
            return ControlFlow::Break(());
        }
    };
    let _switch = Config::expand_file().and_then(|f| watch(&f, tx.clone()).ok());
    let program = crate::typing_program();
    let mut library = store::read(file).unwrap_or_default();
    let mut again = AGAIN;
    let mut connection = 0;
    let mut missing = false;
    while !offered(&library).is_empty() {
        if !desktop_there() {
            return ControlFlow::Break(());
        }
        match Client::open(&program) {
            Ok((client, lines)) => {
                if std::mem::take(&mut missing) {
                    cosmic_ext_log::info!(
                        "typing-service-back",
                        "The typing service answers again"
                    );
                }
                again = AGAIN;
                connection += 1;
                let (to, number) = (tx.clone(), connection);
                std::thread::spawn(move || {
                    for line in lines {
                        if to.send(In::Line(number, line)).is_err() {
                            return;
                        }
                    }
                    let _ = to.send(In::Closed(number));
                });
                if talk(&client, number, file, &mut library, &rx).is_break() {
                    break;
                }
                if desktop_there() {
                    cosmic_ext_log::warning!(
                        "typing-service-lost",
                        "The typing service ended; connecting again"
                    );
                }
            }
            Err(e) => {
                if !std::mem::replace(&mut missing, true) {
                    cosmic_ext_log::warning!(
                        "typing-service-missing",
                        "No typing service, trying again: {:?}",
                        e.kind()
                    );
                }
                pause(again)?;
                again = (again * 2).min(AGAIN_MOST);
                library = store::read(file).unwrap_or(library);
            }
        }
    }
    ControlFlow::Continue(())
}

/// One connection. Breaks when there is nothing left to do, continues when the connection or the desktop is gone.
fn talk(
    client: &Client,
    number: u32,
    file: &Path,
    library: &mut Library,
    rx: &Receiver<In>,
) -> ControlFlow<()> {
    use ControlFlow::{Break, Continue};
    let mut sent = offered(library);
    if client.ask(Ask::Snippets { list: sent.clone() }).is_err() {
        return Continue(());
    }
    loop {
        let event = match rx.recv_timeout(LOOK) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) if desktop_there() => {
                renew();
                continue;
            }
            Err(RecvTimeoutError::Timeout) => return Continue(()),
            Err(RecvTimeoutError::Disconnected) => return Break(()),
        };
        match event {
            In::Changed => {
                // A file that cannot be read now leaves the snippets as they are.
                if let Ok(new) = store::read(file) {
                    *library = new;
                }
                let list = offered(library);
                if list != sent {
                    if client.ask(Ask::Snippets { list: list.clone() }).is_err() {
                        return Continue(());
                    }
                    sent = list;
                }
                if sent.is_empty() {
                    return Break(());
                }
            }
            In::Line(
                n,
                Line::Wanted {
                    request,
                    id,
                    ending,
                    ..
                },
            ) if n == number => {
                let (text, back) = answer(library, id, &Dates::now(), clip::read);
                // An empty text takes the abbreviation away and leaves out what ended its word.
                let empty = text.as_deref() == Some("");
                let _ = client.ask(Ask::Text {
                    request,
                    text,
                    back,
                });
                if empty {
                    let asks = library
                        .get(id)
                        .is_some_and(|s| !library.fields(s).is_empty());
                    if !asks {
                        put(client, ending);
                    } else if !crate::start(&[popup::FILL, &id.to_string(), &ending]) {
                        // The form did not open: what was typed goes back.
                        let typed = library.get(id).and_then(letters).unwrap_or_default();
                        put(client, format!("{typed}{ending}"));
                    }
                }
            }
            In::Closed(n) if n == number => return Continue(()),
            In::Line(..) | In::Closed(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shorthand_core::{DateFormat, Piece};

    fn library() -> (Library, u32, u32) {
        let mut l = Library::default();
        let plain = l.add(None);
        let marked = l.add(None);
        for (id, abbreviation, text) in [
            (plain, ";a", vec![Piece::Text("one".into())]),
            (
                marked,
                ";b",
                vec![
                    Piece::Date(DateFormat::Iso.into()),
                    Piece::Cursor,
                    Piece::Text("!".into()),
                ],
            ),
        ] {
            let s = l.get_mut(id).unwrap();
            (s.abbreviation, s.text) = (abbreviation.into(), text);
        }
        (l, plain, marked)
    }

    fn dates() -> Dates {
        Dates {
            day: "2026-12-27".parse().unwrap(),
            time: Default::default(),
            to_24: None,
            locale: "en-US".parse().unwrap(),
        }
    }

    #[test]
    fn only_text_that_never_changes_is_handed_over() {
        let (mut l, plain, marked) = library();
        let text = |l: &Library, id| wire(l).into_iter().find(|w| w.id == id).map(|w| w.text);
        assert_eq!(text(&l, plain), Some(Some("one".into())));
        assert_eq!(text(&l, marked), Some(None));
        l.get_mut(plain).unwrap().on = false;
        assert_eq!(text(&l, plain), None);
    }

    #[test]
    fn the_clipboard_is_read_only_for_a_snippet_that_uses_it() {
        let (mut l, plain, marked) = library();
        let never = || -> Option<String> { panic!("the clipboard was read") };
        assert_eq!(
            answer(&l, marked, &dates(), never),
            (Some("2026-12-27!".into()), 1)
        );
        assert_eq!(answer(&l, plain, &dates(), never), (Some("one".into()), 0));
        l.get_mut(plain).unwrap().text.push(Piece::Clipboard);
        let got = answer(&l, plain, &dates(), || Some(" two".into()));
        assert_eq!(got, (Some("one two".into()), 0));
    }

    #[test]
    fn a_snippet_switched_off_meanwhile_stays_an_abbreviation() {
        let (mut l, _, marked) = library();
        l.get_mut(marked).unwrap().on = false;
        assert_eq!(answer(&l, marked, &dates(), || None), (None, 0));
    }
}
