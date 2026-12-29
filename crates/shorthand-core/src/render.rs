//! What a snippet turns into.

use std::collections::BTreeMap;

use unicode_segmentation::UnicodeSegmentation;

use crate::{Blank, Dates, Field, Library, Piece, Snippet};

/// What was written in the blanks and chosen, by name.
pub type Answers = BTreeMap<String, String>;

/// The text to put in, and how many times to press Left afterward to bring the cursor to its place. Without a
/// clipboard text the clipboard's place stays empty. A blank without an answer gets its default, a choice the first
/// of its words; an empty answer stays empty.
pub fn render(
    library: &Library,
    snippet: &Snippet,
    dates: &Dates,
    clipboard: Option<&str>,
    answers: &Answers,
) -> (String, u32) {
    let mut out = String::new();
    let mut cursor = None;
    let fields = library.fields(snippet);
    let answer = |name: &str| {
        answers.get(name).map(String::as_str).unwrap_or_else(|| {
            let field = fields.iter().find(|f| f.name == name);
            field.map_or("", Field::initial)
        })
    };
    for piece in library.pieces(snippet) {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Date(d) => out.push_str(&dates.write(*d)),
            Piece::Time => out.push_str(&dates.time()),
            Piece::Clipboard => out.push_str(&clipboard.unwrap_or_default().replace("\r\n", "\n")),
            Piece::Cursor => cursor = cursor.or(Some(out.len())),
            Piece::Blank(Blank { name, .. }) | Piece::Choice { name, .. } => {
                out.push_str(answer(name))
            }
            Piece::Snippet(_) | Piece::Other(_) => {}
        }
    }
    // Left moves by what reads as one character.
    let back = cursor.map_or(0, |at| out[at..].graphemes(true).count());
    (out, back as u32)
}

/// The text with what ended the abbreviation's word behind it, and the steps back to the cursor's place counted past it
/// as well.
pub fn ended((mut text, mut back): (String, u32), ending: &str) -> (String, u32) {
    text.push_str(ending);
    if back > 0 {
        back += ending.graphemes(true).count() as u32;
    }
    (text, back)
}

/// A part of what the preview shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Text(String),
    /// Where what was copied goes. The preview does not read it.
    Clipboard,
    /// A blank or a choice, by its name.
    Field(String),
    Cursor,
}

pub fn preview(library: &Library, snippet: &Snippet, dates: &Dates) -> Vec<Shown> {
    let mut out: Vec<Shown> = Vec::new();
    let mut cursor = false;
    for piece in library.pieces(snippet) {
        let text = match piece {
            Piece::Text(t) => t.clone(),
            Piece::Date(d) => dates.write(*d),
            Piece::Time => dates.time(),
            Piece::Clipboard => {
                out.push(Shown::Clipboard);
                continue;
            }
            Piece::Blank(Blank { name, .. }) | Piece::Choice { name, .. } => {
                out.push(Shown::Field(name.clone()));
                continue;
            }
            Piece::Cursor => {
                if !std::mem::replace(&mut cursor, true) {
                    out.push(Shown::Cursor);
                }
                continue;
            }
            Piece::Snippet(_) | Piece::Other(_) => continue,
        };
        match out.last_mut() {
            Some(Shown::Text(last)) => last.push_str(&text),
            _ => out.push(Shown::Text(text)),
        }
    }
    out
}

/// The text on one line, for lists: plain words and the names of blanks and choices.
pub fn one_line(library: &Library, snippet: &Snippet, dates: &Dates) -> Vec<Shown> {
    let mut letters: Vec<(char, bool)> = Vec::new();
    for part in preview(library, snippet, dates) {
        match part {
            Shown::Text(t) => letters.extend(t.chars().map(|c| (c, false))),
            Shown::Field(name) => letters.extend(name.chars().map(|c| (c, true))),
            Shown::Clipboard | Shown::Cursor => {}
        }
    }
    let mut out: Vec<Shown> = Vec::new();
    let mut length = 0;
    let mut add = |c: char, field: bool| match (out.last_mut(), field) {
        (Some(Shown::Text(last)), false) | (Some(Shown::Field(last)), true) => last.push(c),
        (_, false) => out.push(Shown::Text(c.into())),
        (_, true) => out.push(Shown::Field(c.into())),
    };
    for word in letters.split(|(c, _)| c.is_whitespace()) {
        let Some((first, _)) = word.first() else {
            continue;
        };
        if length > 0 && !matches!(first, ',' | '.' | ';' | ':' | '!' | '?') {
            add(' ', false);
        }
        for (c, field) in word {
            add(*c, *field);
            length += 1;
        }
        if length > 200 {
            break;
        }
    }
    out
}

/// The words of a line without their marks.
pub fn plain(line: &[Shown]) -> String {
    line.iter()
        .map(|part| match part {
            Shown::Text(t) | Shown::Field(t) => t.as_str(),
            Shown::Clipboard | Shown::Cursor => "",
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DateFormat;

    fn dates() -> Dates {
        Dates {
            day: jiff::civil::date(2026, 12, 27),
            time: jiff::civil::time(15, 7, 0, 0),
            to_24: None,
            locale: "en-US".parse().unwrap(),
        }
    }

    fn snippet(text: Vec<Piece>) -> Snippet {
        Snippet {
            text,
            ..Snippet::default()
        }
    }

    fn text(t: &str) -> Piece {
        Piece::Text(t.into())
    }

    #[test]
    fn date_and_clipboard_are_filled_in_and_the_cursor_counted_from_the_end() {
        let s = snippet(vec![
            text("Hi "),
            Piece::Cursor,
            text(",\nsent "),
            Piece::Date(DateFormat::Iso.into()),
            text(": "),
            Piece::Clipboard,
        ]);
        let (got, back) = render(
            &Library::default(),
            &s,
            &dates(),
            Some("a\r\nb"),
            &Answers::new(),
        );
        assert_eq!(got, "Hi ,\nsent 2026-12-27: a\nb");
        assert_eq!(back as usize, ",\nsent 2026-12-27: a\nb".len());
    }

    #[test]
    fn the_cursor_steps_count_letters_not_bytes() {
        let s = snippet(vec![Piece::Cursor, text("é👋🏽e\u{301}"), Piece::Cursor]);
        assert_eq!(
            render(&Library::default(), &s, &dates(), None, &Answers::new()).1,
            3
        );
        assert_eq!(
            render(
                &Library::default(),
                &snippet(vec![text("abc")]),
                &dates(),
                None,
                &Answers::new()
            )
            .1,
            0
        );
    }

    #[test]
    fn snippets_in_each_other_end_and_take_what_they_hold_with_them() {
        let mut l = Library::default();
        let (a, b) = (l.add(None), l.add(None));
        l.get_mut(a).unwrap().text = vec![text("a "), Piece::Snippet(b), text(".")];
        l.get_mut(b).unwrap().text = vec![
            Piece::Cursor,
            Piece::Clipboard,
            Piece::Snippet(a),
            Piece::Snippet(99),
        ];
        let s = l.get(a).unwrap();
        assert!(l.uses_clipboard(s) && l.fixed_text(s).is_none());
        assert_eq!(
            render(&l, s, &dates(), Some("b"), &Answers::new()),
            ("a b.".into(), 0)
        );
        assert!(l.holds(b, a));
    }

    #[test]
    fn a_blank_used_twice_is_asked_once_and_filled_in_both_places() {
        let l = Library::default();
        let answer = Piece::Choice {
            name: "Answer".into(),
            of: vec!["yes".into(), "no".into()],
        };
        let blank = Piece::Blank("Name".into());
        let s = snippet(vec![blank.clone(), text(": "), answer, text(", "), blank]);
        let names: Vec<String> = l.fields(&s).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Name", "Answer"]);
        let filled = Answers::from([("Name".to_string(), "Jo".to_string())]);
        assert_eq!(render(&l, &s, &dates(), None, &filled).0, "Jo: yes, Jo");
    }

    #[test]
    fn a_default_stands_in_for_a_missing_answer_but_not_for_an_emptied_one() {
        let l = Library::default();
        let blank = |default: &str, lines| {
            Piece::Blank(Blank {
                name: "Name".into(),
                default: default.into(),
                lines,
            })
        };
        let s = snippet(vec![
            blank("", false),
            text(", "),
            blank("Jo", false),
            text(", "),
            blank("Sam", true),
        ]);
        let fields = l.fields(&s);
        assert_eq!(fields.len(), 1);
        assert!(fields[0].lines);
        assert_eq!(
            render(&l, &s, &dates(), None, &Answers::new()).0,
            "Jo, Jo, Jo"
        );
        let emptied = Answers::from([("Name".to_string(), String::new())]);
        assert_eq!(render(&l, &s, &dates(), None, &emptied).0, ", , ");
    }

    #[test]
    fn only_text_without_markers_is_fixed() {
        assert_eq!(
            Library::default().fixed_text(&snippet(vec![text("a"), text("b")])),
            Some("ab".into())
        );
        for marker in [
            Piece::Clipboard,
            Piece::Cursor,
            Piece::Date(DateFormat::Automatic.into()),
        ] {
            assert_eq!(
                Library::default().fixed_text(&snippet(vec![text("a"), marker])),
                None
            );
        }
    }

    #[test]
    fn the_preview_leaves_the_clipboard_as_a_place_and_shows_one_cursor() {
        let s = snippet(vec![
            text("on "),
            Piece::Date(DateFormat::Short.into()),
            Piece::Cursor,
            Piece::Clipboard,
            Piece::Cursor,
        ]);
        assert_eq!(
            preview(&Library::default(), &s, &dates()),
            [
                Shown::Text("on Dec 27".into()),
                Shown::Cursor,
                Shown::Clipboard
            ]
        );
    }

    #[test]
    fn a_list_shows_the_text_on_one_line_without_a_gap_at_the_cursor() {
        let s = snippet(vec![text("Hi "), Piece::Cursor, text(",\n\nThanks.")]);
        assert_eq!(
            plain(&one_line(&Library::default(), &s, &dates())),
            "Hi, Thanks."
        );
    }
}
