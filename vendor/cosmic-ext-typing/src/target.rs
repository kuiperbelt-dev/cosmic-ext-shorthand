//! Which programs take text as key presses: terminals, where a line break runs a command, and some editors.

use std::path::{Path, PathBuf};

/// How a program takes text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Without a text field, a key press may be a command: a mail program deletes on a single letter.
    Other,
    Terminal,
    Editor,
    /// An editor for programmers, most of which have a terminal in the same window. Some offer no text field, and take
    /// every letter as text.
    CodeEditor,
}

/// Reads the desktop entries, which takes a moment. `app`: the window's app id.
pub fn kind(app: &str) -> Kind {
    kind_in(app, &data_folders())
}

/// Terminals that may run without a desktop entry, as an unpacked download does.
const TERMINALS: [&str; 6] = [
    "kitty",
    "Alacritty",
    "foot",
    "org.wezfurlong.wezterm",
    "com.mitchellh.ghostty",
    "com.system76.CosmicTerm",
];

fn data_folders() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")));
    let system = std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter().chain(std::env::split_paths(&system)).collect()
}

/// What the desktop entry of this app, found by its file name or window class, calls it.
fn kind_in(app: &str, data: &[PathBuf]) -> Kind {
    if app.is_empty() {
        return Kind::Other;
    }
    if TERMINALS.contains(&app) {
        return Kind::Terminal;
    }
    let entries = data
        .iter()
        .filter_map(|d| std::fs::read_dir(d.join("applications")).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"));
    for path in entries {
        let Ok(entry) = std::fs::read_to_string(&path) else {
            continue;
        };
        // Only the program's own group: actions further down have keys of their own.
        let lines = || {
            entry
                .lines()
                .skip_while(|l| l.trim() != "[Desktop Entry]")
                .skip(1)
                .take_while(|l| !l.starts_with('['))
        };
        let value = |key: &str| lines().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('='));
        let named = path.file_stem().is_some_and(|n| n.eq_ignore_ascii_case(app))
            || value("StartupWMClass").is_some_and(|c| c.trim().eq_ignore_ascii_case(app));
        let categories = value("Categories").unwrap_or_default();
        let has = |what: &str| categories.split(';').any(|c| c.trim() == what);
        if named && has("TerminalEmulator") {
            return Kind::Terminal;
        } else if named && (has("IDE") || has("TextEditor") && has("Development")) {
            return Kind::CodeEditor;
        } else if named && has("TextEditor") {
            return Kind::Editor;
        }
    }
    Kind::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_its_desktop_entry() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("applications");
        std::fs::create_dir(&apps).unwrap();
        let write = |name: &str, text: &str| std::fs::write(apps.join(name), text).unwrap();
        write(
            "org.example.Term.desktop",
            "[Desktop Entry]\nCategories=System;TerminalEmulator;\n",
        );
        write(
            "snap_term.desktop",
            "[Desktop Entry]\nStartupWMClass=term2\nCategories=TerminalEmulator;\n",
        );
        write(
            "org.example.Mail.desktop",
            "[Desktop Entry]\nCategories=Email;\n[Desktop Action x]\nCategories=TerminalEmulator;\n",
        );
        write(
            "code.desktop",
            "[Desktop Entry]\nStartupWMClass=Code\nCategories=TextEditor;Development;IDE;\n",
        );
        let data = [dir.path().to_path_buf()];
        assert_eq!(kind_in("org.example.Term", &data), Kind::Terminal);
        assert_eq!(kind_in("Term2", &data), Kind::Terminal, "by its window class");
        assert_eq!(kind_in("org.example.Mail", &data), Kind::Other);
        assert_eq!(kind_in("code", &data), Kind::CodeEditor);
        assert_eq!(kind_in("unknown", &data), Kind::Other);
        assert_eq!(kind_in("", &data), Kind::Other);
        assert_eq!(kind_in("kitty", &[]), Kind::Terminal);
    }
}
