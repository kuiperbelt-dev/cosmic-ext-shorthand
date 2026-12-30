//! What is kept from one start to the next, with cosmic-config.

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

#[derive(Clone, Debug, PartialEq, Eq, CosmicConfigEntry)]
#[version = 1]
pub struct Config {
    /// Typed abbreviations turn into their texts.
    pub expand: bool,
    /// The window's width and height.
    pub window: (u32, u32),
    pub sidebar: bool,
    /// The group and the snippet that were open.
    pub group: Option<u32>,
    pub open: Option<u32>,
    /// The offer of the search shortcut was answered.
    pub offer_answered: bool,
    /// How to undo the shortcut this program set.
    pub shortcut_receipt: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            expand: true,
            window: (1100, 720),
            sidebar: true,
            group: None,
            open: None,
            offer_answered: false,
            shortcut_receipt: String::new(),
        }
    }
}

impl Config {
    /// The saved settings, or the defaults when none are saved or the store cannot be opened.
    pub fn load() -> Config {
        let mut c = match handle() {
            Some(h) => Config::get_entry(&h).unwrap_or_else(|(_, partial)| partial),
            None => Config::default(),
        };
        c.window = (c.window.0.clamp(360, 8000), c.window.1.clamp(400, 8000));
        c
    }

    /// The file that holds `expand`, for `serve` to watch.
    pub fn expand_file() -> Option<std::path::PathBuf> {
        let dir = crate::xdg("XDG_CONFIG_HOME", ".config")?;
        let version = format!("v{}", Config::VERSION);
        Some(
            dir.join("cosmic")
                .join(crate::APP_ID)
                .join(version)
                .join("expand"),
        )
    }

    pub fn save(&self) {
        if let Some(h) = handle()
            && self.write_entry(&h).is_err()
        {
            cosmic_ext_log::error!("settings-save-failed", "The settings could not be saved");
        }
    }
}

fn handle() -> Option<cosmic_config::Config> {
    cosmic_config::Config::new(crate::APP_ID, Config::VERSION).ok()
}
