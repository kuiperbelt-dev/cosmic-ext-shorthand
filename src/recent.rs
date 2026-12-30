//! The numbers of the snippets last chosen in the search popup, the latest first.

use std::path::{Path, PathBuf};

use crate::{NAME, xdg};

const MOST: usize = 50;

fn file() -> Option<PathBuf> {
    Some(
        xdg("XDG_STATE_HOME", ".local/state")?
            .join(NAME)
            .join("recent"),
    )
}

/// A missing or broken file is an empty list.
fn read_from(path: &Path) -> Vec<u32> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}

pub fn read() -> Vec<u32> {
    file().map_or_else(Vec::new, |f| read_from(&f))
}

/// Puts `id` at the front.
pub fn used(id: u32) {
    let Some(path) = file() else {
        return;
    };
    let mut list = read_from(&path);
    list.retain(|x| *x != id);
    list.insert(0, id);
    list.truncate(MOST);
    let text: String = list.iter().map(|id| format!("{id}\n")).collect();
    let new = path.with_extension("new");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&new, text))
        .and_then(|()| std::fs::rename(&new, &path));
    if let Err(e) = written {
        cosmic_ext_log::warning!(
            "recent-save-failed",
            "The last used snippets could not be noted: {:?}",
            e.kind()
        );
    }
}
