//! Abbreviations that get in each other's way, and which snippets expand.

use crate::{Library, PREFIX, Snippet};

/// The letters that expand this snippet. None: there are too few yet. The typing service takes no single ones.
pub fn letters(s: &Snippet) -> Option<&str> {
    let a = s.abbreviation.trim();
    a.chars().nth(1).map(|_| a)
}

/// The abbreviation is a single character, and not the one that a new snippet begins with.
pub fn too_short(s: &Snippet) -> bool {
    let a = s.abbreviation.trim();
    !a.is_empty() && a != PREFIX && letters(s).is_none()
}

/// Another snippet that is on and has the same abbreviation. One of them expands: the oldest that has a text.
#[derive(Debug, PartialEq)]
pub enum Same<'a> {
    /// The other one expands, not this one.
    Theirs(&'a Snippet),
    /// This one expands, not the other.
    Mine(&'a Snippet),
}

pub fn same(library: &Library, id: u32) -> Option<Same<'_>> {
    let s = library.get(id).filter(|s| s.on)?;
    let mine = letters(s)?;
    let all = || {
        library
            .snippets
            .iter()
            .filter(|o| o.on && letters(o) == Some(mine))
    };
    let first = all().min_by_key(|o| (library.puts_nothing(o), o.id))?;
    if first.id != id {
        return Some(Same::Theirs(first));
    }
    all()
        .filter(|o| o.id != id)
        .min_by_key(|o| o.id)
        .map(Same::Mine)
}

/// Whether typing its abbreviation puts this snippet in.
pub fn expands(library: &Library, s: &Snippet) -> bool {
    s.on && letters(s).is_some()
        && !library.puts_nothing(s)
        && !matches!(same(library, s.id), Some(Same::Theirs(_)))
}

/// Whether the abbreviation waits for the space or punctuation after it. One that begins with a letter or digit does,
/// so that it does not expand inside a longer word.
pub fn after_word(abbreviation: &str) -> bool {
    abbreviation.starts_with(char::is_alphanumeric)
}

/// How the beginning of one abbreviation is another.
#[derive(Debug, PartialEq)]
pub enum Overlap<'a> {
    /// This one expands before the other can be finished.
    Cuts(&'a Snippet),
    /// The other expands before this one can be finished.
    CutBy(&'a Snippet),
}

/// The other snippet in the way of this one, among those that expand.
pub fn overlap(library: &Library, id: u32) -> Option<Overlap<'_>> {
    let s = library.get(id)?;
    if !expands(library, s) {
        return None;
    }
    let mine = letters(s)?;
    // Whether `short` expands while `long` is being typed.
    let starts = |long: &str, short: &str| {
        long.len() > short.len()
            && long
                .strip_prefix(short)
                .is_some_and(|rest| !(after_word(short) && rest.starts_with(char::is_alphanumeric)))
    };
    // The letters are compared first: asking whether a snippet expands goes through all of them, and the list asks
    // this of every row.
    let others = || library.snippets.iter().filter(|o| o.id != id);
    others()
        .find(|o| letters(o).is_some_and(|a| starts(mine, a)) && expands(library, o))
        .map(Overlap::CutBy)
        .or_else(|| {
            others()
                .find(|o| letters(o).is_some_and(|a| starts(a, mine)) && expands(library, o))
                .map(Overlap::Cuts)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Piece;

    fn with(list: &[&str]) -> (Library, Vec<u32>) {
        let mut l = Library::default();
        let ids = list
            .iter()
            .map(|a| {
                let id = l.add(None);
                let s = l.get_mut(id).unwrap();
                s.abbreviation = a.to_string();
                s.text = vec![Piece::Text("x".into())];
                id
            })
            .collect();
        (l, ids)
    }

    #[test]
    fn of_two_same_abbreviations_the_older_one_that_is_on_expands() {
        let (mut l, id) = with(&[";a", ";a"]);
        assert!(matches!(same(&l, id[1]), Some(Same::Theirs(s)) if s.id == id[0]));
        assert!(matches!(same(&l, id[0]), Some(Same::Mine(s)) if s.id == id[1]));
        assert!(expands(&l, l.get(id[0]).unwrap()));
        assert!(!expands(&l, l.get(id[1]).unwrap()));
        l.get_mut(id[0]).unwrap().on = false;
        assert_eq!(same(&l, id[1]), None);
        assert!(expands(&l, l.get(id[1]).unwrap()));
    }

    #[test]
    fn nothing_expands_without_letters_or_text_or_while_off() {
        let (mut l, id) = with(&[";", "  ", ";a", ";b"]);
        l.get_mut(id[2]).unwrap().text = vec![Piece::Text(String::new())];
        l.get_mut(id[3]).unwrap().on = false;
        for i in id {
            assert!(!expands(&l, l.get(i).unwrap()), "{:?}", l.get(i));
        }
    }

    #[test]
    fn two_new_snippets_are_not_in_each_others_way() {
        let (l, id) = with(&[";", ";"]);
        assert_eq!(same(&l, id[1]), None);
    }

    #[test]
    fn a_beginning_is_told_from_both_sides() {
        let (mut l, id) = with(&[";addr", ";ad"]);
        assert!(matches!(overlap(&l, id[1]), Some(Overlap::Cuts(s)) if s.id == id[0]));
        assert!(matches!(overlap(&l, id[0]), Some(Overlap::CutBy(s)) if s.id == id[1]));
        l.get_mut(id[1]).unwrap().on = false;
        assert_eq!(overlap(&l, id[0]), None);
        // "ad" waits for the word to end, so "addr" can be finished.
        let (l, id) = with(&["addr", "ad"]);
        assert_eq!(overlap(&l, id[0]), None);
    }
}
