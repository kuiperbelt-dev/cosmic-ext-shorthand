//! The window: what it keeps and what it answers to.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cosmic::app::{Core, Task};
use cosmic::iced::advanced::widget::{operate, operation::focusable};
use cosmic::iced::keyboard::{self, Key, Modifiers, key::Named};
use cosmic::iced::widget::operation::{focus, focus_next, focus_previous, is_focused};
use cosmic::iced::widget::text_editor::{Action as EditorAction, Content};
use cosmic::iced::{Event as IcedEvent, Subscription, event, window};
use cosmic::widget::about::About;
use cosmic::widget::menu::{self, KeyBind};
use cosmic::widget::toaster::{Toast, ToastId, Toasts};
use cosmic::{Element, widget};
use cosmic_ext_parts::menus::Menus;
use cosmic_ext_parts::{drawer, search};
use cosmic_ext_typing::client::Client;
use cosmic_ext_typing::proto::{Ask, Line};
use shorthand_core::check::expands;
use shorthand_core::store::{self, Problem};
use shorthand_core::transfer::{self, Added, Merged};
use shorthand_core::{Blank, DateFormat, Dated, Dates, Library, Piece, Snippet, Unit};

use crate::dialogs::{Dialog, Editing, When, lines_of, shift};
use crate::editor::{self, Changed, Editor};
use crate::help::Drawer;
use crate::journal::{Change, Journal};
use crate::settings::Config;
use crate::{dialogs, fl, keys, view};

/// The width at which the list and the editor are still useful beside a drawer.
pub const BESIDE_DRAWER: f32 = 740.0;
/// From this width on the list and the editor stand side by side.
pub const TWO_PANES: f32 = 640.0;
/// From this width on the sidebar stands beside them; below it lies over them.
pub const WIDE: f32 = 850.0;
const UNDO_LASTS: Duration = Duration::from_secs(15);
/// Changes are saved once the typing pauses.
const PAUSE: Duration = Duration::from_millis(300);

/// What a start of the program asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Show,
}

impl std::fmt::Display for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("show")
    }
}

/// The command line in the form the single-instance hand-over wants.
#[derive(Clone, Debug, Default)]
pub struct Cli {
    pub command: Option<Command>,
    /// The number of the snippet to show.
    pub args: Vec<String>,
}

impl cosmic::app::CosmicFlags for Cli {
    type SubCommand = Command;
    type Args = Vec<String>;

    fn action(&self) -> Option<&Command> {
        self.command.as_ref()
    }

    fn args(&self) -> Vec<&str> {
        self.args.iter().map(String::as_str).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MenuAction {
    New,
    NewGroup,
    Import,
    Export,
    ExportGroup,
    Quit,
    Undo,
    Redo,
    Search,
    TurnOn,
    Rename,
    RenameGroup,
    DeleteGroup,
    Delete,
    Sidebar,
    Settings,
    Shortcuts,
    About,
}

impl menu::Action for MenuAction {
    type Message = Message;

    fn message(&self) -> Message {
        Message::Menu(*self)
    }
}

/// The right-click menu of a group's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupAction {
    Rename(u32),
    Export(u32),
    Delete(u32),
}

impl menu::Action for GroupAction {
    type Message = Message;

    fn message(&self) -> Message {
        match *self {
            GroupAction::Rename(id) => Message::RenameGroup(id),
            GroupAction::Export(id) => Message::Export(Some(id)),
            GroupAction::Delete(id) => Message::DeleteGroup(id),
        }
    }
}

pub fn keybinds() -> HashMap<KeyBind, MenuAction> {
    use menu::key_bind::Modifier::Ctrl;
    let ch = |c: &str| Key::Character(c.into());
    let mut m = HashMap::new();
    let mut bind = |modifiers: Vec<menu::key_bind::Modifier>, key: Key, a: MenuAction| {
        m.insert(KeyBind { modifiers, key }, a);
    };
    bind(vec![Ctrl], ch("n"), MenuAction::New);
    bind(vec![Ctrl], ch("q"), MenuAction::Quit);
    bind(vec![Ctrl], ch("z"), MenuAction::Undo);
    bind(
        vec![Ctrl, menu::key_bind::Modifier::Shift],
        ch("z"),
        MenuAction::Redo,
    );
    bind(vec![Ctrl], ch("f"), MenuAction::Search);
    bind(vec![], Key::Named(Named::F2), MenuAction::Rename);
    bind(vec![], Key::Named(Named::Delete), MenuAction::Delete);
    bind(vec![], Key::Named(Named::F9), MenuAction::Sidebar);
    bind(vec![Ctrl], ch(","), MenuAction::Settings);
    for kb in cosmic_keylabel::help_binds() {
        m.insert(kb, MenuAction::Shortcuts);
    }
    m
}

/// The right-click menu of a snippet's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    On(u32),
    Duplicate(u32),
    Move(u32, Option<u32>),
    Delete(u32),
}

impl menu::Action for RowAction {
    type Message = Message;

    fn message(&self) -> Message {
        Message::Row(*self)
    }
}

/// The window's own connection to the typing service.
#[derive(Clone)]
pub struct Link(Arc<Client>);

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link")
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    None,
    Menu(MenuAction),
    Surface(cosmic::surface::Action<Message>),
    Key {
        key: Key,
        physical: keyboard::key::Physical,
        modifiers: Modifiers,
        repeat: bool,
        captured: bool,
    },
    Focus(bool),
    Go(Option<u32>),
    Select(u32),
    /// The menu of this snippet's row opened.
    RowMenu(u32),
    Row(RowAction),
    Back,
    Search(String),
    SearchClear,
    FocusSearch,
    Name(String),
    Abbreviation(String),
    On(bool),
    Edit(EditorAction),
    PaneScrolled(f32, f32),
    ListScrolled(f32, f32),
    InsertMenu(bool),
    Insert(Piece),
    /// The marker at these columns of a line was clicked.
    ChipClicked(usize, Range<usize>),
    /// Change the insert at the text cursor.
    ChangeInsert,
    /// Open the dialog of the marker here, once the text has let go of the keyboard.
    OpenChip(usize, Range<usize>),
    ShowOffered,
    AskDate,
    AskSnippet,
    SnippetChoice(u32),
    AskBlank,
    AskChoice,
    ChoiceEdit(EditorAction),
    DateChoice(DateFormat),
    DateWhen(usize),
    DateNumber(String),
    DateUnit(usize),
    DialogInput(String),
    BlankDefault(String),
    BlankLines(bool),
    DialogOk,
    DialogCancel,
    SetGroup(usize),
    Delete(u32),
    NewGroup,
    RenameGroup(u32),
    DeleteGroup(u32),
    /// Asks where to write a group, or everything.
    Export(Option<u32>),
    /// Whether the file was written.
    Exported(bool),
    /// What was in the chosen file.
    Imported(Result<Box<Library>, Problem>),
    Undo(u64),
    /// The newest change is taken back, or made again.
    StepBack,
    StepForward,
    GroupMenu(bool),
    ListKey(Named),
    /// Tab, with the control that had the keyboard.
    TabFrom(Option<widget::Id>, bool),
    /// From the search box into the found snippet's text.
    IntoText,
    FocusOn(widget::Id),
    FocusAll(widget::Id),
    Space(bool),
    Save(u64),
    /// Switches all expanding on or off.
    Expand(bool),
    OfferSetUp,
    OfferNotNow,
    ShortcutOff,
    Connected(Link),
    Disconnected,
    Blocked(bool),
    KeyboardOff,
    CloseToast(ToastId),
    CloseDrawer,
    Open(String),
}

/// Why snippets would not expand although they are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Typing {
    pub blocked: bool,
    pub keyboard_off: bool,
}

pub struct App {
    core: Core,
    pub lib: Library,
    file: PathBuf,
    /// The file holds what would be lost: nothing is written.
    pub locked: bool,
    /// The name a damaged file was kept under.
    pub damaged: Option<String>,
    pub save_failed: bool,
    pub config: Config,
    pub dates: Dates,
    /// The group whose snippets are listed; none for all.
    pub group: Option<u32>,
    pub open: Option<u32>,
    /// Each snippet's place in the list. One without a place is new and stands at the top.
    places: HashMap<u32, usize>,
    pub editor: Editor,
    pub journal: Journal,
    /// The messages that offer a step's Undo, by its number.
    offered_undo: Vec<(u64, Rc<Cell<Option<ToastId>>>)>,
    pub group_open: bool,
    /// The entry the keyboard is on in the open Insert or group menu.
    pub menu_mark: Option<usize>,
    pub insert_id: widget::Id,
    pub switch_id: widget::Id,
    pub group_id: widget::Id,
    pub delete_id: widget::Id,
    pub choices_id: widget::Id,
    pub lines_id: widget::Id,
    /// The list of snippets to insert.
    pub offered_id: cosmic::iced::widget::Id,
    pub query: String,
    pub search_open: bool,
    pub window: (f32, f32),
    pub sidebar_over: bool,
    /// A narrow window shows the open snippet in place of the list.
    pub in_editor: bool,
    pub drawer: Option<Drawer>,
    pub dialog: Option<Dialog>,
    /// Set while the open dialog changes a marker rather than inserting one.
    pub editing: Option<Editing>,
    pub insert_open: bool,
    pub about: About,
    pub toasts: Toasts<Message>,
    pub menus: Menus<Message>,
    keybinds: HashMap<KeyBind, MenuAction>,
    pub menu_keys: HashMap<KeyBind, MenuAction>,
    /// Counts changes; only the last one's pause saves.
    tick: u64,
    unsaved: bool,
    link: Option<Link>,
    focused: bool,
    pub typing: Typing,
    pub shortcut: keys::State,
    pub group_names: Vec<String>,
    /// The entries of the date dialog's two lists, in the order of `When::ALL` and `Unit::ALL`.
    pub when_names: [String; 3],
    pub unit_names: [String; 3],
    /// The box of the choice dialog.
    pub choices: Content,
    pub search_id: widget::Id,
    pub name_id: widget::Id,
    pub abbreviation_id: widget::Id,
    pub list_id: widget::Id,
    /// How far the list is scrolled, and how tall it is.
    list: (f32, f32),
    pub editor_id: widget::Id,
    pub dialog_id: widget::Id,
    pub pane_id: widget::Id,
    /// How far the editor's pane is scrolled, and how tall it is.
    pane: (f32, f32),
    /// The width of the editor's box, as it was laid out.
    pub box_width: Rc<Cell<f32>>,
}

fn after(wait: Duration, m: Message) -> Task<Message> {
    cosmic::task::future(async move {
        tokio::time::sleep(wait).await;
        m
    })
}

fn paths() -> Option<cosmic_shortcuts::Paths> {
    cosmic_shortcuts::Paths::from_env()
}

fn shortcut_state() -> keys::State {
    paths().map_or(keys::State::Taken, |p| keys::state(&p, &keys::command()))
}

/// Starts `serve` if abbreviations are on, a snippet expands and no `serve` runs.
fn ensure_serving(lib: &Library, config: &Config) {
    // The lock is given back at once: it only tells whether one is there.
    if config.expand
        && lib.snippets.iter().any(|s| expands(lib, s))
        && crate::claim("serve").is_some()
    {
        crate::start(&["serve"]);
    }
}

impl App {
    pub fn core_ref(&self) -> &Core {
        &self.core
    }

    /// The width the sidebar, list and editor have: the window's, less a drawer that stands beside them.
    pub fn room(&self) -> f32 {
        drawer::content_room(self.window.0, BESIDE_DRAWER, self.drawer.is_some())
    }

    pub fn has_two_panes(&self) -> bool {
        self.room() >= TWO_PANES
    }

    pub fn has_sidebar_beside(&self) -> bool {
        self.config.sidebar && self.room() >= WIDE
    }

    pub fn search_form(&self) -> search::Form {
        search::form(self.window.0, self.search_open || !self.query.is_empty())
    }

    /// The snippets that can go into the open one: all but itself and those that hold it. `query` narrows them.
    pub fn offered(&self, query: &str) -> Vec<&Snippet> {
        let Some(open) = self.open else {
            return Vec::new();
        };
        let found = if query.trim().is_empty() {
            self.lib.snippets.iter().collect()
        } else {
            shorthand_core::search::search(&self.lib, query, &self.dates)
        };
        found
            .into_iter()
            .filter(|s| !self.lib.holds(s.id, open) && !s.is_untouched())
            .collect()
    }

    pub fn any_expands(&self) -> bool {
        self.lib.snippets.iter().any(|s| expands(&self.lib, s))
    }

    /// Whether typing expands anything at all: what the connection to the typing service is for.
    fn expanding(&self) -> bool {
        self.config.expand && self.any_expands()
    }

    /// The snippets the list shows: those of the group, or what the search finds among all.
    pub fn listed(&self) -> Vec<&Snippet> {
        if self.query.trim().is_empty() {
            let mut listed: Vec<&Snippet> = self
                .lib
                .snippets
                .iter()
                .filter(|s| self.group.is_none() || s.group == self.group)
                .collect();
            listed.sort_by_key(|s| self.places.get(&s.id));
            listed
        } else {
            shorthand_core::search::search(&self.lib, &self.query, &self.dates)
        }
    }

    pub fn shows_offer(&self) -> bool {
        !self.config.offer_answered && self.shortcut == keys::State::Free && self.any_expands()
    }

    /// Puts the list in the order of the titles. It stays until another snippet is opened, or the list changes, so
    /// nothing moves while a title is being written.
    fn order(&mut self) {
        let mut titles: Vec<(String, u32)> = self
            .lib
            .snippets
            .iter()
            .map(|s| (view::title_key(&self.lib, &self.dates, s), s.id))
            .collect();
        titles.sort_by(|a, b| a.0.cmp(&b.0));
        self.places = titles.into_iter().map(|(_, id)| id).zip(0..).collect();
    }

    fn save_now(&mut self) {
        self.unsaved = false;
        if self.locked {
            return;
        }
        match store::save(&self.file, &self.lib) {
            Ok(()) => {
                self.save_failed = false;
                ensure_serving(&self.lib, &self.config);
            }
            Err(e) => {
                if !self.save_failed {
                    cosmic_ext_log::error!(
                        "snippets-save-failed",
                        "The snippets could not be saved: {:?}",
                        e.kind()
                    );
                }
                self.save_failed = true;
            }
        }
    }

    fn changed(&mut self) -> Task<Message> {
        self.unsaved = true;
        self.tick += 1;
        after(PAUSE, Message::Save(self.tick))
    }

    fn save_config(&mut self) {
        self.config.window = (self.window.0 as u32, self.window.1 as u32);
        self.config.group = self.group;
        self.config.open = self.open;
        self.config.save();
    }

    /// Takes away the open snippet if nothing was put into it.
    fn drop_untouched(&mut self, but: Option<u32>) {
        let Some(id) = self.open.filter(|id| Some(*id) != but) else {
            return;
        };
        if self.lib.get(id).is_some_and(Snippet::is_untouched) {
            self.lib.remove(id);
            self.journal.forget(id);
            self.save_now();
        }
    }

    fn show(&mut self, id: Option<u32>) {
        self.drop_untouched(id);
        if id != self.open {
            self.order();
        }
        self.open = id.filter(|id| self.lib.get(*id).is_some());
        self.load_editor();
        if self.editor.of.is_some() {
            self.journal.end_step();
        }
        self.insert_open = false;
        self.group_open = false;
        // The pane is drawn anew and starts at its top.
        self.pane.0 = 0.0;
    }

    fn load_editor(&mut self) {
        let text = self
            .open
            .and_then(|id| self.lib.get(id))
            .map(|s| &s.text[..]);
        let (lib, dates) = (&self.lib, &self.dates);
        self.editor = Editor::new(text.unwrap_or_default(), |p| editor::label(p, lib, dates));
        self.editor.of = self.open;
    }

    /// Keeps the open snippet one that is listed.
    fn follow_list(&mut self) {
        let listed: Vec<u32> = self.listed().iter().map(|s| s.id).collect();
        if !self.open.is_some_and(|id| listed.contains(&id)) {
            self.show(listed.first().copied());
        }
        if self.open.is_none() {
            self.in_editor = false;
        }
    }

    fn groups_changed(&mut self) {
        self.group_names = std::iter::once(fl!("no-group"))
            .chain(self.lib.groups.iter().map(|g| g.name.clone()))
            .collect();
    }

    fn go(&mut self, group: Option<u32>) {
        self.sidebar_over = false;
        self.in_editor = false;
        self.query.clear();
        self.search_open = false;
        self.group = group.filter(|g| self.lib.group(*g).is_some());
        self.order();
        self.follow_list();
    }

    /// Back from the results to the list. The open snippet stays open, in "All" when the group does not have it.
    fn end_search(&mut self) {
        let searched = !self.query.is_empty();
        self.query.clear();
        if searched
            && let Some(s) = self.open.and_then(|id| self.lib.get(id))
            && self.group.is_some()
            && s.group != self.group
        {
            self.group = None;
        }
        self.order();
        self.follow_list();
    }

    fn new_snippet(&mut self) -> Task<Message> {
        self.drop_untouched(None);
        self.query.clear();
        self.search_open = false;
        self.sidebar_over = false;
        let id = self.lib.add(self.group);
        self.show(Some(id));
        self.places.remove(&id);
        self.in_editor = true;
        self.save_now();
        // The box has to be drawn before it can take the keyboard.
        let abbreviation = self.abbreviation_id.clone();
        let scroll = self.follow_row();
        Task::batch([
            scroll,
            after(Duration::from_millis(30), Message::None),
            widget::text_input::focus(abbreviation.clone()),
            widget::text_input::move_cursor_to_end(abbreviation),
        ])
    }

    fn edit_open(&mut self, change: impl FnOnce(&mut Snippet)) -> Task<Message> {
        match self.open.and_then(|id| self.lib.get_mut(id)) {
            Some(s) => {
                change(s);
                self.changed()
            }
            None => Task::none(),
        }
    }

    /// Notes a change to the open snippet's text, and saves it once the typing pauses.
    fn text_changed(&mut self, changed: Changed) -> Task<Message> {
        let Some(id) = self.open else {
            return Task::none();
        };
        if changed.first {
            self.journal.end_step();
        }
        let back = Change::Text {
            id,
            pieces: changed.before,
            cursor: changed.cursor,
        };
        self.journal.note_typed(back, Instant::now());
        if changed.last {
            self.journal.end_step();
        }
        let pieces = self.editor.pieces();
        self.edit_open(|s| s.text = pieces)
    }

    /// Changes a field of the open snippet, noting what `back` takes from it.
    fn change_field(&mut self, typed: bool, new: Change) -> Task<Message> {
        let Some(back) = new
            .clone()
            .apply(&mut self.lib, self.editor.content.cursor())
        else {
            return Task::none();
        };
        let same = match (&new, &back) {
            (Change::Name { name: a, .. }, Change::Name { name: b, .. }) => a == b,
            (
                Change::Abbreviation {
                    abbreviation: a, ..
                },
                Change::Abbreviation {
                    abbreviation: b, ..
                },
            ) => a == b,
            (Change::Group { group: a, .. }, Change::Group { group: b, .. }) => a == b,
            (Change::On { on: a, .. }, Change::On { on: b, .. }) => a == b,
            _ => false,
        };
        if same {
            return Task::none();
        }
        if typed {
            self.journal.note_typed(back, Instant::now());
        } else {
            self.journal.note(back);
        }
        self.changed()
    }

    fn undo_toast(&mut self, text: String, serial: u64) -> Task<Message> {
        let name = Rc::new(Cell::new(None));
        self.offered_undo.push((serial, name.clone()));
        self.toasts
            .push(
                Toast::new(text)
                    .action(fl!("undo"), move |toast| {
                        name.set(Some(toast));
                        Message::Undo(serial)
                    })
                    .duration(UNDO_LASTS),
            )
            .map(cosmic::Action::App)
    }

    /// Takes the open snippet's place with the next one listed, `listed` being what was listed with it.
    fn select_after(&mut self, id: u32, listed: Vec<u32>) {
        let next = next_of(listed, id);
        self.open = None;
        self.show(next);
        self.in_editor = false;
    }

    fn delete(&mut self, id: u32) -> Task<Message> {
        let listed: Vec<u32> = self.listed().iter().map(|s| s.id).collect();
        // Those that have it in their text, also through others.
        let users: Vec<String> = self
            .lib
            .snippets
            .iter()
            .filter(|s| s.id != id && self.lib.holds(s.id, id))
            .map(|s| view::title(&self.lib, &self.dates, s))
            .collect();
        let Some((at, snippet)) = self.lib.remove(id) else {
            return Task::none();
        };
        self.select_after(id, listed);
        self.save_now();
        if snippet.is_untouched() {
            self.journal.forget(id);
            return Task::none();
        }
        let scroll = self.follow_row();
        let text = match &users[..] {
            [] => fl!("toast-deleted"),
            [name] => fl!("toast-deleted-used", name = name.as_str()),
            _ => fl!("toast-deleted-used-many", count = users.len()),
        };
        let serial = self.journal.note(Change::Restore {
            at,
            snippet: Box::new(snippet),
        });
        let toast = self.undo_toast(text, serial);
        Task::batch([scroll, toast])
    }

    /// Puts a snippet in another group. Where its row leaves the list with that, the next one is opened.
    fn move_to(&mut self, id: u32, group: Option<u32>) -> Task<Message> {
        let listed: Vec<u32> = self.listed().iter().map(|s| s.id).collect();
        let Some(s) = self.lib.get_mut(id) else {
            return Task::none();
        };
        let was = s.group;
        if was == group {
            return Task::none();
        }
        s.group = group;
        let serial = self.journal.note(Change::Group { id, group: was });
        self.save_now();
        if self.group.is_none() || !self.query.trim().is_empty() {
            return Task::none();
        }
        let next = next_of(listed, id);
        if self.open == Some(id) {
            self.show(next);
            self.in_editor &= next.is_some();
        }
        let text = match group.and_then(|g| self.lib.group(g)) {
            Some(g) => fl!("toast-moved", group = g.name.as_str()),
            None => fl!("toast-ungrouped"),
        };
        let toast = self.undo_toast(text, serial);
        Task::batch([self.follow_row(), toast])
    }

    fn duplicate(&mut self, id: u32) -> Task<Message> {
        let Some(mut copy) = self.lib.get(id).cloned() else {
            return Task::none();
        };
        copy.id = self.lib.add(copy.group);
        copy.abbreviation.clear();
        if !copy.name.trim().is_empty() {
            copy.name = fl!("name-of-copy", name = copy.name.as_str());
        }
        let new = copy.id;
        if let Some(s) = self.lib.get_mut(new) {
            *s = copy;
        }
        self.show(Some(new));
        self.journal.note(Change::Remove { id: new });
        self.save_now();
        self.follow_row()
    }

    fn on_row(&mut self, action: RowAction) -> Task<Message> {
        let (RowAction::On(id)
        | RowAction::Duplicate(id)
        | RowAction::Move(id, _)
        | RowAction::Delete(id)) = action;
        if self.lib.get(id).is_none() {
            return Task::none();
        }
        match action {
            RowAction::On(_) => {
                self.show(Some(id));
                let on = self.lib.get(id).is_some_and(|s| s.on);
                self.update_inner(Message::On(!on))
            }
            RowAction::Duplicate(_) => self.duplicate(id),
            RowAction::Move(_, group) => self.move_to(id, group),
            RowAction::Delete(_) => self.delete(id),
        }
    }

    fn delete_group(&mut self, id: u32) -> Task<Message> {
        let Some((at, group, members)) = self.lib.remove_group(id) else {
            return Task::none();
        };
        if self.group == Some(id) {
            self.group = None;
        }
        self.groups_changed();
        self.follow_list();
        self.save_now();
        let serial = self
            .journal
            .note(Change::RestoreGroup { at, group, members });
        self.undo_toast(fl!("toast-group-deleted"), serial)
    }

    fn toast(&mut self, text: String) -> Task<Message> {
        self.toasts.push(Toast::new(text)).map(cosmic::Action::App)
    }

    fn export(&mut self, group: Option<u32>) -> Task<Message> {
        if !transfer::any(&self.lib, group) {
            return Task::none();
        }
        let name = match group.and_then(|g| self.lib.group(g)) {
            Some(g) => g.name.clone(),
            None => fl!("export-name"),
        };
        let library = transfer::export(&self.lib, group);
        let asked = crate::transfer::export(transfer::file_name(&name), library);
        cosmic::task::future(async move { asked.await.map_or(Message::None, Message::Exported) })
    }

    fn ask_import(&mut self) -> Task<Message> {
        cosmic::task::future(async {
            let read = crate::transfer::import().await;
            read.map_or(Message::None, |r| Message::Imported(r.map(Box::new)))
        })
    }

    /// Adds what a file holds, as one step.
    fn import(&mut self, read: Result<Box<Library>, Problem>) -> Task<Message> {
        if self.locked {
            return Task::none();
        }
        let from = match read {
            Ok(from) => from,
            Err(problem) => {
                cosmic_ext_log::error!("import-failed", "Nothing was imported: {problem:?}");
                return self.toast(match problem {
                    Problem::Damaged => fl!("toast-import-other"),
                    Problem::Newer => fl!("toast-import-newer"),
                    Problem::Io(_) => fl!("toast-import-unreadable"),
                });
            }
        };
        let Merged { added, left_out } = transfer::merge(&mut self.lib, &from);
        let count = added.snippets.len();
        let text = match (count, left_out) {
            (0, here) => fl!("toast-already-here", count = here),
            (_, 0) => fl!("toast-imported", count = count),
            (_, here) => fl!("toast-imported-some", count = count, here = here),
        };
        if added.is_empty() {
            return self.toast(text);
        }
        self.groups_changed();
        self.show_imported(&added);
        self.save_now();
        let serial = self.journal.note(Change::TakeOut(added));
        let scroll = self.follow_row();
        Task::batch([scroll, self.undo_toast(text, serial)])
    }

    /// Lists everything, with what came in at the top and the first of it open.
    fn show_imported(&mut self, added: &Added) {
        let Some(first) = added.snippets.first().copied() else {
            return;
        };
        self.query.clear();
        self.search_open = false;
        self.sidebar_over = false;
        self.in_editor = false;
        self.group = None;
        self.show(Some(first));
        // Without a place they stand at the top, in the order of the file.
        for id in &added.snippets {
            self.places.remove(id);
        }
    }

    /// Takes a step back, or makes one again, and shows what changed.
    fn step(&mut self, back: bool, serial: Option<u64>) -> Task<Message> {
        let (serial, change) = if back {
            let taken = match serial {
                Some(n) => self.journal.take(n),
                None => self.journal.pop_undo(),
            };
            match taken {
                Some((n, change)) => (Some(n), change),
                None => return Task::none(),
            }
        } else {
            match self.journal.pop_redo() {
                Some(change) => (None, change),
                None => return Task::none(),
            }
        };
        if let Some(at) = self
            .offered_undo
            .iter()
            .position(|(n, _)| Some(*n) == serial)
            && let Some(toast) = self.offered_undo.remove(at).1.get()
        {
            self.toasts.remove(toast);
        }
        let id = change.snippet();
        let cursor = match &change {
            Change::Text { cursor, .. } => Some(*cursor),
            _ => None,
        };
        let restored = matches!(change, Change::Restore { .. });
        let imports = matches!(change, Change::PutIn(_));
        let unimports = matches!(change, Change::TakeOut(_));
        let listed: Vec<u32> = self.listed().iter().map(|s| s.id).collect();
        let Some(reverse) = change.apply(&mut self.lib, self.editor.content.cursor()) else {
            return Task::none();
        };
        let imported = match &reverse {
            Change::TakeOut(added) if imports => Some(added.clone()),
            _ => None,
        };
        if back {
            self.journal.taken_back(reverse);
        } else {
            self.journal.made_again(reverse);
        }
        self.groups_changed();
        if self.group.is_some_and(|g| self.lib.group(g).is_none()) {
            self.group = None;
        }
        match id.map(|id| (id, self.lib.get(id).map(|s| s.group))) {
            Some((id, Some(group))) => {
                if self.group.is_some() && self.group != group {
                    self.group = if restored { None } else { group };
                }
                if !self.listed().iter().any(|s| s.id == id) {
                    self.query.clear();
                    self.search_open = false;
                }
                if self.open == Some(id) {
                    if cursor.is_some() {
                        self.load_editor();
                    }
                } else {
                    self.show(Some(id));
                }
                if let Some(cursor) = cursor {
                    self.editor.content.move_to(cursor);
                }
            }
            Some((id, None)) if self.open == Some(id) => self.select_after(id, listed),
            _ => self.follow_list(),
        }
        if let Some(added) = imported {
            self.show_imported(&added);
        } else if unimports {
            // Its text may hold one of those that went.
            self.load_editor();
        }
        self.save_now();
        Task::batch([self.follow_row(), self.follow_cursor()])
    }

    /// Sends `then` unless one of these text fields has the keyboard.
    fn unless_in(&self, fields: &[&widget::Id], then: Message) -> Task<Message> {
        let asked = fields.iter().map(|id| is_focused((*id).clone()));
        cosmic::iced::Task::batch(asked)
            .collect()
            .map(move |focused: Vec<bool>| {
                cosmic::Action::App(if focused.contains(&true) {
                    Message::None
                } else {
                    then.clone()
                })
            })
    }

    /// Sends `then` if this control has the keyboard.
    fn if_in(&self, id: &widget::Id, then: Message) -> Task<Message> {
        is_focused(id.clone())
            .map(move |on| cosmic::Action::App(if on { then.clone() } else { Message::None }))
    }

    fn move_in_list(&mut self, key: Named) -> Task<Message> {
        let listed: Vec<u32> = self.listed().iter().map(|s| s.id).collect();
        let at = self
            .open
            .and_then(|id| listed.iter().position(|x| *x == id));
        let to = match key {
            Named::ArrowUp => at.map(|i| i.saturating_sub(1)),
            Named::ArrowDown => Some(at.map_or(0, |i| i + 1)),
            Named::Home => Some(0),
            Named::End => listed.len().checked_sub(1),
            _ => None,
        };
        if let Some(id) = to.and_then(|i| listed.get(i.min(listed.len().saturating_sub(1)))) {
            self.show(Some(*id));
            return self.follow_row();
        }
        Task::none()
    }

    /// Asks which control has the keyboard, to move it on.
    fn tab(&self, back: bool) -> Task<Message> {
        operate(focusable::find_focused())
            .collect()
            .map(move |found: Vec<widget::Id>| {
                cosmic::Action::App(Message::TabFrom(found.into_iter().next(), back))
            })
    }

    /// Tab goes through the open snippet in this order, which is not the order it is laid out in.
    fn tab_from(&self, from: Option<widget::Id>, back: bool) -> Task<Message> {
        let order = [
            &self.name_id,
            &self.abbreviation_id,
            &self.editor_id,
            &self.insert_id,
            &self.switch_id,
            &self.group_id,
            &self.delete_id,
        ];
        let next = from
            .and_then(|f| order.iter().position(|id| **id == f))
            .and_then(|i| if back { i.checked_sub(1) } else { Some(i + 1) })
            .and_then(|i| order.get(i));
        match next {
            Some(id) => focus((*id).clone()),
            None if back => focus_previous(),
            None => focus_next(),
        }
    }

    /// Gives a field the keyboard, with its text selected, once it is drawn.
    fn select_in(&self, id: &widget::Id) -> Task<Message> {
        after(Duration::from_millis(30), Message::FocusAll(id.clone()))
    }

    /// The keys of the open Insert or group menu.
    fn menu_key(&mut self, key: Named, shift: bool) -> Task<Message> {
        let entries: Vec<Option<Message>> = if self.insert_open {
            view::insert_entries(self)
                .into_iter()
                .map(|(_, _, m)| m)
                .collect()
        } else {
            (0..self.group_names.len())
                .map(|i| Some(Message::SetGroup(i)))
                .collect()
        };
        let down = match key {
            Named::ArrowDown => true,
            Named::ArrowUp => false,
            Named::Tab => !shift,
            Named::Enter => {
                let Some(mark) = self.menu_mark else {
                    // The press that opened the menu.
                    self.menu_mark = Some(if self.insert_open {
                        0
                    } else {
                        self.group_index()
                    });
                    return Task::none();
                };
                return match entries.into_iter().nth(mark).flatten() {
                    Some(m) => self.update_inner(m),
                    None => Task::none(),
                };
            }
            _ => return Task::none(),
        };
        let can: Vec<usize> = (0..entries.len())
            .filter(|i| entries[*i].is_some())
            .collect();
        let at = self
            .menu_mark
            .or_else(|| (!self.insert_open).then(|| self.group_index()))
            .and_then(|m| can.iter().position(|i| *i == m));
        let to = match at {
            Some(i) if down => (i + 1) % can.len(),
            Some(i) => (i + can.len() - 1) % can.len(),
            None if down => 0,
            None => can.len().saturating_sub(1),
        };
        self.menu_mark = can.get(to).copied();
        Task::none()
    }

    /// The open snippet's group, as an entry of the group list.
    pub fn group_index(&self) -> usize {
        self.open
            .and_then(|id| self.lib.get(id))
            .and_then(|s| s.group)
            .and_then(|g| self.lib.groups.iter().position(|x| x.id == g))
            .map_or(0, |i| i + 1)
    }

    /// Opens or closes the Insert or group menu. While one is open, nothing else has the keyboard.
    fn open_menu(&mut self, insert: bool, group: bool) -> Task<Message> {
        self.insert_open = insert;
        self.group_open = group;
        self.menu_mark = None;
        if insert || group {
            operate(focusable::unfocus())
        } else {
            Task::none()
        }
    }

    fn ask_group_name(&mut self, rename: Option<u32>) -> Task<Message> {
        let name = rename
            .and_then(|id| self.lib.group(id))
            .map(|g| g.name.clone())
            .unwrap_or_default();
        self.dialog = Some(Dialog::Group { rename, name });
        Task::batch([
            widget::text_input::focus(self.dialog_id.clone()),
            widget::text_input::select_all(self.dialog_id.clone()),
        ])
    }

    fn dialog_ok(&mut self) -> Task<Message> {
        match self.dialog.take() {
            Some(Dialog::Date {
                format,
                when,
                number,
                unit,
            }) => match shift(when, &number, unit) {
                Some(shift) => {
                    let piece = Piece::Date(Dated { format, shift });
                    return self.update_inner(Message::Insert(piece));
                }
                None => {
                    self.dialog = Some(Dialog::Date {
                        format,
                        when,
                        number,
                        unit,
                    });
                }
            },
            Some(Dialog::Snippet { query, chosen }) => match chosen {
                Some(id) => return self.update_inner(Message::Insert(Piece::Snippet(id))),
                None => self.dialog = Some(Dialog::Snippet { query, chosen }),
            },
            Some(Dialog::Blank(mut blank)) => {
                blank.name = blank.name.trim().to_string();
                if blank.name.is_empty() {
                    self.dialog = Some(Dialog::Blank(blank));
                    return Task::none();
                }
                return self.update_inner(Message::Insert(Piece::Blank(blank)));
            }
            Some(Dialog::Choice { name }) => {
                let of = lines_of(&self.choices.text());
                let name = name.trim().to_string();
                if name.is_empty() || of.len() < 2 {
                    self.dialog = Some(Dialog::Choice { name });
                    return if of.len() < 2 {
                        focus(self.choices_id.clone())
                    } else {
                        Task::none()
                    };
                }
                return self.update_inner(Message::Insert(Piece::Choice { name, of }));
            }
            Some(Dialog::Group { rename, name }) => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    self.dialog = Some(Dialog::Group { rename, name });
                    return Task::none();
                }
                match rename {
                    Some(id) => {
                        if let Some(g) = self.lib.groups.iter_mut().find(|g| g.id == id) {
                            g.name = name;
                        }
                    }
                    None => {
                        let id = self.lib.add_group(&name);
                        self.groups_changed();
                        self.go(Some(id));
                    }
                }
                self.groups_changed();
                self.save_now();
            }
            None => {}
        }
        Task::none()
    }

    fn toggle_drawer(&mut self, d: Drawer) {
        if d == Drawer::Settings {
            self.shortcut = shortcut_state();
        }
        self.drawer = (self.drawer != Some(d)).then_some(d);
    }

    fn set_up_shortcut(&mut self) -> Task<Message> {
        self.config.offer_answered = true;
        let done = paths().map(|p| keys::set_up(&p, &keys::command(), &fl!("app-title")));
        let text = match done {
            Some(Ok(receipt)) => {
                self.config.shortcut_receipt = receipt;
                fl!("toast-shortcut-set")
            }
            other => {
                if let Some(Err(_)) = other {
                    cosmic_ext_log::error!("shortcut-change-failed", "The shortcut was not set");
                }
                fl!("toast-shortcut-failed")
            }
        };
        self.shortcut = shortcut_state();
        self.save_config();
        self.toast(text)
    }

    fn on_menu(&mut self, a: MenuAction) -> Task<Message> {
        match a {
            MenuAction::New => return self.new_snippet(),
            MenuAction::NewGroup => return self.ask_group_name(None),
            MenuAction::Import => return self.ask_import(),
            MenuAction::Export => return self.export(None),
            MenuAction::ExportGroup => {
                if self.group.is_some() {
                    return self.export(self.group);
                }
            }
            MenuAction::Quit => {
                self.leave();
                return cosmic::iced::exit();
            }
            MenuAction::Undo => return self.step(true, None),
            MenuAction::Redo => return self.step(false, None),
            MenuAction::Search => {
                self.in_editor = false;
                if self.search_form() == search::Form::Button {
                    // The box has to be drawn before it can take the keyboard.
                    self.search_open = true;
                    return after(Duration::from_millis(30), Message::FocusSearch);
                }
                return widget::text_input::focus(self.search_id.clone());
            }
            MenuAction::TurnOn => {
                let on = self
                    .open
                    .and_then(|id| self.lib.get(id))
                    .is_some_and(|s| s.on);
                return self.update_inner(Message::On(!on));
            }
            MenuAction::Rename => {
                if self.open.is_some() {
                    self.in_editor = true;
                    return self.select_in(&self.name_id);
                }
            }
            MenuAction::RenameGroup => {
                if self.group.is_some() {
                    return self.ask_group_name(self.group);
                }
            }
            MenuAction::DeleteGroup => {
                if let Some(id) = self.group {
                    return self.delete_group(id);
                }
            }
            MenuAction::Delete => {
                if let Some(id) = self.open {
                    return self.delete(id);
                }
            }
            MenuAction::Sidebar => {
                if self.room() >= WIDE {
                    self.config.sidebar = !self.config.sidebar;
                } else {
                    self.sidebar_over = !self.sidebar_over;
                }
            }
            MenuAction::Settings => self.toggle_drawer(Drawer::Settings),
            MenuAction::Shortcuts => self.toggle_drawer(Drawer::Shortcuts),
            MenuAction::About => self.toggle_drawer(Drawer::About),
        }
        Task::none()
    }

    /// The up and down keys in the list of snippets to insert.
    fn move_choice(&mut self, down: bool) -> Task<Message> {
        let Some(Dialog::Snippet { query, chosen }) = &self.dialog else {
            return Task::none();
        };
        let ids: Vec<u32> = self.offered(query).iter().map(|s| s.id).collect();
        let at = chosen.and_then(|c| ids.iter().position(|i| *i == c));
        let to = match at {
            Some(i) if down => i + 1,
            Some(i) => i.saturating_sub(1),
            None => 0,
        };
        let Some(id) = ids.get(to.min(ids.len().saturating_sub(1))) else {
            return Task::none();
        };
        let id = *id;
        self.update_inner(Message::SnippetChoice(id))
    }

    /// Asks to change a marker. The text lets go of the keyboard first: nothing reaches what lies behind a dialog.
    fn ask_chip(&self, line: usize, columns: Range<usize>) -> Task<Message> {
        match self.editor.chip(line, columns.clone()) {
            Some(_) => operate(focusable::unfocus())
                .chain(cosmic::task::message(Message::OpenChip(line, columns))),
            None => Task::none(),
        }
    }

    /// Opens the dialog a marker was made with, filled with what it holds.
    fn change_chip(&mut self, line: usize, columns: Range<usize>) -> Task<Message> {
        let (Some(snippet), Some(was)) = (self.open, self.editor.chip(line, columns.clone()))
        else {
            return Task::none();
        };
        let field = self.dialog_id.clone();
        let fill = match &was {
            Piece::Date(dated) => {
                let dialog = dialogs::date_of(dated);
                let today = matches!(
                    dialog,
                    Dialog::Date {
                        when: When::Today,
                        ..
                    }
                );
                self.dialog = Some(dialog);
                if today {
                    Task::none()
                } else {
                    self.select_in(&field)
                }
            }
            Piece::Snippet(id) => {
                let chosen = self.lib.get(*id).map(|s| s.id);
                self.dialog = Some(Dialog::Snippet {
                    query: String::new(),
                    chosen,
                });
                // The list has to be drawn before it can scroll.
                Task::batch([
                    widget::text_input::focus(field),
                    after(Duration::from_millis(30), Message::ShowOffered),
                ])
            }
            Piece::Blank(blank) => {
                self.dialog = Some(Dialog::Blank(blank.clone()));
                self.select_in(&field)
            }
            Piece::Choice { name, of } => {
                self.choices = Content::with_text(&of.join("\n"));
                self.dialog = Some(Dialog::Choice { name: name.clone() });
                self.select_in(&field)
            }
            _ => return Task::none(),
        };
        self.editing = Some(Editing {
            snippet,
            line,
            columns,
            was,
        });
        self.insert_open = false;
        self.group_open = false;
        fill
    }

    /// Scrolls the list of snippets to insert so that the chosen one is in view.
    fn show_offered(&self) -> Task<Message> {
        let Some(Dialog::Snippet {
            query,
            chosen: Some(chosen),
        }) = &self.dialog
        else {
            return Task::none();
        };
        let offered = self.offered(query);
        let Some(at) = offered.iter().position(|s| s.id == *chosen) else {
            return Task::none();
        };
        // Rows are alike, so the same way down the list as down its rows keeps the row in view.
        let y = at as f32 / offered.len().saturating_sub(1).max(1) as f32;
        cosmic::iced::widget::operation::snap_to(
            self.offered_id.clone(),
            cosmic::iced::widget::scrollable::RelativeOffset {
                x: None,
                y: Some(y),
            },
        )
    }

    /// Closes a dialog without its action. One that inserts gives the keyboard back to the text.
    fn close_dialog(&mut self) -> Task<Message> {
        self.editing = None;
        match self.dialog.take() {
            Some(Dialog::Group { .. }) | None => Task::none(),
            Some(_) => focus(self.editor_id.clone()),
        }
    }

    /// Escape closes the top thing only.
    fn escape(&mut self, captured: bool) -> Task<Message> {
        if self.menus.escape(captured) {
            return Task::none();
        }
        if self.dialog.is_some() {
            return self.close_dialog();
        } else if self.insert_open {
            self.insert_open = false;
            return focus(self.insert_id.clone());
        } else if self.group_open {
            self.group_open = false;
            return focus(self.group_id.clone());
        } else if self.sidebar_over {
            self.sidebar_over = false;
        } else if self.drawer.is_some() {
            self.drawer = None;
        } else if !self.query.is_empty() || self.search_open {
            return self.update_inner(Message::SearchClear);
        } else if self.in_editor && !self.has_two_panes() {
            self.in_editor = false;
        }
        Task::none()
    }

    fn on_key(
        &mut self,
        key: Key,
        physical: keyboard::key::Physical,
        modifiers: Modifiers,
        repeat: bool,
        captured: bool,
    ) -> Task<Message> {
        if key == Key::Named(Named::Escape) {
            return if repeat {
                Task::none()
            } else {
                self.escape(captured)
            };
        }
        if key == Key::Named(Named::Tab) && !modifiers.control() && !captured {
            return if self.insert_open || self.group_open {
                self.menu_key(Named::Tab, modifiers.shift())
            } else {
                self.tab(modifiers.shift())
            };
        }
        if key == Key::Named(Named::F11) && !repeat {
            return self.core.toggle_maximize(None);
        }
        if self.dialog.is_some() {
            if key == Key::Named(Named::Enter) && !repeat && !captured {
                return self.dialog_ok();
            }
            return match key {
                Key::Named(Named::ArrowUp) => self.move_choice(false),
                Key::Named(Named::ArrowDown) => self.move_choice(true),
                Key::Character(ref c) if c == " " && !captured && !repeat => match &self.dialog {
                    Some(Dialog::Blank(blank)) => {
                        self.if_in(&self.lines_id, Message::BlankLines(!blank.lines))
                    }
                    _ => Task::none(),
                },
                _ => Task::none(),
            };
        }
        if (self.insert_open || self.group_open)
            && modifiers.is_empty()
            && let Key::Named(named @ (Named::ArrowUp | Named::ArrowDown | Named::Enter)) = key
        {
            return if repeat && named == Named::Enter {
                Task::none()
            } else {
                self.menu_key(named, false)
            };
        }
        let bound = self
            .keybinds
            .iter()
            .find(|(kb, _)| kb.matches(modifiers, &key, Some(&physical)))
            .map(|(_, a)| *a);
        if let Some(a) = bound {
            // A text box that took Delete wanted it for its text.
            if repeat || captured && a == MenuAction::Delete {
                return Task::none();
            }
            // A search box keeps undo to itself.
            let fields = [&self.search_id];
            return match a {
                MenuAction::Undo => self.unless_in(&fields, Message::StepBack),
                MenuAction::Redo => self.unless_in(&fields, Message::StepForward),
                _ => self.on_menu(a),
            };
        }
        if !modifiers.is_empty() {
            return Task::none();
        }
        match key {
            Key::Named(Named::Enter) if captured && !repeat => {
                self.if_in(&self.search_id, Message::IntoText)
            }
            Key::Character(ref c) if c == " " && !captured && !repeat => Task::batch([
                self.if_in(&self.switch_id, Message::Space(false)),
                self.if_in(&self.group_id, Message::Space(true)),
            ]),
            Key::Named(named @ (Named::ArrowUp | Named::ArrowDown | Named::Home | Named::End))
                if !captured =>
            {
                // In a field these move the cursor. The search box hands them to the list.
                let fields = [&self.name_id, &self.abbreviation_id, &self.editor_id];
                self.unless_in(&fields, Message::ListKey(named))
            }
            _ => Task::none(),
        }
    }

    /// Scrolls the list so that the open snippet's row is in view.
    fn follow_row(&mut self) -> Task<Message> {
        let (offset, height) = self.list;
        let Some(row) = view::row_place(self) else {
            return Task::none();
        };
        if height <= 0.0 {
            return Task::none();
        }
        let to = if row.0 < offset {
            row.0
        } else if row.1 > offset + height {
            row.1 - height
        } else {
            return Task::none();
        };
        self.list.0 = to;
        cosmic::iced::widget::operation::scroll_to(
            self.list_id.clone(),
            cosmic::iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(to),
            },
        )
    }

    /// Scrolls the editor's pane so that the line with the cursor is in view.
    fn follow_cursor(&mut self) -> Task<Message> {
        let (offset, height) = self.pane;
        if height <= 0.0 {
            return Task::none();
        }
        let line = view::box_top() + self.editor.height_to_cursor(self.box_width.get());
        let top = (line - crate::chips::LINE - crate::chips::PAD).max(0.0);
        let bottom = line + crate::chips::PAD;
        let to = if top < offset {
            top
        } else if bottom > offset + height {
            bottom - height
        } else {
            return Task::none();
        };
        self.pane.0 = to;
        cosmic::iced::widget::operation::scroll_to(
            self.pane_id.clone(),
            cosmic::iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(to),
            },
        )
    }

    fn quiet(&self) {
        // Typing an abbreviation in this window must not expand it.
        if let Some(Link(client)) = &self.link {
            let _ = client.ask(Ask::Quiet { on: self.focused });
        }
    }

    fn leave(&mut self) {
        self.drop_untouched(None);
        if self.unsaved {
            self.save_now();
        }
        self.save_config();
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::None => {}
            Message::Menu(a) => return self.on_menu(a),
            Message::Surface(a) => self.menus.send(a),
            Message::Key {
                key,
                physical,
                modifiers,
                repeat,
                captured,
            } => return self.on_key(key, physical, modifiers, repeat, captured),
            Message::Focus(on) => {
                self.focused = on;
                self.quiet();
                if on {
                    self.dates = Dates::now();
                    self.shortcut = shortcut_state();
                }
            }
            Message::Go(group) => self.go(group),
            Message::Select(id) => {
                self.show(Some(id));
                self.in_editor = true;
                self.sidebar_over = false;
            }
            Message::RowMenu(id) => {
                // The row that was pressed is the chosen one; the list keeps its order under the menu.
                if self.lib.get(id).is_some() && self.open != Some(id) {
                    let places = self.places.clone();
                    self.show(Some(id));
                    self.places = places;
                }
            }
            Message::Row(action) => return self.on_row(action),
            Message::Back => {
                self.in_editor = false;
                // The list is drawn anew and starts at its top.
                self.list.0 = 0.0;
                return self.follow_row();
            }
            Message::Search(q) => {
                self.search_open &= !q.is_empty();
                self.in_editor = false;
                if q.is_empty() {
                    self.end_search();
                } else {
                    self.query = q;
                    self.order();
                    self.follow_list();
                }
            }
            Message::SearchClear => {
                self.search_open = false;
                self.end_search();
            }
            Message::FocusSearch => return widget::text_input::focus(self.search_id.clone()),
            Message::Name(t) => {
                if let Some(id) = self.open {
                    let name = t.replace(['\n', '\r'], " ");
                    return self.change_field(true, Change::Name { id, name });
                }
            }
            Message::Abbreviation(t) => {
                if let Some(id) = self.open {
                    let abbreviation = t.replace(['\n', '\r', '\t'], "");
                    let change = Change::Abbreviation { id, abbreviation };
                    return self.change_field(true, change);
                }
            }
            Message::On(on) => {
                if let Some(id) = self.open {
                    let task = self.change_field(false, Change::On { id, on });
                    self.save_now();
                    return task;
                }
            }
            Message::Edit(action) => {
                let scrolls = matches!(action, EditorAction::Scroll { .. });
                if !scrolls && !action.is_edit() {
                    self.journal.end_step();
                }
                let changed = self.editor.perform(action);
                let follow = if scrolls {
                    Task::none()
                } else {
                    self.follow_cursor()
                };
                if let Some(changed) = changed {
                    return Task::batch([self.text_changed(changed), follow]);
                }
                return follow;
            }
            Message::PaneScrolled(offset, height) => self.pane = (offset, height),
            Message::ListScrolled(offset, height) => self.list = (offset, height),
            Message::InsertMenu(open) => return self.open_menu(open, false),
            Message::GroupMenu(open) => return self.open_menu(false, open),
            Message::Insert(piece) => {
                self.insert_open = false;
                let label = editor::label(&piece, &self.lib, &self.dates);
                let changed = match self.editing.take() {
                    Some(e) if self.open == Some(e.snippet) => self
                        .editor
                        .replace(e.line, e.columns, &e.was, &piece, &label),
                    Some(_) => None,
                    None => self.editor.insert(&piece, &label),
                };
                let save = match changed {
                    Some(changed) => self.text_changed(changed),
                    None => Task::none(),
                };
                return Task::batch([save, self.follow_cursor(), focus(self.editor_id.clone())]);
            }
            Message::ChipClicked(line, columns) => {
                if self.dialog.is_none() {
                    return self.ask_chip(line, columns);
                }
            }
            Message::ChangeInsert => {
                if let Some((line, columns)) = self.editor.chip_at_cursor() {
                    return self.ask_chip(line, columns);
                }
            }
            Message::OpenChip(line, columns) => return self.change_chip(line, columns),
            Message::ShowOffered => return self.show_offered(),
            Message::AskDate => {
                self.insert_open = false;
                self.dialog = Some(Dialog::Date {
                    format: DateFormat::Automatic,
                    when: When::Today,
                    number: "1".into(),
                    unit: Unit::Days,
                });
            }
            Message::AskSnippet => {
                self.insert_open = false;
                let chosen = self.offered("").first().map(|s| s.id);
                self.dialog = Some(Dialog::Snippet {
                    query: String::new(),
                    chosen,
                });
                return widget::text_input::focus(self.dialog_id.clone());
            }
            Message::SnippetChoice(id) => {
                if let Some(Dialog::Snippet { chosen, .. }) = &mut self.dialog {
                    *chosen = Some(id);
                }
            }
            Message::AskBlank => {
                self.insert_open = false;
                self.dialog = Some(Dialog::Blank(Blank::default()));
                return widget::text_input::focus(self.dialog_id.clone());
            }
            Message::AskChoice => {
                self.insert_open = false;
                self.choices = Content::new();
                self.dialog = Some(Dialog::Choice {
                    name: String::new(),
                });
                return widget::text_input::focus(self.dialog_id.clone());
            }
            Message::ChoiceEdit(action) => self.choices.perform(action),
            Message::DateChoice(f) => {
                if let Some(Dialog::Date { format, .. }) = &mut self.dialog {
                    *format = f;
                }
            }
            Message::DateWhen(i) => {
                if let Some(Dialog::Date { when, .. }) = &mut self.dialog {
                    *when = When::ALL[i];
                    if *when != When::Today {
                        return self.select_in(&self.dialog_id);
                    }
                }
            }
            Message::DateNumber(t) => {
                if let Some(Dialog::Date { number, .. }) = &mut self.dialog {
                    *number = t.chars().filter(char::is_ascii_digit).take(3).collect();
                }
            }
            Message::DateUnit(i) => {
                if let Some(Dialog::Date { unit, .. }) = &mut self.dialog {
                    *unit = Unit::ALL[i];
                }
            }
            Message::DialogInput(t) => match &mut self.dialog {
                Some(
                    Dialog::Group { name, .. }
                    | Dialog::Blank(Blank { name, .. })
                    | Dialog::Choice { name },
                ) => *name = t,
                Some(Dialog::Snippet { .. }) => {
                    let first = self.offered(&t).first().map(|s| s.id);
                    self.dialog = Some(Dialog::Snippet {
                        query: t,
                        chosen: first,
                    });
                }
                _ => {}
            },
            Message::BlankDefault(t) => {
                if let Some(Dialog::Blank(blank)) = &mut self.dialog {
                    blank.default = t;
                }
            }
            Message::BlankLines(on) => {
                if let Some(Dialog::Blank(blank)) = &mut self.dialog {
                    blank.lines = on;
                }
            }
            Message::DialogOk => return self.dialog_ok(),
            Message::DialogCancel => return self.close_dialog(),
            Message::SetGroup(i) => {
                let by_menu = std::mem::take(&mut self.group_open);
                let Some(id) = self.open else {
                    return Task::none();
                };
                let group = i
                    .checked_sub(1)
                    .and_then(|i| self.lib.groups.get(i))
                    .map(|g| g.id);
                let task = self.move_to(id, group);
                if by_menu {
                    return Task::batch([task, focus(self.group_id.clone())]);
                }
                return task;
            }
            Message::Delete(id) => return self.delete(id),
            Message::NewGroup => return self.ask_group_name(None),
            Message::RenameGroup(id) => return self.ask_group_name(Some(id)),
            Message::DeleteGroup(id) => return self.delete_group(id),
            Message::Export(group) => return self.export(group),
            Message::Exported(true) => return self.toast(fl!("toast-exported")),
            Message::Exported(false) => return self.toast(fl!("toast-export-failed")),
            Message::Imported(read) => return self.import(read),
            Message::Undo(serial) => return self.step(true, Some(serial)),
            Message::StepBack => return self.step(true, None),
            Message::StepForward => return self.step(false, None),
            Message::ListKey(key) => return self.move_in_list(key),
            Message::TabFrom(from, back) => return self.tab_from(from, back),
            Message::IntoText => {
                if self.open.is_some() {
                    self.in_editor = true;
                    let id = self.editor_id.clone();
                    return after(Duration::from_millis(30), Message::FocusOn(id));
                }
            }
            Message::FocusOn(id) => return focus(id),
            Message::FocusAll(id) => {
                return Task::batch([focus(id.clone()), widget::text_input::select_all(id)]);
            }
            Message::Space(group) => {
                if group {
                    let open = self.open_menu(false, true);
                    self.menu_mark = Some(self.group_index());
                    return open;
                }
                return self.on_menu(MenuAction::TurnOn);
            }
            Message::Save(tick) => {
                if tick == self.tick && self.unsaved {
                    self.save_now();
                }
            }
            Message::Expand(on) => {
                self.config.expand = on;
                self.save_config();
                if on {
                    // `serve` reads the file as it starts.
                    if self.unsaved {
                        self.save_now();
                    }
                    ensure_serving(&self.lib, &self.config);
                }
            }
            Message::OfferSetUp => return self.set_up_shortcut(),
            Message::OfferNotNow => {
                self.config.offer_answered = true;
                self.save_config();
            }
            Message::ShortcutOff => {
                if let Some(p) = paths()
                    && let Err(_) =
                        keys::switch_off(&p, &keys::command(), &self.config.shortcut_receipt)
                {
                    cosmic_ext_log::error!(
                        "shortcut-change-failed",
                        "The shortcut was not removed"
                    );
                }
                self.config.shortcut_receipt.clear();
                self.shortcut = shortcut_state();
                self.save_config();
            }
            Message::Connected(link) => {
                self.link = Some(link);
                self.quiet();
            }
            Message::Disconnected => {
                self.link = None;
                self.typing = Typing::default();
            }
            Message::Blocked(on) => self.typing.blocked = on,
            Message::KeyboardOff => self.typing.keyboard_off = true,
            Message::CloseToast(id) => self.toasts.remove(id),
            Message::CloseDrawer => self.drawer = None,
            Message::Open(url) => {
                if let Ok(mut child) = std::process::Command::new("xdg-open").arg(url).spawn() {
                    std::thread::spawn(move || child.wait());
                }
            }
        }
        Task::none()
    }
}

/// What is chosen when `id` leaves the list: the one after it, or else the last.
fn next_of(listed: Vec<u32>, id: u32) -> Option<u32> {
    let was = listed.iter().position(|x| *x == id).unwrap_or(0);
    let left: Vec<u32> = listed.into_iter().filter(|x| *x != id).collect();
    left.get(was).or(left.last()).copied()
}

/// The window's connection to the typing service, for as long as a snippet is on.
fn typing() -> impl futures::Stream<Item = Message> {
    use futures::{SinkExt, StreamExt};
    cosmic::iced::stream::channel(
        8,
        async |mut out: futures::channel::mpsc::Sender<Message>| {
            loop {
                let (tx, mut rx) = futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let Ok((client, lines)) = Client::open(&crate::typing_program()) else {
                        return;
                    };
                    let client = Arc::new(client);
                    let _ = client.ask(Ask::Watch);
                    let _ = tx.unbounded_send(Message::Connected(Link(client)));
                    for line in lines {
                        let m = match line {
                            Line::Blocked { on } => Message::Blocked(on),
                            Line::KeyboardOff => Message::KeyboardOff,
                            _ => continue,
                        };
                        if tx.unbounded_send(m).is_err() {
                            return;
                        }
                    }
                });
                while let Some(m) = rx.next().await {
                    if out.send(m).await.is_err() {
                        return;
                    }
                }
                if out.send(Message::Disconnected).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        },
    )
}

impl cosmic::Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Cli;
    type Message = Message;
    const APP_ID: &'static str = crate::APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, flags: Cli) -> (Self, Task<Message>) {
        crate::fl::init();
        core.set_header_title(String::new());
        // The sidebar is the app's own. libcosmic keeps 15 px at the left for its navigation bar, even an empty one.
        core.nav_bar_set_toggled(false);
        // Tab is the window's own: see `App::tab_from`.
        core.set_keyboard_nav(false);
        let config = Config::load();
        let file = crate::snippet_file();
        let opened = store::open(&file);
        if opened.locked {
            let why = match store::read(&file) {
                Err(Problem::Newer) => "a newer version wrote it",
                _ => "it cannot be read",
            };
            cosmic_ext_log::warning!(
                "snippet-file-locked",
                "The snippet file is left alone: {why}"
            );
        }
        let damaged = opened
            .set_aside
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let (menus, menu_actions) = Menus::new("shorthand-menu");
        let binds = keybinds();
        let mut app = App {
            core,
            lib: opened.library,
            file,
            locked: opened.locked,
            damaged,
            save_failed: false,
            dates: Dates::now(),
            group: None,
            open: None,
            places: HashMap::new(),
            editor: Editor::new(&[], |_| String::new()),
            journal: Journal::default(),
            offered_undo: Vec::new(),
            group_open: false,
            menu_mark: None,
            insert_id: widget::Id::new("shorthand-insert"),
            switch_id: widget::Id::new("shorthand-switch"),
            group_id: widget::Id::new("shorthand-group"),
            delete_id: widget::Id::new("shorthand-delete"),
            choices_id: widget::Id::new("shorthand-choices"),
            lines_id: widget::Id::new("shorthand-lines"),
            offered_id: cosmic::iced::widget::Id::new("shorthand-offered"),
            query: String::new(),
            search_open: false,
            window: (config.window.0 as f32, config.window.1 as f32),
            sidebar_over: false,
            in_editor: false,
            drawer: None,
            dialog: None,
            editing: None,
            insert_open: false,
            about: crate::help::about(),
            toasts: Toasts::new(Message::CloseToast),
            menus,
            menu_keys: crate::help::menu_keys(&binds),
            keybinds: binds,
            tick: 0,
            unsaved: false,
            link: None,
            focused: true,
            typing: Typing::default(),
            shortcut: shortcut_state(),
            group_names: Vec::new(),
            when_names: [fl!("today"), fl!("later"), fl!("earlier")],
            unit_names: [fl!("days"), fl!("weeks"), fl!("months")],
            choices: Content::new(),
            search_id: widget::Id::new("shorthand-search"),
            name_id: widget::Id::new("shorthand-name"),
            abbreviation_id: widget::Id::new("shorthand-abbreviation"),
            list_id: widget::Id::new("shorthand-list"),
            list: (0.0, 0.0),
            editor_id: widget::Id::new("shorthand-editor"),
            dialog_id: widget::Id::new("shorthand-dialog"),
            pane_id: widget::Id::new("shorthand-pane"),
            pane: (0.0, 0.0),
            box_width: Rc::default(),
            config,
        };
        app.groups_changed();
        app.group = app.config.group.filter(|g| app.lib.group(*g).is_some());
        app.order();
        app.show(app.config.open);
        app.follow_list();
        ensure_serving(&app.lib, &app.config);
        let asked = app.command(flags.command, flags.args);
        (app, Task::batch([menu_actions, asked]))
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        view::header_start(self)
    }

    fn header_center(&self) -> Vec<Element<'_, Message>> {
        view::header_center(self)
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        view::header_end(self)
    }

    fn on_window_resize(&mut self, id: window::Id, width: f32, height: f32) {
        if self.core.main_window_id() == Some(id) {
            self.window = (width, height);
        }
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        self.leave();
        None
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        self.menus.closed(id);
        (self.core.main_window_id() == Some(id)).then_some(Message::Menu(MenuAction::Quit))
    }

    fn dbus_activation(&mut self, msg: cosmic::dbus_activation::Message) -> Task<Message> {
        if let cosmic::dbus_activation::Details::ActivateAction { action, args } = msg.msg
            && action == "show"
        {
            return self.command(Some(Command::Show), args);
        }
        Task::none()
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        self.dialog.as_ref().map(|d| dialogs::view(self, d))
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|e, status, _| {
            let captured = status == event::Status::Captured;
            match e {
                IcedEvent::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat,
                    ..
                }) => {
                    // A character a text box took is not ours.
                    let typed = captured && !modifiers.control() && !matches!(key, Key::Named(_));
                    (!typed).then_some(Message::Key {
                        key,
                        physical: physical_key,
                        modifiers,
                        repeat,
                        captured,
                    })
                }
                IcedEvent::Window(window::Event::Focused) => Some(Message::Focus(true)),
                IcedEvent::Window(window::Event::Unfocused) => Some(Message::Focus(false)),
                _ => None,
            }
        });
        let mut all = vec![events];
        if self.expanding() {
            all.push(Subscription::run(typing));
        }
        Subscription::batch(all)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_inner(message);
        if !self.expanding() {
            self.link = None;
            self.typing = Typing::default();
        }
        task
    }

    fn view(&self) -> Element<'_, Message> {
        drawer::with(
            widget::toaster(&self.toasts, view::content(self)),
            self.drawer.map(|d| crate::help::drawer(self, d)),
            drawer::place(self.window.0, BESIDE_DRAWER),
        )
    }
}

impl App {
    fn command(&mut self, command: Option<Command>, args: Vec<String>) -> Task<Message> {
        if command == Some(Command::Show)
            && let Some(id) = args.first().and_then(|a| a.parse().ok())
        {
            // It may have been made by hand meanwhile.
            if self.lib.get(id).is_some() {
                self.go(None);
                self.show(Some(id));
                self.in_editor = true;
            }
        }
        Task::none()
    }
}
