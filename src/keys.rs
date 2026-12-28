//! The shortcut for the search popup. It is set only when the user asks, and never over one that is in use.

use cosmic_shortcuts::{Binding, Lookup, Paths, Receipt};

/// The key as COSMIC's files spell it.
pub const KEY: &str = "Super+Shift+semicolon";
pub const KEY_LABEL: &str = "Super+Shift+;";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Ours,
    Free,
    /// Something else has it.
    Taken,
}

/// The command the shortcut runs: the bare name when a system folder has this program.
pub fn command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    if exe.starts_with("/usr") {
        format!("{} search", crate::NAME)
    } else {
        format!("{} search", exe.display())
    }
}

fn binding() -> Option<Binding> {
    Binding::parse(KEY).ok()
}

pub fn state(paths: &Paths, command: &str) -> State {
    let Some(found) = binding().and_then(|b| cosmic_shortcuts::lookup(paths, &b).ok()) else {
        return State::Taken;
    };
    match found {
        Lookup::Free | Lookup::Disabled { .. } => State::Free,
        Lookup::Bound { action, .. } => {
            if cosmic_shortcuts::spawn_command(&action).as_deref() == Some(command) {
                State::Ours
            } else {
                State::Taken
            }
        }
    }
}

/// Binds the key, and returns the record that undoes it.
pub fn set_up(paths: &Paths, command: &str, name: &str) -> Result<String, cosmic_shortcuts::Error> {
    let binding = Binding::parse(KEY)?;
    let receipt = cosmic_shortcuts::bind(paths, &binding, command, Some(name), false)?;
    Ok(receipt.to_text())
}

/// Takes the key back: what was there before returns, and a key changed since is left alone.
pub fn switch_off(
    paths: &Paths,
    command: &str,
    receipt: &str,
) -> Result<(), cosmic_shortcuts::Error> {
    match Receipt::from_text(receipt).ok().filter(|r| !r.is_empty()) {
        Some(r) => cosmic_shortcuts::undo(paths, &r).map(drop),
        None => cosmic_shortcuts::unbind(paths, &Binding::parse(KEY)?, command).map(drop),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND: &str = "cosmic-ext-shorthand search";

    fn paths(custom: &str) -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("v1");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("custom"), custom).unwrap();
        let paths = Paths {
            user,
            system: Vec::new(),
        };
        (dir, paths)
    }

    #[test]
    fn a_free_key_is_set_and_given_back() {
        let (_d, p) = paths("{\n}\n");
        assert_eq!(state(&p, COMMAND), State::Free);
        let receipt = set_up(&p, COMMAND, "Shorthand").unwrap();
        assert_eq!(state(&p, COMMAND), State::Ours);
        switch_off(&p, COMMAND, &receipt).unwrap();
        assert_eq!(state(&p, COMMAND), State::Free);
    }

    #[test]
    fn a_key_in_use_is_not_taken() {
        let theirs =
            "{\n    (modifiers: [Super, Shift], key: \"semicolon\"): Spawn(\"their-thing\"),\n}\n";
        let (_d, p) = paths(theirs);
        assert_eq!(state(&p, COMMAND), State::Taken);
        assert!(set_up(&p, COMMAND, "Shorthand").is_err());
        switch_off(&p, COMMAND, "").unwrap();
        assert_eq!(
            std::fs::read_to_string(p.user.join("custom")).unwrap(),
            theirs
        );
    }
}
