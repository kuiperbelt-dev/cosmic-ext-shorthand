//! Key maps for typing any text with a virtual keyboard, into windows that offer no text field.

use std::fs::File;
use std::io::{self, Write};

/// Keycodes of ordinary printing keys. Chromium acts on the keycodes of Escape, BackSpace, Tab and Return whatever
/// they are mapped to.
fn slots() -> impl Iterator<Item = u32> {
    (10..=21).chain(24..=35).chain(38..=49).chain(51..=61)
}

/// The text in parts that each fit on one key map.
pub fn parts(text: &str) -> Vec<Part<'_>> {
    let room = slots().count();
    let (mut out, mut chars, mut from) = (vec![], Vec::new(), 0);
    for (i, c) in text.char_indices() {
        if !chars.contains(&c) {
            if chars.len() == room {
                out.push(Part {
                    text: &text[from..i],
                    chars: std::mem::take(&mut chars),
                });
                from = i;
            }
            chars.push(c);
        }
    }
    if from < text.len() {
        out.push(Part {
            text: &text[from..],
            chars,
        });
    }
    out
}

fn keymap(chars: &[char]) -> String {
    let codes: String = slots()
        .take(chars.len())
        .enumerate()
        .map(|(i, k)| format!("<K{i}> = {k};\n"))
        .collect();
    let syms: String = chars
        .iter()
        .enumerate()
        .map(|(i, c)| format!("key <K{i}> {{[ U{:04X} ]}};\n", *c as u32))
        .collect();
    format!(
        "xkb_keymap {{\nxkb_keycodes \"d\" {{ minimum = 8; maximum = 255; {codes} }};\nxkb_types \"d\" {{ include \"complete\" }};\nxkb_compatibility \"d\" {{ include \"complete\" }};\nxkb_symbols \"d\" {{ {syms} }};\n}};\n\0"
    )
}

/// A key map that has only the characters of a text.
pub struct Part<'a> {
    pub text: &'a str,
    chars: Vec<char>,
}

impl Part<'_> {
    /// The map in a file, and its length.
    pub fn map(&self) -> io::Result<(File, u32)> {
        let map = keymap(&self.chars);
        let mut file = File::from(rustix::fs::memfd_create("keymap", rustix::fs::MemfdFlags::CLOEXEC)?);
        file.write_all(map.as_bytes())?;
        Ok((file, map.len() as u32))
    }
    pub fn key(&self, c: char) -> Option<u32> {
        let at = self.chars.iter().position(|x| *x == c)?;
        // A Wayland key is the X keycode less 8.
        slots().nth(at).map(|k| k - 8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_with_many_characters_is_split_between_key_maps() {
        assert_eq!(parts("aba")[0].chars, ['a', 'b']);
        assert!(parts("").is_empty());
        // 47 keys: ten digits, 26 letters and 11 Greek letters fill one map; the next letter needs a second.
        let first = "0123456789abcdefghijklmnopqrstuvwxyzαβγδεζηθικλ";
        let got = parts("0123456789abcdefghijklmnopqrstuvwxyzαβγδεζηθικλaμa");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].text, format!("{first}a"));
        assert_eq!((got[1].chars.as_slice(), got[1].text), (&['μ', 'a'][..], "μa"));
    }

    #[test]
    fn the_key_map_names_each_character() {
        let map = keymap(&['é', '漢']);
        assert!(map.contains("<K0> = 10;") && map.contains("<K1> = 11;"));
        assert!(map.contains("key <K0> {[ U00E9 ]};") && map.contains("key <K1> {[ U6F22 ]};"));
        assert!(map.ends_with('\0'));
    }
}
