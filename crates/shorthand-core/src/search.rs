//! Finding snippets by their name, abbreviation or text. Capitals and accents don't matter.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::render::{one_line, plain};
use crate::{Dates, Library, Snippet};

/// `s` without capitals and accents.
pub fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// How well one word matches; smaller is better.
fn rank(word: &str, abbreviation: &str, name: &str, text: &str) -> Option<u8> {
    let bare = abbreviation.trim_start_matches(|c: char| c.is_ascii_punctuation());
    if abbreviation.starts_with(word) || bare.starts_with(word) {
        Some(0)
    } else if name.starts_with(word) || name.split_whitespace().any(|w| w.starts_with(word)) {
        Some(1)
    } else if abbreviation.contains(word) || name.contains(word) {
        Some(2)
    } else if text.contains(word) {
        Some(3)
    } else {
        None
    }
}

/// The snippets that have every word of `query`, the best first. Without a query: all, as listed.
pub fn search<'a>(library: &'a Library, query: &str, dates: &Dates) -> Vec<&'a Snippet> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(u8, usize, &Snippet)> = library
        .snippets
        .iter()
        .enumerate()
        .filter_map(|(at, s)| {
            let (abbreviation, name, text) = (
                fold(&s.abbreviation),
                fold(&s.name),
                fold(&plain(&one_line(library, s, dates))),
            );
            words
                .iter()
                .try_fold(0, |worst, w| {
                    Some(rank(w, &abbreviation, &name, &text)?.max(worst))
                })
                .map(|r| (r, at, s))
        })
        .collect();
    found.sort_by_key(|(rank, at, _)| (*rank, *at));
    found.into_iter().map(|(_, _, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Piece;

    fn library() -> Library {
        let mut l = Library::default();
        for (name, abbreviation, text) in [
            ("Meeting link", ";meet", "https://meet.example.com"),
            ("Signature", ";sig", "Meet me at the café"),
            ("Home address", ";addr", "48 Juniper Lane"),
        ] {
            let id = l.add(None);
            let s = l.get_mut(id).unwrap();
            (s.name, s.abbreviation, s.text) = (
                name.into(),
                abbreviation.into(),
                vec![Piece::Text(text.into())],
            );
        }
        l
    }

    fn found(query: &str) -> Vec<String> {
        let dates = Dates {
            day: jiff::civil::date(2026, 12, 27),
            time: jiff::civil::time(15, 7, 0, 0),
            to_24: None,
            locale: "en-US".parse().unwrap(),
        };
        search(&library(), query, &dates)
            .iter()
            .map(|s| s.abbreviation.clone())
            .collect()
    }

    #[test]
    fn an_abbreviation_counts_before_a_word_in_the_text() {
        // In the name "Home address", and only in the text of the signature.
        assert_eq!(found("me"), [";meet", ";addr", ";sig"]);
    }

    #[test]
    fn capitals_and_accents_do_not_matter() {
        assert_eq!(found("CAFE"), [";sig"]);
        assert_eq!(found("juniper HOME"), [";addr"]);
        assert_eq!(found("juniper meet"), Vec::<String>::new());
    }

    #[test]
    fn no_query_lists_everything_in_order() {
        assert_eq!(found("  "), [";addr", ";sig", ";meet"]);
    }
}
