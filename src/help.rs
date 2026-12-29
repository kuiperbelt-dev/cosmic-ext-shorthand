//! The drawer: settings, the keyboard shortcuts and the About page.

use std::collections::HashMap;

use cosmic::iced::Length;
use cosmic::widget::about::About;
use cosmic::widget::menu::KeyBind;
use cosmic::widget::menu::key_bind::Modifier;
use cosmic::{Element, widget};
use cosmic_ext_parts::drawer;
use cosmic_ext_parts::feedback::feedback_link;
use cosmic_keylabel::{Row, Section};

use crate::app::{App, MenuAction, Message, keybinds};
use crate::{fl, keys};

const AUTHOR: &str = "Preston Brown";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    Settings,
    Shortcuts,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Snippets,
    Moving,
    Window,
}

/// The group and name each action has in the shortcuts view.
fn describe(a: &MenuAction) -> (Group, String) {
    use Group::{Moving, Snippets, Window};
    use MenuAction as A;
    match a {
        A::New => (Snippets, fl!("menu-new")),
        A::NewGroup => (Snippets, fl!("menu-new-group")),
        A::Import => (Snippets, fl!("menu-import")),
        A::Export => (Snippets, fl!("menu-export")),
        A::ExportGroup => (Snippets, fl!("menu-export-group")),
        A::Undo => (Snippets, fl!("menu-undo")),
        A::Redo => (Snippets, fl!("menu-redo")),
        A::TurnOn => (Snippets, fl!("menu-on")),
        A::Rename => (Snippets, fl!("menu-rename")),
        A::RenameGroup => (Snippets, fl!("menu-rename-group")),
        A::DeleteGroup => (Snippets, fl!("menu-delete-group")),
        A::Delete => (Snippets, fl!("menu-delete")),
        A::Search => (Moving, fl!("menu-search")),
        A::Sidebar => (Window, fl!("menu-sidebar")),
        A::Settings => (Window, fl!("menu-settings")),
        A::Shortcuts => (Window, fl!("menu-shortcuts")),
        A::About => (Window, fl!("menu-about")),
        A::Quit => (Window, fl!("menu-quit")),
    }
}

/// The key map as the menus print it. A menu has room for one key, so the other forms of a key are left out.
pub fn menu_keys(binds: &HashMap<KeyBind, MenuAction>) -> HashMap<KeyBind, MenuAction> {
    let mut shown = cosmic_keylabel::for_menus(binds);
    shown.retain(|kb, a| *a != MenuAction::Shortcuts || !kb.modifiers.contains(&Modifier::Shift));
    shown
}

/// Every key the window answers: the key map, and the keys handled outside it.
pub fn shortcuts() -> Vec<Section<Group>> {
    let mut sections = cosmic_keylabel::sections(&keybinds(), describe);
    if let Some(s) = sections.iter_mut().find(|s| s.group == Group::Snippets) {
        s.rows.push(Row {
            label: fl!("shortcuts-change-insert"),
            keys: vec!["Alt+Enter".to_string()],
        });
    }
    let outside = [
        (fl!("shortcuts-rows"), "↑, ↓, Home, End"),
        (fl!("shortcuts-tab"), "Tab, Shift+Tab"),
        (fl!("shortcuts-escape"), "Esc"),
    ];
    if let Some(s) = sections.iter_mut().find(|s| s.group == Group::Moving) {
        s.rows.extend(outside.map(|(label, key)| Row {
            label,
            keys: vec![key.to_string()],
        }));
    }
    sections
}

fn row<'a>(label: String, value: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    // The value keeps its width and a long label wraps.
    widget::settings::item_row(vec![
        widget::text::body(label).width(Length::Fill).into(),
        value.into(),
    ])
    .align_y(cosmic::iced::Alignment::Center)
    .into()
}

fn shortcuts_view<'a>() -> Element<'a, Message> {
    let sections = shortcuts()
        .into_iter()
        .map(|s| {
            let title = match s.group {
                Group::Snippets => fl!("shortcuts-snippets"),
                Group::Moving => fl!("shortcuts-moving"),
                Group::Window => fl!("shortcuts-window"),
            };
            s.rows
                .into_iter()
                .fold(widget::settings::section().title(title), |section, r| {
                    section.add(row(r.label, widget::text::body(r.keys.join(", "))))
                })
                .into()
        })
        .collect();
    widget::settings::view_column(sections).into()
}

fn settings_view(app: &App) -> Element<'_, Message> {
    let key = keys::KEY_LABEL;
    let value: Element<'_, Message> = match app.shortcut {
        keys::State::Ours => widget::row::with_capacity(2)
            .spacing(cosmic::theme::spacing().space_xs)
            .align_y(cosmic::iced::Alignment::Center)
            .push(widget::text::body(key))
            .push(widget::button::standard(fl!("turn-off")).on_press(Message::ShortcutOff))
            .into(),
        keys::State::Free => widget::button::standard(fl!("set-up"))
            .on_press(Message::OfferSetUp)
            .into(),
        keys::State::Taken => widget::text::body(fl!("shortcut-taken", key = key)).into(),
    };
    let expand = widget::toggler(app.config.expand).on_toggle(Message::Expand);
    widget::settings::view_column(vec![
        widget::settings::section()
            .add(row(fl!("expand-abbreviations"), expand))
            .add(row(fl!("search-shortcut"), value))
            .into(),
    ])
    .into()
}

pub fn about() -> About {
    About::default()
        .name(fl!("app-title"))
        .icon(widget::icon::from_name(crate::APP_ID))
        .version(env!("CARGO_PKG_VERSION"))
        .author(AUTHOR)
        .comments(fl!("about-comments"))
        .license("GPL-3.0-or-later")
        .license_url("https://spdx.org/licenses/GPL-3.0-or-later.html")
        .links([
            (fl!("repository"), env!("CARGO_PKG_REPOSITORY").to_string()),
            (
                fl!("send-feedback"),
                feedback_link("shorthand", env!("CARGO_PKG_VERSION")),
            ),
        ])
}

pub fn drawer(app: &App, which: Drawer) -> drawer::Drawer<'_, Message> {
    let with = |content| drawer::drawer(content, fl!("close"), Message::CloseDrawer);
    match which {
        Drawer::Settings => with(settings_view(app)).title(fl!("settings-title")),
        Drawer::Shortcuts => with(shortcuts_view()).title(fl!("shortcuts-title")),
        Drawer::About => with(widget::about(&app.about, |url| {
            Message::Open(url.to_string())
        })),
    }
}
