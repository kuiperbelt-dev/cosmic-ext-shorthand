//! Taking snippets elsewhere: what goes into a file for someone else, and adding such a file to what is there.
//!
//! The file has the form of the snippet file. Numbers mean something only within one file, so what comes in gets
//! new ones.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;

use crate::store::{self, Problem};
use crate::{Group, Library, Piece, Snippet};

/// The number a snippet in the text gets when the file does not have it. No snippet is ever given this one, so it
/// stays a deleted one.
const NOBODY: u32 = 0;

/// Whether there is anything to take elsewhere: in this group, or anywhere.
pub fn any(library: &Library, group: Option<u32>) -> bool {
    library
        .snippets
        .iter()
        .any(|s| !s.is_untouched() && (group.is_none() || s.group == group))
}

/// Everything, or a group with what its snippets hold, also through others, and the groups those are in.
pub fn export(library: &Library, group: Option<u32>) -> Library {
    let index = index(library);
    let mut next: Vec<u32> = library
        .snippets
        .iter()
        .filter(|s| !s.is_untouched() && (group.is_none() || s.group == group))
        .map(|s| s.id)
        .collect();
    let mut taken = HashSet::new();
    while let Some(id) = next.pop() {
        if let Some(s) = index.get(&id)
            && taken.insert(id)
        {
            next.extend(held(s));
        }
    }
    let mut out = Library {
        groups: library.groups.clone(),
        snippets: library
            .snippets
            .iter()
            .filter(|s| taken.contains(&s.id))
            .cloned()
            .collect(),
        rest: library.rest.clone(),
        ..Library::default()
    };
    if group.is_some() {
        out.groups
            .retain(|g| out.snippets.iter().any(|s| s.group == Some(g.id)));
    }
    out
}

/// `name` with what a file name can't have, here or on another system, replaced.
pub fn file_name(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .take(60)
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    // A leading period would hide the file.
    match safe.strip_prefix('.') {
        Some(rest) => format!("-{rest}.json"),
        None => format!("{safe}.json"),
    }
}

/// The snippets in a file someone chose. It is only read.
pub fn read(path: &Path) -> Result<Library, Problem> {
    let bytes = std::fs::read(path).map_err(|e| Problem::Io(e.kind()))?;
    let library = store::parse(&bytes)?;
    // Other programs write JSON with a version number too.
    #[derive(Deserialize)]
    struct Listed {
        #[serde(rename = "snippets")]
        _snippets: serde::de::IgnoredAny,
    }
    serde_json::from_slice::<Listed>(&bytes).map_err(|_| Problem::Damaged)?;
    Ok(library)
}

/// What an import added: the snippets in the order they stand in the list, and the groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Added {
    pub snippets: Vec<u32>,
    pub groups: Vec<u32>,
}

impl Added {
    pub fn is_empty(&self) -> bool {
        self.snippets.is_empty() && self.groups.is_empty()
    }
}

#[derive(Debug)]
pub struct Merged {
    pub added: Added,
    /// How many were there already.
    pub left_out: usize,
}

/// Adds what is in `from` to the library; nothing there is replaced. A snippet with the same name, abbreviation,
/// text and switch as one that is there is left out. A group of the same name is used.
pub fn merge(library: &mut Library, from: &Library) -> Merged {
    let coming: Vec<&Snippet> = from.snippets.iter().filter(|s| !s.is_untouched()).collect();
    let mut numbers: HashMap<u32, u32> = HashMap::new();
    let mut new: Vec<&Snippet> = Vec::new();
    {
        let theirs = index(from);
        let ours = index(library);
        let mut alikes: HashMap<(&str, &str, bool), Vec<&Snippet>> = HashMap::new();
        for s in &library.snippets {
            alikes.entry(face(s)).or_default().push(s);
        }
        for &s in &coming {
            let there = alikes
                .get(&face(s))
                .into_iter()
                .flatten()
                .find(|o| alike(&theirs, s, &ours, o, &mut HashSet::new()));
            match there {
                Some(o) => {
                    numbers.insert(s.id, o.id);
                }
                None => new.push(s),
            }
        }
    }
    let left_out = coming.len() - new.len();

    // In the order of their old numbers, so that of two with one abbreviation the same one goes on expanding.
    let mut by_age: Vec<u32> = new.iter().map(|s| s.id).collect();
    by_age.sort_unstable();
    // Above what is only named in a text too: a deleted one must not come back as a stranger.
    let mut highest = library
        .snippets
        .iter()
        .flat_map(|s| held(s).chain([s.id]))
        .max()
        .unwrap_or(0)
        .max(library.gone_snippet);
    for old in by_age {
        highest += 1;
        numbers.insert(old, highest);
    }

    let mut added = Added::default();
    let mut groups: HashMap<u32, u32> = HashMap::new();
    for g in &from.groups {
        let name = g.name.trim();
        let there = library.groups.iter().find(|o| o.name.trim() == name);
        let id = match there {
            Some(o) => o.id,
            None => {
                let used = |all: &[&Snippet]| all.iter().any(|s| s.group == Some(g.id));
                // One that only holds snippets which are left out is not wanted.
                if used(&coming) && !used(&new) {
                    continue;
                }
                let id = library.add_group(name);
                if let Some(made) = library.groups.last_mut() {
                    made.rest = g.rest.clone();
                }
                added.groups.push(id);
                id
            }
        };
        groups.insert(g.id, id);
    }

    let snippets: Vec<Snippet> = new
        .into_iter()
        .map(|s| {
            let mut s = s.clone();
            s.id = numbers[&s.id];
            s.group = s.group.and_then(|g| groups.get(&g).copied());
            for piece in &mut s.text {
                if let Piece::Snippet(id) = piece {
                    *id = numbers.get(id).copied().unwrap_or(NOBODY);
                }
            }
            s
        })
        .collect();
    added.snippets = snippets.iter().map(|s| s.id).collect();
    library.snippets.splice(0..0, snippets);
    for (key, value) in &from.rest {
        library
            .rest
            .entry(key.clone())
            .or_insert_with(|| value.clone());
    }
    Merged { added, left_out }
}

/// What an undone import took out, to put back.
#[derive(Clone, Debug)]
pub struct Taken {
    snippets: Vec<(usize, Snippet)>,
    groups: Vec<(usize, Group, Vec<u32>)>,
}

/// Takes out what an import added.
pub fn take_out(library: &mut Library, added: &Added) -> Taken {
    Taken {
        snippets: added
            .snippets
            .iter()
            .filter_map(|id| library.remove(*id))
            .collect(),
        groups: added
            .groups
            .iter()
            .filter_map(|id| library.remove_group(*id))
            .collect(),
    }
}

pub fn put_in(library: &mut Library, taken: Taken) -> Added {
    let added = Added {
        snippets: taken.snippets.iter().map(|(_, s)| s.id).collect(),
        groups: taken.groups.iter().map(|(_, g, _)| g.id).collect(),
    };
    for (at, snippet) in taken.snippets.into_iter().rev() {
        library.put_back(at, snippet);
    }
    for (at, group, members) in taken.groups.into_iter().rev() {
        library.restore_group(at, group, &members);
    }
    added
}

fn index(library: &Library) -> HashMap<u32, &Snippet> {
    library.snippets.iter().map(|s| (s.id, s)).collect()
}

/// The numbers of the snippets in its text.
fn held(s: &Snippet) -> impl Iterator<Item = u32> {
    s.text.iter().filter_map(|p| match p {
        Piece::Snippet(id) => Some(*id),
        _ => None,
    })
}

fn face(s: &Snippet) -> (&str, &str, bool) {
    (&s.name, &s.abbreviation, s.on)
}

/// Whether two snippets from two libraries are the same. Snippets in their texts are compared by what they are.
/// `seen` are the pairs already being compared.
fn alike(
    theirs: &HashMap<u32, &Snippet>,
    a: &Snippet,
    ours: &HashMap<u32, &Snippet>,
    b: &Snippet,
    seen: &mut HashSet<(u32, u32)>,
) -> bool {
    if face(a) != face(b) || a.text.len() != b.text.len() {
        return false;
    }
    if !seen.insert((a.id, b.id)) {
        return true;
    }
    a.text.iter().zip(&b.text).all(|pair| match pair {
        (Piece::Snippet(x), Piece::Snippet(y)) => match (theirs.get(x), ours.get(y)) {
            (Some(x), Some(y)) => alike(theirs, x, ours, y, seen),
            (x, y) => x.is_none() && y.is_none(),
        },
        (x, y) => x == y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(l: &mut Library, abbreviation: &str, group: Option<u32>, text: Vec<Piece>) -> u32 {
        let id = l.add(group);
        let s = l.get_mut(id).unwrap();
        s.abbreviation = abbreviation.into();
        s.text = text;
        id
    }

    fn t(s: &str) -> Piece {
        Piece::Text(s.into())
    }

    /// A signature, a letter that holds it and one that is gone, and a second with the letter's abbreviation.
    fn theirs() -> Library {
        let mut l = Library::default();
        let work = l.add_group("Work ");
        let sig = add(&mut l, ";sig", Some(work), vec![t("Sam")]);
        add(
            &mut l,
            ";x",
            None,
            vec![Piece::Snippet(sig), Piece::Snippet(99)],
        );
        add(&mut l, ";x", None, vec![t("newer")]);
        l
    }

    #[test]
    fn an_import_gets_numbers_of_its_own_and_its_texts_follow() {
        let mut l = Library::default();
        let work = l.add_group("Work");
        for text in ["a", "b", "c"] {
            add(&mut l, ";own", Some(work), vec![t(text)]);
        }
        let before = l.clone();
        let merged = merge(&mut l, &theirs());
        assert_eq!(l.snippets[3..], before.snippets[..]);
        assert_eq!(l.groups, before.groups);
        let [newer, letter, sig] = merged.added.snippets[..] else {
            panic!("{merged:?}")
        };
        assert!(sig > 3 && letter > sig && newer > letter);
        assert_eq!(l.get(sig).unwrap().group, Some(work));
        assert_eq!(
            l.get(letter).unwrap().text,
            [Piece::Snippet(sig), Piece::Snippet(NOBODY)]
        );
        assert!(l.holds_deleted(letter));

        let after = l.clone();
        let taken = take_out(&mut l, &merged.added);
        assert_eq!(l.snippets, before.snippets);
        assert_eq!(put_in(&mut l, taken), merged.added);
        assert_eq!(l.snippets, after.snippets);
    }

    #[test]
    fn the_same_file_twice_adds_nothing() {
        let mut l = Library::default();
        add(&mut l, ";own", None, vec![t("a")]);
        merge(&mut l, &theirs());
        let once = l.clone();
        let again = merge(&mut l, &theirs());
        assert_eq!(again.left_out, 3);
        assert!(again.added.is_empty());
        assert_eq!(l, once);
    }

    #[test]
    fn a_group_takes_along_what_its_snippets_hold() {
        let mut l = Library::default();
        let (work, home, other) = (
            l.add_group("Work"),
            l.add_group("Home"),
            l.add_group("Other"),
        );
        let street = add(&mut l, ";st", Some(home), vec![t("Lane 1")]);
        let address = add(&mut l, ";addr", None, vec![Piece::Snippet(street)]);
        let letter = add(&mut l, ";let", Some(work), vec![Piece::Snippet(address)]);
        add(&mut l, ";no", Some(other), vec![t("no")]);
        let out = export(&l, Some(work));
        assert_eq!(
            out.snippets.iter().map(|s| s.id).collect::<Vec<_>>(),
            [letter, address, street]
        );
        assert_eq!(
            out.groups.iter().map(|g| g.id).collect::<Vec<_>>(),
            [work, home]
        );
    }
}
