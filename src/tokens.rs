//! A snippet's text as the editor holds it: plain text, with each marker written as a short word between invisible
//! characters. The editor draws a chip behind such a word and treats it as one letter.

use std::ops::Range;
use std::sync::{Mutex, PoisonError};

use shorthand_core::Piece;

/// Begins a marker. The `KIND` characters after it say which.
const START: char = '\u{2062}';
const KIND: char = '\u{2064}';
const END: char = '\u{2063}';
/// A space as wide as a digit, which does not break a line.
pub const ROOM: char = '\u{2007}';
/// A space between the words of a chip, which does not break a line either.
const GLUE: char = '\u{a0}';
/// The room for the chip's icon.
pub const ICON_ROOM: usize = 3;

/// The pieces that markers stand for, by the number a marker holds. It only grows, so a marker copied from one snippet
/// into another still means the same.
static PIECES: Mutex<Vec<Piece>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Date,
    Time,
    Clipboard,
    Cursor,
    Snippet,
    Blank,
    Choice,
    Other,
}

impl Kind {
    /// Whether it holds something that can be changed.
    pub fn opens(self) -> bool {
        matches!(
            self,
            Kind::Date | Kind::Snippet | Kind::Blank | Kind::Choice
        )
    }
}

fn kind(piece: &Piece) -> Kind {
    match piece {
        Piece::Date(_) => Kind::Date,
        Piece::Time => Kind::Time,
        Piece::Clipboard => Kind::Clipboard,
        Piece::Cursor => Kind::Cursor,
        Piece::Snippet(_) => Kind::Snippet,
        Piece::Blank(_) => Kind::Blank,
        Piece::Choice { .. } => Kind::Choice,
        Piece::Text(_) | Piece::Other(_) => Kind::Other,
    }
}

fn number(piece: &Piece) -> usize {
    let mut all = PIECES.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().position(|p| p == piece).unwrap_or_else(|| {
        all.push(piece.clone());
        all.len() - 1
    })
}

fn numbered(n: usize) -> Option<Piece> {
    let all = PIECES.lock().unwrap_or_else(PoisonError::into_inner);
    all.get(n).cloned()
}

/// The marker for a piece. `label`: the words on its chip.
pub fn marker(piece: &Piece, label: &str) -> String {
    if matches!(piece, Piece::Text(_)) {
        return String::new();
    }
    let mut out = String::from(START);
    out.extend(std::iter::repeat_n(KIND, number(piece)));
    if kind(piece) != Kind::Other {
        out.extend(std::iter::repeat_n(ROOM, ICON_ROOM));
        let words = label.chars().filter(|c| !is_mark(*c));
        out.extend(words.map(|c| if c.is_whitespace() { GLUE } else { c }));
        out.push(ROOM);
    }
    out.push(END);
    out
}

fn is_mark(c: char) -> bool {
    matches!(c, START | KIND | END)
}

pub fn encode(pieces: &[Piece], label: impl Fn(&Piece) -> String) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(t) => out.extend(t.chars().filter(|c| !is_mark(*c))),
            _ => out.push_str(&marker(piece, &label(piece))),
        }
    }
    out
}

/// The whole markers in `text`, with the kind of each.
pub fn spans(text: &str) -> Vec<(Range<usize>, Kind)> {
    found(text)
        .into_iter()
        .map(|(r, n)| (r, numbered(n).map_or(Kind::Other, |p| kind(&p))))
        .collect()
}

fn found(text: &str) -> Vec<(Range<usize>, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    for (at, c) in text.char_indices() {
        match c {
            START => open = Some((at, 0)),
            KIND => {
                if let Some((_, code)) = &mut open {
                    *code += 1;
                }
            }
            END => {
                if let Some((start, code)) = open.take() {
                    out.push((start..at + END.len_utf8(), code));
                }
            }
            '\n' => open = None,
            _ => {}
        }
    }
    out
}

/// The pieces that `text` stands for.
pub fn decode(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let plain = |out: &mut Vec<Piece>, t: &str| {
        let t: String = t.chars().filter(|c| !is_mark(*c)).collect();
        if !t.is_empty() {
            out.push(Piece::Text(t));
        }
    };
    let mut done = 0;
    for (range, n) in found(text) {
        plain(&mut out, &text[done..range.start]);
        out.extend(numbered(n));
        done = range.end;
    }
    plain(&mut out, &text[done..]);
    out
}

/// Whether `marker` stands for one of these snippets.
pub fn is_one_of(marker: &str, snippets: &[u32]) -> bool {
    matches!(decode(marker)[..], [Piece::Snippet(id)] if snippets.contains(&id))
}

/// The column moved out of the marker it is inside of: to its end when `forward`, else to its start.
pub fn outside(line: &str, column: usize, forward: bool) -> usize {
    spans(line)
        .into_iter()
        .find(|(r, _)| r.start < column && column < r.end)
        .map_or(column, |(r, _)| if forward { r.end } else { r.start })
}

/// The marker that ends at `column`, or begins there.
pub fn beside(line: &str, column: usize, before: bool) -> Option<Range<usize>> {
    spans(line).into_iter().map(|(r, _)| r).find(|r| {
        if before {
            r.end == column
        } else {
            r.start == column
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use shorthand_core::DateFormat;

    fn label(p: &Piece) -> String {
        format!("{:?}", kind(p))
    }

    fn text(t: &str) -> Piece {
        Piece::Text(t.into())
    }

    #[test]
    fn what_goes_into_the_editor_comes_back_the_same() {
        let other: Piece = serde_json::from_str(r#"{"form":1}"#).unwrap();
        let pieces = vec![
            text("Hi "),
            Piece::Cursor,
            text(",\nsent "),
            Piece::Date(DateFormat::Iso.into()),
            Piece::Date(DateFormat::Automatic.into()),
            Piece::Time,
            Piece::Clipboard,
            other,
            text(" bye"),
        ];
        let in_editor = encode(&pieces, label);
        assert_eq!(decode(&in_editor), pieces);
        assert_eq!(spans(&in_editor).len(), 6);
    }

    #[test]
    fn half_a_marker_is_text_and_leaves_no_invisible_characters() {
        let whole = encode(&[Piece::Cursor], label);
        let half = &whole[..whole.len() - END.len_utf8()];
        let got = decode(half);
        assert!(
            matches!(&got[..], [Piece::Text(t)] if t.chars().all(|c| !is_mark(c)) && t.contains("Cursor"))
        );
    }

    #[test]
    fn the_cursor_never_rests_inside_a_marker() {
        let line = format!("ab{}cd", marker(&Piece::Clipboard, "Clipboard"));
        let (marker, _) = spans(&line)[0].clone();
        assert_eq!(outside(&line, marker.start + 3, true), marker.end);
        assert_eq!(outside(&line, marker.end - 3, false), marker.start);
        for edge in [0, marker.start, marker.end, line.len()] {
            assert_eq!(outside(&line, edge, true), edge);
        }
        assert_eq!(beside(&line, marker.end, true), Some(marker.clone()));
        assert_eq!(beside(&line, marker.start, false), Some(marker));
        assert_eq!(beside(&line, 1, true), None);
    }
}
