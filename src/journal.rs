//! What can be taken back and made again, newest last: changes to the snippets and groups, in the order they were made.

use std::time::Instant;

use cosmic::iced::widget::text_editor::Cursor;
use shorthand_core::transfer::{self, Added, Taken};
use shorthand_core::{Group, Library, Piece, Snippet};

use crate::editor::TYPING_PAUSE;

const STEPS_MOST: usize = 200;

/// What to do to take one change back.
#[derive(Clone, Debug)]
pub enum Change {
    Text {
        id: u32,
        pieces: Vec<Piece>,
        cursor: Cursor,
    },
    Name {
        id: u32,
        name: String,
    },
    Abbreviation {
        id: u32,
        abbreviation: String,
    },
    Group {
        id: u32,
        group: Option<u32>,
    },
    On {
        id: u32,
        on: bool,
    },
    /// Puts a deleted snippet back.
    Restore {
        at: usize,
        snippet: Box<Snippet>,
    },
    Remove {
        id: u32,
    },
    /// Puts a deleted group back.
    RestoreGroup {
        at: usize,
        group: Group,
        members: Vec<u32>,
    },
    RemoveGroup {
        id: u32,
    },
    /// Takes out what an import added.
    TakeOut(Added),
    /// Puts it in again.
    PutIn(Box<Taken>),
}

impl Change {
    /// The snippet it is about.
    pub fn snippet(&self) -> Option<u32> {
        match self {
            Change::Text { id, .. }
            | Change::Name { id, .. }
            | Change::Abbreviation { id, .. }
            | Change::Group { id, .. }
            | Change::On { id, .. }
            | Change::Remove { id } => Some(*id),
            Change::Restore { snippet, .. } => Some(snippet.id),
            Change::RestoreGroup { .. }
            | Change::RemoveGroup { .. }
            | Change::TakeOut(_)
            | Change::PutIn(_) => None,
        }
    }

    /// Makes the change, and says what takes it back. None: what it is about is gone.
    /// `cursor` is where the text's cursor is now.
    pub fn apply(self, lib: &mut Library, cursor: Cursor) -> Option<Change> {
        use std::mem::replace;
        Some(match self {
            Change::Text {
                id,
                pieces,
                cursor: _,
            } => Change::Text {
                id,
                pieces: replace(&mut lib.get_mut(id)?.text, pieces),
                cursor,
            },
            Change::Name { id, name } => Change::Name {
                id,
                name: replace(&mut lib.get_mut(id)?.name, name),
            },
            Change::Abbreviation { id, abbreviation } => Change::Abbreviation {
                id,
                abbreviation: replace(&mut lib.get_mut(id)?.abbreviation, abbreviation),
            },
            Change::Group { id, group } => {
                let group = group.filter(|g| lib.group(*g).is_some());
                Change::Group {
                    id,
                    group: replace(&mut lib.get_mut(id)?.group, group),
                }
            }
            Change::On { id, on } => Change::On {
                id,
                on: replace(&mut lib.get_mut(id)?.on, on),
            },
            Change::Restore { at, snippet } => {
                let id = snippet.id;
                lib.put_back(at, *snippet);
                Change::Remove { id }
            }
            Change::Remove { id } => {
                let (at, snippet) = lib.remove(id)?;
                Change::Restore {
                    at,
                    snippet: Box::new(snippet),
                }
            }
            Change::RestoreGroup { at, group, members } => {
                let id = group.id;
                lib.restore_group(at, group, &members);
                Change::RemoveGroup { id }
            }
            Change::RemoveGroup { id } => {
                let (at, group, members) = lib.remove_group(id)?;
                Change::RestoreGroup { at, group, members }
            }
            Change::TakeOut(added) => Change::PutIn(Box::new(transfer::take_out(lib, &added))),
            Change::PutIn(taken) => Change::TakeOut(transfer::put_in(lib, *taken)),
        })
    }
}

/// The field whose typing is still one step.
type Typed = (std::mem::Discriminant<Change>, Option<u32>);

#[derive(Default)]
pub struct Journal {
    undo: Vec<(u64, Change)>,
    redo: Vec<Change>,
    typing: Option<(Typed, Instant)>,
    serial: u64,
}

impl Journal {
    /// Notes a change just made, by what takes it back. Returns its number.
    pub fn note(&mut self, back: Change) -> u64 {
        self.redo.clear();
        self.typing = None;
        self.push(back)
    }

    /// The same for typing: changes to one field close together are one step, which goes back to before the first.
    pub fn note_typed(&mut self, back: Change, now: Instant) {
        let key = (std::mem::discriminant(&back), back.snippet());
        let goes_on = self
            .typing
            .is_some_and(|(k, at)| k == key && now.duration_since(at) <= TYPING_PAUSE);
        self.redo.clear();
        if !goes_on {
            self.push(back);
        }
        self.typing = Some((key, now));
    }

    /// The next change is a step of its own.
    pub fn end_step(&mut self) {
        self.typing = None;
    }

    fn push(&mut self, back: Change) -> u64 {
        self.serial += 1;
        self.undo.push((self.serial, back));
        if self.undo.len() > STEPS_MOST {
            self.undo.remove(0);
        }
        self.serial
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The newest step to take back, and its number.
    pub fn pop_undo(&mut self) -> Option<(u64, Change)> {
        self.typing = None;
        self.undo.pop()
    }

    /// The step with this number, wherever it is.
    pub fn take(&mut self, serial: u64) -> Option<(u64, Change)> {
        self.typing = None;
        let at = self.undo.iter().position(|(n, _)| *n == serial)?;
        Some(self.undo.remove(at))
    }

    pub fn pop_redo(&mut self) -> Option<Change> {
        self.typing = None;
        self.redo.pop()
    }

    /// Keeps what makes a step again that was just taken back.
    pub fn taken_back(&mut self, again: Change) {
        self.redo.push(again);
    }

    /// Keeps what takes back a step that was just made again.
    pub fn made_again(&mut self, back: Change) {
        self.push(back);
    }

    /// Drops the steps about a snippet that is gone for good.
    pub fn forget(&mut self, id: u32) {
        self.typing = None;
        self.undo.retain(|(_, c)| c.snippet() != Some(id));
        self.redo.retain(|c| c.snippet() != Some(id));
    }
}
