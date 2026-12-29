//! The file the snippets are kept in: one JSON object with a version number.
//!
//! It is replaced by renaming a complete new file over it, so a crash leaves the old one. A file that cannot be read
//! is never written over.

use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

use crate::Library;

/// The version of the file this code writes.
pub const VERSION: u32 = 1;

pub const FILE: &str = "snippets.json";

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    #[serde(flatten)]
    library: Library,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The file is not what this program writes.
    Damaged,
    /// A newer version wrote it.
    Newer,
    Io(io::ErrorKind),
}

/// The library in the file. No file is an empty library.
pub fn read(path: &Path) -> Result<Library, Problem> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Library::default()),
        Err(e) => return Err(Problem::Io(e.kind())),
    };
    parse(&bytes)
}

/// The library in the bytes of such a file.
pub(crate) fn parse(bytes: &[u8]) -> Result<Library, Problem> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
    }
    let head: Head = serde_json::from_slice(bytes).map_err(|_| Problem::Damaged)?;
    if head.version > VERSION {
        return Err(Problem::Newer);
    }
    serde_json::from_slice::<Stored>(bytes)
        .map(|s| s.library)
        .map_err(|_| Problem::Damaged)
}

/// What opening the file came to.
#[derive(Debug)]
pub struct Opened {
    pub library: Library,
    /// Nothing may be written: the file holds what would be lost.
    pub locked: bool,
    /// Where a damaged file was moved to.
    pub set_aside: Option<PathBuf>,
}

/// Reads the file for the one who writes it. A damaged file is moved out of the way.
pub fn open(path: &Path) -> Opened {
    let mut opened = Opened {
        library: Library::default(),
        locked: false,
        set_aside: None,
    };
    match read(path) {
        Ok(library) => opened.library = library,
        Err(Problem::Damaged) => match set_aside(path) {
            Ok(to) => opened.set_aside = Some(to),
            Err(_) => opened.locked = true,
        },
        Err(Problem::Newer | Problem::Io(_)) => opened.locked = true,
    }
    opened
}

fn set_aside(path: &Path) -> io::Result<PathBuf> {
    for n in 1..1000 {
        let to = path.with_extension(format!("damaged-{n}.json"));
        // A link fails when the name is taken, where a rename would write over it.
        match std::fs::hard_link(path, &to) {
            Ok(()) => {
                std::fs::remove_file(path)?;
                return Ok(to);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

pub fn save(path: &Path, library: &Library) -> io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    std::fs::create_dir_all(dir)?;
    let stored = Stored {
        version: VERSION,
        library: library.clone(),
    };
    let mut bytes = serde_json::to_vec_pretty(&stored)?;
    bytes.push(b'\n');
    let tmp = dir.join(format!(
        ".{FILE}.{}.{}.tmp",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        // Snippets can be private: only the user reads them.
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Blank, DateFormat, Dated, Piece, Shift, Unit};

    fn file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join(FILE);
        (dir, path)
    }

    #[test]
    fn what_is_saved_is_read_back() {
        let (_d, path) = file();
        assert_eq!(read(&path), Ok(Library::default()));
        let mut l = Library::default();
        let g = l.add_group("Work");
        let id = l.add(Some(g));
        l.get_mut(id).unwrap().text = vec![
            Piece::Text("a\n\"b\"".into()),
            Piece::Date(DateFormat::DayFirst.into()),
            Piece::Date(Dated {
                format: DateFormat::Iso,
                shift: Some(Shift {
                    add: -3,
                    unit: Unit::Months,
                }),
            }),
            Piece::Time,
            Piece::Clipboard,
            Piece::Cursor,
            Piece::Snippet(4),
            Piece::Blank("Name".into()),
            Piece::Blank(Blank {
                name: "Note".into(),
                default: "none".into(),
                lines: true,
            }),
            Piece::Choice {
                name: "Answer".into(),
                of: vec!["yes".into(), "no".into()],
            },
        ];
        save(&path, &l).unwrap();
        assert_eq!(read(&path), Ok(l));
        // A blank with a name alone and today's date are written as they always were.
        assert_eq!(
            serde_json::to_string(&Piece::Blank("Name".into())).unwrap(),
            r#"{"blank":"Name"}"#
        );
        assert_eq!(
            serde_json::to_string(&Piece::Date(DateFormat::DayFirst.into())).unwrap(),
            r#"{"date":"day-first"}"#
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn what_a_newer_program_added_is_kept() {
        let (_d, path) = file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let json = r#"{"version":1,"theme":"x","groups":[{"id":1,"name":"g","color":3}],
            "snippets":[{"id":2,"abbreviation":";a","uses":7,"text":[{"form":{"ask":"who"}},{"text":"t"}],"on":true}]}"#;
        std::fs::write(&path, json).unwrap();
        let l = read(&path).unwrap();
        assert_eq!(l.fixed_text(&l.snippets[0]), Some("t".into()));
        save(&path, &l).unwrap();
        let now: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(now["theme"], "x");
        assert_eq!(now["groups"][0]["color"], 3);
        assert_eq!(now["snippets"][0]["uses"], 7);
        assert_eq!(now["snippets"][0]["text"][0]["form"]["ask"], "who");
    }

    #[test]
    fn a_damaged_file_is_moved_aside_and_kept() {
        let (_d, path) = file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        for text in ["{ half", "[1]"] {
            std::fs::write(&path, text).unwrap();
            let opened = open(&path);
            assert!(!opened.locked);
            assert_eq!(
                std::fs::read_to_string(opened.set_aside.unwrap()).unwrap(),
                text
            );
            assert!(!path.exists());
        }
        // The second one did not take the first one's name.
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            2
        );
    }

    #[test]
    fn a_file_of_a_newer_program_is_left_alone() {
        let (_d, path) = file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"version":2,"snippets":"other"}"#).unwrap();
        let opened = open(&path);
        assert!(opened.locked && opened.set_aside.is_none());
        assert!(path.exists());
    }
}
