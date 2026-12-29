//! The snippets: what they are, how they are kept, and what they turn into. No GUI.

pub mod check;
pub mod date;
pub mod render;
pub mod search;
pub mod store;
pub mod transfer;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use date::{DateFormat, Dated, Dates, Shift, Unit};

/// Fields a newer version wrote; they are written back as they were read.
pub type Rest = BTreeMap<String, Value>;

/// A part of a snippet's text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Piece {
    Text(String),
    Date(Dated),
    Time,
    Clipboard,
    Cursor,
    /// The text of another snippet, by its number.
    Snippet(u32),
    /// A word or a text asked for when the snippet goes in.
    Blank(Blank),
    /// One of some words, asked for when the text goes in. The first is chosen in advance.
    Choice {
        name: String,
        of: Vec<String>,
    },
    /// Something a newer version knows. It is kept, and puts nothing in.
    #[serde(untagged)]
    Other(Value),
}

/// What a blank is called, what it is filled in with in advance, and whether it takes several lines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredBlank", into = "StoredBlank")]
pub struct Blank {
    pub name: String,
    pub default: String,
    pub lines: bool,
}

impl From<&str> for Blank {
    fn from(name: &str) -> Blank {
        Blank {
            name: name.to_string(),
            ..Blank::default()
        }
    }
}

/// A blank with nothing but its name is kept as the name alone.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredBlank {
    Name(String),
    Full(FullBlank),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FullBlank {
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    default: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    lines: bool,
}

impl From<StoredBlank> for Blank {
    fn from(s: StoredBlank) -> Blank {
        match s {
            StoredBlank::Name(name) => Blank {
                name,
                ..Blank::default()
            },
            StoredBlank::Full(FullBlank {
                name,
                default,
                lines,
            }) => Blank {
                name,
                default,
                lines,
            },
        }
    }
}

impl From<Blank> for StoredBlank {
    fn from(b: Blank) -> StoredBlank {
        let Blank {
            name,
            default,
            lines,
        } = b;
        if default.is_empty() && !lines {
            StoredBlank::Name(name)
        } else {
            StoredBlank::Full(FullBlank {
                name,
                default,
                lines,
            })
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub abbreviation: String,
    #[serde(default)]
    pub text: Vec<Piece>,
    #[serde(default)]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    #[serde(flatten)]
    pub rest: Rest,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: u32,
    pub name: String,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Everything the user made. The newest snippet is first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(flatten)]
    pub rest: Rest,
    /// The highest numbers deleted since the program started. A number is never given out twice, so what was deleted
    /// can always be put back.
    #[serde(skip)]
    gone_snippet: u32,
    #[serde(skip)]
    gone_group: u32,
}

/// Something to ask before a snippet's text can be made.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// The words to choose from. Empty: a blank, written by hand.
    pub of: Vec<String>,
    /// What a blank holds in advance.
    pub default: String,
    /// Whether a blank takes several lines.
    pub lines: bool,
}

impl Field {
    /// The answer before anything was written or chosen.
    pub fn initial(&self) -> &str {
        self.of.first().unwrap_or(&self.default)
    }
}

/// What a new snippet's abbreviation starts as.
pub const PREFIX: &str = ";";

impl Snippet {
    pub fn is_empty_text(&self) -> bool {
        self.text
            .iter()
            .all(|p| matches!(p, Piece::Other(_)) || matches!(p, Piece::Text(t) if t.is_empty()))
    }

    /// Nothing was put into it yet.
    pub fn is_untouched(&self) -> bool {
        self.name.is_empty()
            && self.is_empty_text()
            && matches!(self.abbreviation.as_str(), "" | PREFIX)
    }
}

impl Library {
    pub fn get(&self, id: u32) -> Option<&Snippet> {
        self.snippets.iter().find(|s| s.id == id)
    }

    /// What a snippet is made of, with the snippets in it written out in their places. Their places for the cursor
    /// don't count, a deleted one gives nothing, and one that is already being written out is left out.
    pub fn pieces<'a>(&'a self, snippet: &'a Snippet) -> Vec<&'a Piece> {
        let mut out = Vec::new();
        self.write_out(snippet, &mut vec![snippet.id], &mut out);
        out
    }

    fn write_out<'a>(&'a self, s: &'a Snippet, within: &mut Vec<u32>, out: &mut Vec<&'a Piece>) {
        for piece in &s.text {
            match piece {
                Piece::Snippet(id) => {
                    if !within.contains(id)
                        && let Some(inner) = self.get(*id)
                    {
                        within.push(*id);
                        self.write_out(inner, within, out);
                        within.pop();
                    }
                }
                Piece::Cursor if within.len() > 1 => {}
                _ => out.push(piece),
            }
        }
    }

    /// Whether `id` is `of`, or is in its text, also through others.
    pub fn holds(&self, of: u32, id: u32) -> bool {
        let mut seen = Vec::new();
        let mut next = vec![of];
        while let Some(at) = next.pop() {
            if at == id {
                return true;
            }
            if seen.contains(&at) {
                continue;
            }
            seen.push(at);
            let text = self.get(at).map(|s| &s.text[..]).unwrap_or_default();
            next.extend(text.iter().filter_map(|p| match p {
                Piece::Snippet(inner) => Some(*inner),
                _ => None,
            }));
        }
        false
    }

    /// Whether a snippet in its text, also through others, was deleted.
    pub fn holds_deleted(&self, id: u32) -> bool {
        let mut seen = Vec::new();
        let mut next = vec![id];
        while let Some(at) = next.pop() {
            if seen.contains(&at) {
                continue;
            }
            seen.push(at);
            let Some(s) = self.get(at) else {
                return true;
            };
            next.extend(s.text.iter().filter_map(|p| match p {
                Piece::Snippet(inner) => Some(*inner),
                _ => None,
            }));
        }
        false
    }

    /// What has to be asked before the text can be made: in the order of appearance, each name once. A name used
    /// more than once has the first default given, and several lines if one of its blanks does.
    pub fn fields(&self, snippet: &Snippet) -> Vec<Field> {
        let mut out: Vec<Field> = Vec::new();
        for piece in self.pieces(snippet) {
            let (name, of, default, lines) = match piece {
                Piece::Blank(b) => (&b.name, &[][..], b.default.as_str(), b.lines),
                Piece::Choice { name, of } => (name, &of[..], "", false),
                _ => continue,
            };
            let at = out.iter().position(|f| f.name == *name).unwrap_or_else(|| {
                out.push(Field {
                    name: name.clone(),
                    of: of.to_vec(),
                    default: String::new(),
                    lines: false,
                });
                out.len() - 1
            });
            let field = &mut out[at];
            if field.default.is_empty() {
                field.default = default.to_string();
            }
            // A choice stays a row of words.
            field.lines |= lines && field.of.is_empty();
        }
        out
    }

    /// Whether it would put in nothing.
    pub fn puts_nothing(&self, snippet: &Snippet) -> bool {
        self.pieces(snippet)
            .iter()
            .all(|p| matches!(p, Piece::Other(_)) || matches!(p, Piece::Text(t) if t.is_empty()))
    }

    /// The text, when it is the same every time.
    pub fn fixed_text(&self, snippet: &Snippet) -> Option<String> {
        self.pieces(snippet)
            .iter()
            .map(|p| match p {
                Piece::Text(t) => Some(t.as_str()),
                Piece::Other(_) => Some(""),
                _ => None,
            })
            .collect()
    }

    pub fn uses_clipboard(&self, snippet: &Snippet) -> bool {
        self.pieces(snippet).contains(&&Piece::Clipboard)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Snippet> {
        self.snippets.iter_mut().find(|s| s.id == id)
    }

    pub fn group(&self, id: u32) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Adds an empty snippet that is on, at the top.
    pub fn add(&mut self, group: Option<u32>) -> u32 {
        let highest = self.snippets.iter().map(|s| s.id).max().unwrap_or(0);
        let id = highest.max(self.gone_snippet) + 1;
        let snippet = Snippet {
            id,
            abbreviation: PREFIX.into(),
            on: true,
            group,
            ..Snippet::default()
        };
        self.snippets.insert(0, snippet);
        id
    }

    /// Takes the snippet out, and says where it was.
    pub fn remove(&mut self, id: u32) -> Option<(usize, Snippet)> {
        let at = self.snippets.iter().position(|s| s.id == id)?;
        self.gone_snippet = self.gone_snippet.max(id);
        Some((at, self.snippets.remove(at)))
    }

    pub fn put_back(&mut self, at: usize, snippet: Snippet) {
        if self.get(snippet.id).is_none() {
            self.snippets.insert(at.min(self.snippets.len()), snippet);
        }
    }

    pub fn add_group(&mut self, name: &str) -> u32 {
        let highest = self.groups.iter().map(|g| g.id).max();
        // A snippet may still name a group that is gone.
        let named = self.snippets.iter().filter_map(|s| s.group).max();
        let id = highest.max(named).unwrap_or(0).max(self.gone_group) + 1;
        self.groups.push(Group {
            id,
            name: name.to_string(),
            ..Group::default()
        });
        id
    }

    /// Deletes the group; its snippets stay, without a group. Returns what `restore_group` needs.
    pub fn remove_group(&mut self, id: u32) -> Option<(usize, Group, Vec<u32>)> {
        let at = self.groups.iter().position(|g| g.id == id)?;
        let group = self.groups.remove(at);
        self.gone_group = self.gone_group.max(id);
        let mut members = Vec::new();
        for s in self.snippets.iter_mut().filter(|s| s.group == Some(id)) {
            s.group = None;
            members.push(s.id);
        }
        Some((at, group, members))
    }

    pub fn restore_group(&mut self, at: usize, group: Group, members: &[u32]) {
        let id = group.id;
        if self.group(id).is_none() {
            self.groups.insert(at.min(self.groups.len()), group);
        }
        for s in self.snippets.iter_mut().filter(|s| members.contains(&s.id)) {
            s.group = Some(id);
        }
    }

    pub fn count(&self, group: Option<u32>) -> usize {
        self.snippets
            .iter()
            .filter(|s| group.is_none() || s.group == group)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_snippet_is_on_top_and_gets_an_id_nobody_has() {
        let mut l = Library::default();
        let a = l.add(None);
        let b = l.add(None);
        assert_eq!(l.snippets[0].id, b);
        assert_ne!(a, b);
        l.remove(a);
        assert!(l.add(None) > b);
        // The newest, deleted: what is made next leaves room for it to come back.
        let newest = l.add(None);
        let (at, deleted) = l.remove(newest).unwrap();
        assert!(l.add(None) > newest);
        l.put_back(at, deleted);
        assert!(l.get(newest).is_some());
        let g = l.add_group("Work");
        l.remove_group(g);
        assert!(l.add_group("Home") > g);
    }

    #[test]
    fn a_deleted_group_keeps_its_snippets_and_undo_brings_it_back() {
        let mut l = Library::default();
        let g = l.add_group("Work");
        let other = l.add_group("Home");
        let s = l.add(Some(g));
        let (at, group, members) = l.remove_group(g).unwrap();
        assert_eq!(l.get(s).unwrap().group, None);
        l.restore_group(at, group, &members);
        assert_eq!(l.get(s).unwrap().group, Some(g));
        assert_eq!(
            l.groups.iter().map(|g| g.id).collect::<Vec<_>>(),
            [g, other]
        );
    }

    #[test]
    fn a_deleted_snippet_comes_back_to_its_place() {
        let mut l = Library::default();
        let (a, b, c) = (l.add(None), l.add(None), l.add(None));
        let (at, s) = l.remove(b).unwrap();
        l.put_back(at, s);
        assert_eq!(
            l.snippets.iter().map(|s| s.id).collect::<Vec<_>>(),
            [c, b, a]
        );
    }
}
