//! The text of the open snippet. A marker is one letter to the keyboard and the pointer: the cursor steps over it,
//! and one press deletes it.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use cosmic::Renderer;
use cosmic::iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};
use shorthand_core::render::{one_line, plain};
use shorthand_core::{Blank, Dates, Library, Piece, Shift, Snippet, Unit};

use crate::fl;
use crate::tokens;

/// Edits closer together than this are undone in one step.
pub const TYPING_PAUSE: Duration = Duration::from_millis(600);

/// The text and the cursor as they were before a change, and where its undo step begins and ends.
pub struct Changed {
    pub before: Vec<Piece>,
    pub cursor: Cursor,
    /// It does not join the step before it.
    pub first: bool,
    /// The next change does not join it.
    pub last: bool,
}

pub struct Editor {
    pub content: Content<Renderer>,
    /// The snippet whose text this is.
    pub of: Option<u32>,
}

/// The longest a chip's words are.
const CHIP_MOST: usize = 30;

fn short(words: &str) -> String {
    match words.char_indices().nth(CHIP_MOST) {
        Some((at, _)) => format!("{}…", words[..at].trim_end()),
        None => words.to_string(),
    }
}

/// What a snippet is called where it has to be named: its name, the beginning of its text, or its abbreviation.
pub fn title(library: &Library, s: &Snippet, dates: &Dates) -> String {
    let name = s.name.trim();
    if !name.is_empty() {
        return name.to_string();
    }
    let text = plain(&one_line(library, s, dates));
    if !text.is_empty() {
        text
    } else if !s.abbreviation.is_empty() {
        s.abbreviation.clone()
    } else {
        fl!("new-snippet")
    }
}

/// The words on a piece's chip.
pub fn label(piece: &Piece, library: &Library, dates: &Dates) -> String {
    match piece {
        Piece::Date(d) => match d.shift {
            None => fl!("chip-date"),
            Some(Shift { add, unit }) => {
                let count = i64::from(add.unsigned_abs());
                let span = match unit {
                    Unit::Days => fl!("span-days", count = count),
                    Unit::Weeks => fl!("span-weeks", count = count),
                    Unit::Months => fl!("span-months", count = count),
                };
                if add < 0 {
                    fl!("chip-date-earlier", span = span)
                } else {
                    fl!("chip-date-later", span = span)
                }
            }
        },
        Piece::Time => fl!("chip-time"),
        Piece::Clipboard => fl!("chip-clipboard"),
        Piece::Cursor => fl!("chip-cursor"),
        Piece::Snippet(id) => library
            .get(*id)
            .map_or_else(|| fl!("chip-deleted"), |s| short(&title(library, s, dates))),
        Piece::Blank(Blank { name, .. }) | Piece::Choice { name, .. } => short(name),
        Piece::Text(_) | Piece::Other(_) => String::new(),
    }
}

impl Editor {
    /// With the cursor at the end of the text.
    pub fn new(pieces: &[Piece], label: impl Fn(&Piece) -> String) -> Editor {
        let mut content = Content::with_text(&tokens::encode(pieces, label));
        content.perform(Action::Move(Motion::DocumentEnd));
        Editor { content, of: None }
    }

    /// Makes `change`, and says what was there if it changed anything.
    fn noted(&mut self, change: impl FnOnce(&mut Editor)) -> Option<Changed> {
        let before = self.pieces();
        let cursor = self.content.cursor();
        change(self);
        (self.pieces() != before).then_some(Changed {
            before,
            cursor,
            first: false,
            last: false,
        })
    }

    pub fn pieces(&self) -> Vec<Piece> {
        tokens::decode(&self.content.text())
    }

    /// Puts a marker at the cursor. A text has one place for the cursor, so a new one moves it.
    pub fn insert(&mut self, piece: &Piece, label: &str) -> Option<Changed> {
        let changed = self.noted(|e| e.put(piece, label))?;
        Some(Changed {
            first: true,
            last: true,
            ..changed
        })
    }

    /// The piece the marker at these columns of a line stands for.
    pub fn chip(&self, line: usize, at: Range<usize>) -> Option<Piece> {
        match &tokens::decode(self.line(line).get(at)?)[..] {
            [Piece::Text(_)] => None,
            [piece] => Some(piece.clone()),
            _ => None,
        }
    }

    /// The line and columns of the changeable marker that is selected alone, or that the cursor is beside.
    pub fn chip_at_cursor(&self) -> Option<(usize, Range<usize>)> {
        let cursor = self.content.cursor();
        let at = cursor.position;
        let line = self.line(at.line);
        let mut chips = tokens::spans(&line)
            .into_iter()
            .filter(|(_, kind)| kind.opens())
            .map(|(r, _)| r);
        let found = match cursor.selection {
            Some(anchor) if anchor.line == at.line => {
                let (a, b) = (anchor.column, at.column);
                chips.find(|r| *r == (a.min(b)..a.max(b)))
            }
            Some(_) => None,
            None => {
                let chips: Vec<_> = chips.collect();
                let before = chips.iter().find(|r| r.end == at.column);
                before
                    .or_else(|| chips.iter().find(|r| r.start == at.column))
                    .cloned()
            }
        };
        found.map(|r| (at.line, r))
    }

    /// Puts another piece in the place of `was`, and the cursor behind it. Nothing happens if `was` is not there.
    pub fn replace(
        &mut self,
        line: usize,
        at: Range<usize>,
        was: &Piece,
        piece: &Piece,
        label: &str,
    ) -> Option<Changed> {
        if self.chip(line, at.clone()).as_ref() != Some(was) {
            return None;
        }
        let changed = self.noted(|e| {
            e.select(line, at.start, at.end);
            let marker = tokens::marker(piece, label);
            e.content
                .perform(Action::Edit(Edit::Paste(Arc::new(marker))));
        });
        changed.map(|c| Changed {
            first: true,
            last: true,
            ..c
        })
    }

    fn put(&mut self, piece: &Piece, label: &str) {
        if *piece == Piece::Cursor {
            let mut pieces = self.pieces();
            if pieces.contains(&Piece::Cursor) {
                let marker = tokens::marker(piece, "");
                self.remove_cursor(&marker);
                pieces.clear();
            }
        }
        let marker = tokens::marker(piece, label);
        self.content
            .perform(Action::Edit(Edit::Paste(Arc::new(marker))));
    }

    /// Deletes the cursor marker, and leaves the text's cursor where it is.
    fn remove_cursor(&mut self, empty: &str) {
        let wanted = tokens::decode(empty);
        let back = self.content.cursor();
        let lines: Vec<String> = self.content.lines().map(|l| l.text.into_owned()).collect();
        for (n, line) in lines.iter().enumerate() {
            let Some((range, _)) = tokens::spans(line)
                .into_iter()
                .find(|(r, _)| tokens::decode(&line[r.clone()]) == wanted)
            else {
                continue;
            };
            self.select(n, range.start, range.end);
            self.content.perform(Action::Edit(Edit::Delete));
            let mut position = back.position;
            if position.line == n && position.column >= range.end {
                position.column -= range.len();
            }
            self.content.move_to(Cursor {
                position,
                selection: None,
            });
            return;
        }
    }

    fn select(&mut self, line: usize, from: usize, to: usize) {
        self.content.move_to(Cursor {
            position: Position { line, column: to },
            selection: Some(Position { line, column: from }),
        });
    }

    fn line(&self, n: usize) -> String {
        self.content
            .line(n)
            .map(|l| l.text.into_owned())
            .unwrap_or_default()
    }

    pub fn perform(&mut self, action: Action) -> Option<Changed> {
        if let Action::Edit(edit) = &action {
            // Replacing a selection or pasting is a step of its own.
            let pasted = matches!(edit, Edit::Paste(_));
            let first = pasted || self.content.cursor().selection.is_some();
            let changed = self.noted(|e| e.apply(action))?;
            Some(Changed {
                first,
                last: pasted,
                ..changed
            })
        } else {
            self.apply(action);
            None
        }
    }

    fn apply(&mut self, action: Action) {
        let cursor = self.content.cursor();
        if cursor.selection.is_none()
            && let Action::Edit(edit @ (Edit::Backspace | Edit::Delete)) = &action
        {
            let at = cursor.position;
            let line = self.line(at.line);
            if let Some(range) = tokens::beside(&line, at.column, *edit == Edit::Backspace) {
                self.select(at.line, range.start, range.end);
                self.content.perform(Action::Edit(Edit::Delete));
                return;
            }
        }
        // A double-click on a marker selects the whole of it. The click before put the cursor at one of its ends.
        if matches!(action, Action::SelectWord) {
            let at = cursor.position;
            let line = self.line(at.line);
            let marker = tokens::beside(&line, at.column, true)
                .or_else(|| tokens::beside(&line, at.column, false));
            if let Some(range) = marker {
                self.select(at.line, range.start, range.end);
                return;
            }
        }
        let forward = !matches!(
            action,
            Action::Move(Motion::Left | Motion::WordLeft | Motion::Home)
                | Action::Select(Motion::Left | Motion::WordLeft | Motion::Home)
        );
        let moves = !matches!(action, Action::Edit(_) | Action::Scroll { .. });
        self.content.perform(action);
        if moves {
            self.leave_markers(forward);
        }
    }

    /// Moves the cursor out of a marker, and widens a selection to whole markers.
    fn leave_markers(&mut self, forward: bool) {
        let cursor = self.content.cursor();
        let later = |a: Position, b: Position| (a.line, a.column) > (b.line, b.column);
        let out = |me: &Editor, p: Position, forward: bool| Position {
            line: p.line,
            column: tokens::outside(&me.line(p.line), p.column, forward),
        };
        let forward_of_position = cursor
            .selection
            .map_or(forward, |s| later(cursor.position, s));
        let fixed = Cursor {
            position: out(self, cursor.position, forward_of_position),
            selection: cursor.selection.map(|s| out(self, s, !forward_of_position)),
        };
        if fixed != cursor {
            self.content.move_to(fixed);
        }
    }

    /// How far below the top of the text the line with the cursor ends, in a box this wide.
    pub fn height_to_cursor(&self, width: f32) -> f32 {
        let at = self.content.cursor().position;
        let mut before = String::new();
        for n in 0..at.line {
            before.push_str(&self.line(n));
            before.push('\n');
        }
        let line = self.line(at.line);
        // To the end of the word the cursor is in, which may have wrapped as a whole.
        let end = line[at.column.min(line.len())..]
            .find(' ')
            .map_or(line.len(), |n| at.column + n);
        before.push_str(&line[..end]);
        crate::chips::height(&before, width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_one_marker_of_several_leaves_the_rest() {
        let blank = |name: &str| {
            Piece::Blank(Blank {
                name: name.into(),
                ..Blank::default()
            })
        };
        let text = |t: &str| Piece::Text(t.into());
        let pieces = [
            blank("A"),
            text(" and "),
            blank("A"),
            text(" or "),
            Piece::Time,
        ];
        let mut editor = Editor::new(&pieces, |_| "x".into());
        let line = editor.line(0);
        let second = tokens::spans(&line)[1].0.clone();

        let changed = editor.replace(0, second.clone(), &blank("A"), &blank("Longer"), "Longer");

        assert!(changed.is_some());
        let mut wanted = pieces.to_vec();
        wanted[2] = blank("Longer");
        assert_eq!(editor.pieces(), wanted);
        let behind = second.start + tokens::marker(&blank("Longer"), "Longer").len();
        assert_eq!(editor.content.cursor().position.column, behind);
    }
}
