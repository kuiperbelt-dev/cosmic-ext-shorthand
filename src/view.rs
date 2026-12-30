//! What the window shows.

use cosmic::iced::advanced::text::highlighter;
use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::keyboard::{Key, key::Named};
use cosmic::iced::widget::text_editor::Binding;
use cosmic::iced::widget::{rich_text, span, text_editor};
use cosmic::iced::{Alignment, Background, Border, Color, Length, Padding, Point, window};
use cosmic::theme::spacing;
use cosmic::widget::button::Style;
use cosmic::widget::menu::{Item, ItemHeight, ItemWidth};
use cosmic::widget::text_input::StyleSheet as _;
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, Theme, theme};
use cosmic_ext_parts::{list_head, search, sidebar};
use shorthand_core::check::{
    Overlap, Same, after_word, expands, letters, overlap, same, too_short,
};
use shorthand_core::render::{Shown, one_line, plain, preview};
use shorthand_core::search::fold;
use shorthand_core::transfer;
use shorthand_core::{Dates, Library, Piece, Snippet};

use crate::app::{App, GroupAction, MenuAction, Message, RowAction, WIDE};
use crate::{chips, fl, tokens};

const SIDEBAR_W: f32 = 200.0;
const LIST_W: f32 = 300.0;
const ABBREVIATION_W: f32 = 128.0;
const SWITCH_W: f32 = 48.0;
const MENU_WIDTH: u16 = 280;
const BOX_MIN: f32 = 128.0;
/// The editor's width from which the name gets 200 px beside the abbreviation and the switch.
const FIELDS_BESIDE: f32 = 530.0;
/// The gap between the panes and between things in a row.
pub fn gap() -> f32 {
    f32::from(spacing().space_xxs)
}

/// The gap between the rows of a list.
pub fn row_gap() -> f32 {
    f32::from(spacing().space_xxxs)
}

/// The tallest menu of our own.
fn menu_most() -> f32 {
    10.0 * f32::from(spacing().space_l)
}

/// The height of a row that can be clicked and holds lines of text this high.
pub fn row_h(lines: f32) -> f32 {
    f32::from(spacing().space_l).max(lines + 2.0 * gap())
}

/// Where the text box begins in the editor's pane: below the two fields and the line with "Insert".
pub fn box_top() -> f32 {
    let s = spacing();
    // The captions' lines, a one-line box, and the gaps between them.
    let field = 17.0 + f32::from(s.space_xxxs) + 20.0 + 2.0 * gap();
    2.0 * f32::from(s.space_s) + field + f32::from(s.space_l) + gap()
}

fn muted(t: &Theme) -> cosmic::iced::widget::text::Style {
    let mut c: Color = t.current_container().on.into();
    c.a = 0.75;
    cosmic::iced::widget::text::Style {
        color: Some(c),
        ..Default::default()
    }
}

fn disabled(t: &Theme) -> cosmic::iced::widget::text::Style {
    let mut c: Color = t.current_container().on.into();
    c.a = 0.4;
    cosmic::iced::widget::text::Style {
        color: Some(c),
        ..Default::default()
    }
}

fn warning(t: &Theme) -> cosmic::iced::widget::text::Style {
    cosmic::iced::widget::text::Style {
        color: Some(t.cosmic().warning_text_color().into()),
        ..Default::default()
    }
}

pub fn caption<'a>(s: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Element<'a, Message> {
    text::caption(s).class(theme::Text::Custom(muted)).into()
}

/// One line, ending in an ellipsis where it does not fit.
pub fn one<'a>(t: widget::Text<'a, Theme>) -> widget::Text<'a, Theme> {
    t.wrapping(Wrapping::None)
        .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

fn symbol(bytes: &'static [u8], size: u16) -> widget::Icon {
    icon::from_svg_bytes(bytes).symbolic(true).icon().size(size)
}

/// The surface of a pane.
fn pane<'a>(content: impl Into<Element<'a, Message>>) -> widget::Container<'a, Message, Theme> {
    container(content).class(theme::Container::custom(|t| {
        let c = t.cosmic();
        container::Style {
            background: Some(Background::Color(c.primary(false).base.into())),
            text_color: Some(c.primary(false).on.into()),
            icon_color: Some(c.primary(false).on.into()),
            border: Border {
                radius: c.corner_radii.radius_s.into(),
                ..Border::default()
            },
            ..Default::default()
        }
    }))
}

/// A button that looks like what is in it, with a tint when chosen.
pub fn plain_style(chosen: bool) -> theme::Button {
    fn look(t: &Theme, chosen: bool, over: bool, focused: bool) -> Style {
        let c = t.cosmic();
        let mut s = Style::new();
        let mut tint: Color = if chosen {
            c.accent_text_color().into()
        } else {
            c.primary(false).on.into()
        };
        tint.a = match (chosen, over) {
            (true, false) => 0.18,
            (true, true) => 0.24,
            (false, true) => 0.08,
            (false, false) => 0.0,
        };
        s.background = Some(Background::Color(tint));
        s.border_radius = c.corner_radii.radius_s.into();
        s.text_color = Some(c.primary(false).on.into());
        s.icon_color = s.text_color;
        if focused {
            s.border_width = 1.0;
            s.border_color = c.accent_text_color().into();
        }
        s
    }
    theme::Button::Custom {
        active: Box::new(move |focused, t| look(t, chosen, false, focused)),
        disabled: Box::new(move |t| look(t, chosen, false, false)),
        hovered: Box::new(move |focused, t| look(t, chosen, true, focused)),
        pressed: Box::new(move |focused, t| look(t, chosen, true, focused)),
    }
}

/// A field with slightly rounded corners, marked in the warning color when something is wrong with it.
pub fn field_style(warn: bool) -> theme::TextInput {
    type State = fn(&Theme) -> widget::text_input::Appearance;
    let style = move |base: State| {
        Box::new(move |t: &Theme| {
            let mut a = base(t);
            a.border_radius = t.cosmic().corner_radii.radius_s.into();
            if warn {
                a.border_width = 2.0;
                a.border_offset = None;
                a.border_color = t.cosmic().warning_text_color().into();
            }
            a
        })
    };
    theme::TextInput::Custom {
        active: style(|t| t.active(&theme::TextInput::Default)),
        error: style(|t| t.error(&theme::TextInput::Default)),
        hovered: style(|t| t.hovered(&theme::TextInput::Default)),
        focused: style(|t| t.focused(&theme::TextInput::Default)),
        disabled: style(|t| t.disabled(&theme::TextInput::Default)),
    }
}

pub fn header_start(app: &App) -> Vec<Element<'_, Message>> {
    let when = |can: bool, label: String, action: MenuAction| {
        if can {
            Item::Button(label, None, action)
        } else {
            Item::ButtonDisabled(label, None, action)
        }
    };
    let open = app.open.and_then(|id| app.lib.get(id));
    let file = vec![
        Item::Button(fl!("menu-new"), None, MenuAction::New),
        Item::Button(fl!("menu-new-group"), None, MenuAction::NewGroup),
        when(!app.locked, fl!("menu-import"), MenuAction::Import),
        when(
            transfer::any(&app.lib, None),
            fl!("menu-export"),
            MenuAction::Export,
        ),
        Item::Divider,
        Item::Button(fl!("menu-quit"), None, MenuAction::Quit),
    ];
    let edit = vec![
        Item::Button(fl!("menu-undo"), None, MenuAction::Undo),
        when(app.journal.can_redo(), fl!("menu-redo"), MenuAction::Redo),
        Item::Divider,
        Item::Button(fl!("menu-search"), None, MenuAction::Search),
        Item::Divider,
        when(open.is_some(), fl!("menu-rename"), MenuAction::Rename),
        match open {
            Some(s) => Item::CheckBox(fl!("menu-on"), None, s.on, MenuAction::TurnOn),
            None => Item::ButtonDisabled(fl!("menu-on"), None, MenuAction::TurnOn),
        },
        when(
            app.group.is_some(),
            fl!("menu-rename-group"),
            MenuAction::RenameGroup,
        ),
        when(
            app.group.is_some() && transfer::any(&app.lib, app.group),
            fl!("menu-export-group"),
            MenuAction::ExportGroup,
        ),
        when(
            app.group.is_some(),
            fl!("menu-delete-group"),
            MenuAction::DeleteGroup,
        ),
        when(open.is_some(), fl!("menu-delete"), MenuAction::Delete),
    ];
    let shown = if app.room() >= WIDE {
        app.config.sidebar
    } else {
        app.sidebar_over
    };
    let view = vec![
        Item::CheckBox(fl!("menu-sidebar"), None, shown, MenuAction::Sidebar),
        Item::Divider,
        Item::Button(fl!("menu-settings"), None, MenuAction::Settings),
        Item::Button(fl!("menu-shortcuts"), None, MenuAction::Shortcuts),
        Item::Divider,
        Item::Button(fl!("menu-about"), None, MenuAction::About),
    ];
    vec![
        widget::nav_bar_toggle()
            .active(shown)
            .on_toggle(Message::Menu(MenuAction::Sidebar))
            .into(),
        cosmic_ext_parts::named::alone(
            widget::responsive_menu_bar()
                .item_height(ItemHeight::Dynamic(40))
                .item_width(ItemWidth::Uniform(MENU_WIDTH))
                .into_element(
                    app.core_ref(),
                    &app.menu_keys,
                    app.menus.id(),
                    Message::Surface,
                    vec![
                        (fl!("menu-file"), file),
                        (fl!("menu-edit"), edit),
                        (fl!("menu-view"), view),
                    ],
                ),
        ),
    ]
}

fn search_box(app: &App, form: search::Form) -> Element<'_, Message> {
    search::field(
        form,
        app.search_id.clone(),
        fl!("search-snippets"),
        app.query.as_str(),
        Message::Search,
        Message::SearchClear,
    )
}

pub fn header_center(app: &App) -> Vec<Element<'_, Message>> {
    match app.search_form() {
        f @ search::Form::Header(_) if !app.lib.snippets.is_empty() => vec![search_box(app, f)],
        _ => Vec::new(),
    }
}

pub fn header_end(app: &App) -> Vec<Element<'_, Message>> {
    if matches!(app.search_form(), search::Form::Header(_)) || app.lib.snippets.is_empty() {
        return Vec::new();
    }
    vec![search::magnifier(
        fl!("search-tip"),
        Message::Menu(MenuAction::Search),
    )]
}

pub fn group_menu(app: &App, id: u32) -> Vec<widget::menu::Tree<Message>> {
    let none = std::collections::HashMap::<widget::menu::KeyBind, GroupAction>::new();
    widget::menu::items(
        &none,
        vec![
            Item::Button(fl!("menu-rename-group"), None, GroupAction::Rename(id)),
            if transfer::any(&app.lib, Some(id)) {
                Item::Button(fl!("menu-export-group"), None, GroupAction::Export(id))
            } else {
                Item::ButtonDisabled(fl!("menu-export-group"), None, GroupAction::Export(id))
            },
            Item::Button(fl!("menu-delete-group"), None, GroupAction::Delete(id)),
        ],
    )
    .into_iter()
    .filter(|_| app.lib.group(id).is_some())
    .collect()
}

/// The right-click menu of a snippet's row.
fn row_menu(app: &App, s: &Snippet) -> Vec<widget::menu::Tree<Message>> {
    let none = std::collections::HashMap::<widget::menu::KeyBind, RowAction>::new();
    let id = s.id;
    let group = s.group.filter(|g| app.lib.group(*g).is_some());
    let move_to = |to: Option<u32>, name: String| {
        Item::CheckBox(name, None, group == to, RowAction::Move(id, to))
    };
    let mut places: Vec<_> = app
        .lib
        .groups
        .iter()
        .map(|g| move_to(Some(g.id), g.name.clone()))
        .collect();
    places.push(move_to(None, fl!("no-group")));
    widget::menu::items(
        &none,
        vec![
            Item::CheckBox(fl!("menu-on"), None, s.on, RowAction::On(id)),
            Item::Button(fl!("menu-duplicate"), None, RowAction::Duplicate(id)),
            if app.lib.groups.is_empty() {
                Item::ButtonDisabled(fl!("menu-move-to"), None, RowAction::Move(id, None))
            } else {
                Item::Folder(fl!("menu-move-to"), places)
            },
            Item::Divider,
            Item::Button(fl!("menu-delete"), None, RowAction::Delete(id)),
        ],
    )
}

/// `row` with a menu on right-click.
fn with_menu<'a>(
    app: &App,
    row: Element<'a, Message>,
    menu: Vec<widget::menu::Tree<Message>>,
) -> widget::ContextMenu<'a, Message> {
    let mut with = widget::context_menu(row, Some(menu)).on_surface_action(Message::Surface);
    // The menu is a popup of this window; left unset, it names one that is not there.
    with.window_id = app
        .core_ref()
        .main_window_id()
        .unwrap_or(window::Id::RESERVED);
    with
}

fn side(app: &App, over: bool) -> Element<'_, Message> {
    let mut rows: Vec<Element<'_, Message>> = vec![
        sidebar::row(fl!("all"), Message::Go(None))
            .icon("view-list-symbolic")
            .count(app.lib.count(None))
            .open(app.group.is_none())
            .into(),
    ];
    if !app.lib.groups.is_empty() {
        rows.push(sidebar::heading(fl!("groups")));
    }
    for g in &app.lib.groups {
        let row: Element<'_, Message> = sidebar::row(g.name.clone(), Message::Go(Some(g.id)))
            .icon("folder-symbolic")
            .count(app.lib.count(Some(g.id)))
            .open(app.group == Some(g.id))
            .into();
        rows.push(with_menu(app, row, group_menu(app, g.id)).into());
    }
    let add = sidebar::row(fl!("add-group"), Message::NewGroup)
        .icon("list-add-symbolic")
        .into();
    sidebar::panel(rows, Some(add), Length::Fixed(SIDEBAR_W), over)
}

/// What a snippet is called in the list: its name, or else its text.
fn title_and_rest(lib: &Library, dates: &Dates, s: &Snippet) -> (Vec<Shown>, Vec<Shown>) {
    let text = one_line(lib, s, dates);
    if !s.name.trim().is_empty() {
        (vec![Shown::Text(s.name.clone())], text)
    } else if !text.is_empty() {
        (text, Vec::new())
    } else {
        (vec![Shown::Text(fl!("new-snippet"))], Vec::new())
    }
}

/// The words of a row's title.
pub fn title(lib: &Library, dates: &Dates, s: &Snippet) -> String {
    plain(&title_and_rest(lib, dates, s).0)
}

/// What the lists order by.
pub fn title_key(lib: &Library, dates: &Dates, s: &Snippet) -> String {
    fold(&title(lib, dates, s))
}

/// A line of a list, with the names of blanks and choices underlined.
pub fn line<'a, M: 'a>(
    parts: &[Shown],
    size: f32,
    font: cosmic::iced::Font,
) -> cosmic::iced::widget::text::Rich<'a, (), M, Theme> {
    let spans: Vec<_> = parts
        .iter()
        .map(|part| match part {
            Shown::Field(name) => span::<(), _>(name.clone()).underline(true),
            _ => span(plain(std::slice::from_ref(part))),
        })
        .collect();
    rich_text(spans)
        .size(size)
        .font(font)
        .wrapping(Wrapping::None)
        .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

pub fn pill<'a>(abbreviation: &str, chosen: bool) -> widget::Container<'a, Message, Theme> {
    container(one(text::caption(abbreviation.to_string())))
        .padding([2, spacing().space_xxs])
        .class(theme::Container::custom(move |t| {
            let c = t.cosmic();
            let under = if chosen {
                c.background(false).base
            } else {
                c.primary(false).component.base
            };
            container::Style {
                background: Some(Background::Color(under.into())),
                border: Border {
                    radius: c.corner_radii.radius_xl.into(),
                    ..Border::default()
                },
                ..Default::default()
            }
        }))
}

fn warning_icon<'a>() -> Element<'a, Message> {
    container(icon::from_name("dialog-warning-symbolic").size(16))
        .class(theme::Container::custom(|t| container::Style {
            icon_color: Some(t.cosmic().warning_text_color().into()),
            ..Default::default()
        }))
        .into()
}

fn item<'a>(app: &App, s: &Snippet) -> Element<'a, Message> {
    let chosen = app.open == Some(s.id);
    let (title, rest) = title_and_rest(&app.lib, &app.dates, s);
    let height = row_height(&rest);
    let warns = same(&app.lib, s.id).is_some()
        || overlap(&app.lib, s.id).is_some()
        || too_short(s)
        || app.lib.holds_deleted(s.id);
    let top = row::with_capacity(4)
        .spacing(gap())
        .align_y(Alignment::Center)
        .push(line(&title, 14.0, cosmic::font::semibold()).width(Length::Fill))
        .push_maybe(warns.then(warning_icon))
        .push_maybe((!s.on).then(|| caption(fl!("off"))))
        .push_maybe((!s.abbreviation.is_empty()).then(|| pill(&s.abbreviation, chosen)));
    let content = column::with_capacity(2).push(top).push_maybe(
        (!rest.is_empty())
            .then(|| container(line(&rest, 12.0, cosmic::font::default())).class(faded())),
    );
    let row = button::custom(content)
        .padding([spacing().space_xxs, spacing().space_xs])
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .class(plain_style(chosen))
        .on_press(Message::Select(s.id));
    with_menu(app, row.into(), row_menu(app, s))
        .on_open(Message::RowMenu(s.id))
        .into()
}

fn faded<'a>() -> theme::Container<'a> {
    theme::Container::custom(|t| container::Style {
        text_color: muted(t).color,
        ..Default::default()
    })
}

fn row_height(rest: &[Shown]) -> f32 {
    row_h(if rest.is_empty() { 20.0 } else { 38.0 })
}

/// Where the open snippet's row begins and ends in the list, the list's margin included.
pub fn row_place(app: &App) -> Option<(f32, f32)> {
    let mut top = 0.0;
    for s in app.listed() {
        let height = row_height(&title_and_rest(&app.lib, &app.dates, s).1);
        if app.open == Some(s.id) {
            return Some((top, top + height + 2.0 * gap()));
        }
        top += height + row_gap();
    }
    None
}

fn list(app: &App, width: Length) -> Element<'_, Message> {
    let listed = app.listed();
    let body: Element<'_, Message> = if listed.is_empty() {
        let words = if app.query.is_empty() {
            fl!("no-snippets")
        } else {
            fl!("no-results")
        };
        container(caption(words))
            .padding(spacing().space_s)
            .center_x(Length::Fill)
            .into()
    } else {
        let items: Vec<Element<'_, Message>> = listed.iter().map(|s| item(app, s)).collect();
        let rows = column::with_children(items).spacing(row_gap());
        widget::scrollable(container(rows).padding(gap()))
            .id(app.list_id.clone())
            .on_scroll(|v| Message::ListScrolled(v.absolute_offset().y, v.bounds().height))
            .height(Length::Fill)
            .into()
    };
    let mut c = column::with_capacity(3);
    if app.search_form() == search::Form::Line {
        c = c.push(container(search_box(app, search::Form::Line)).padding([
            gap(),
            gap(),
            0.0,
            gap(),
        ]));
    }
    let group = app.group.and_then(|id| app.lib.group(id));
    let title = if app.query.trim().is_empty() {
        group.map_or_else(|| fl!("all"), |g| g.name.clone())
    } else {
        fl!("results")
    };
    let new = list_head::new_button(fl!("new"), Some(Message::Menu(MenuAction::New)));
    // The title stands over the rows' words.
    c = c.push(container(list_head::view(title, Some(new))).padding([
        gap(),
        gap(),
        0.0,
        2.0 * gap() + row_gap(),
    ]));
    pane(c.push(cosmic_ext_parts::named::alone(body)))
        .width(width)
        .height(Length::Fill)
        .into()
}

pub fn labeled<'a>(
    label: String,
    control: impl Into<Element<'a, Message>>,
) -> widget::Column<'a, Message, Theme> {
    column::with_capacity(2)
        .spacing(spacing().space_xxxs)
        .push(caption(label))
        .push(control.into())
}

/// The line under the abbreviation when it is in another's way, with a way to that one.
fn conflict<'a>(app: &App, id: u32) -> Option<Element<'a, Message>> {
    let (words, other) = match same(&app.lib, id) {
        Some(Same::Theirs(o)) => {
            let name = plain(&title_and_rest(&app.lib, &app.dates, o).0);
            (fl!("already-used", name = name), o)
        }
        Some(Same::Mine(o)) => {
            let name = plain(&title_and_rest(&app.lib, &app.dates, o).0);
            (fl!("also-used", name = name), o)
        }
        None => match overlap(&app.lib, id)? {
            Overlap::Cuts(o) => {
                let abbreviation = o.abbreviation.clone();
                (fl!("cuts", abbreviation = abbreviation), o)
            }
            Overlap::CutBy(o) => {
                let abbreviation = o.abbreviation.clone();
                (fl!("cut-by", abbreviation = abbreviation), o)
            }
        },
    };
    let name = plain(&title_and_rest(&app.lib, &app.dates, other).0);
    let shows = container(text::caption(fl!("show", name = name))).center_y(Length::Fill);
    let link = button::custom(shows)
        .padding(0)
        .height(Length::Fixed(f32::from(spacing().space_l)))
        .class(theme::Button::Link)
        .on_press(Message::Select(other.id));
    let column = column::with_capacity(2)
        .push(text::caption(words).class(theme::Text::Custom(warning)))
        .push(link);
    Some(
        row::with_capacity(2)
            .spacing(gap())
            .push(warning_icon())
            .push(column.width(Length::Fill))
            .into(),
    )
}

/// A switch inside a button: the button takes the keyboard, which the switch cannot.
pub fn switch_button<'a>(
    on: bool,
    id: widget::Id,
    press: Message,
    toggle: fn(bool) -> Message,
) -> Element<'a, Message> {
    let height = f32::from(spacing().space_l);
    button::custom(container(widget::toggler(on).on_toggle(toggle)).center_y(Length::Fill))
        .id(id)
        .padding([0, spacing().space_xxxs])
        .height(Length::Fixed(height))
        .class(plain_style(false))
        .on_press(press)
        .into()
}

/// The names of the fields, the abbreviation and the switch.
fn fields<'a>(app: &'a App, s: &'a Snippet) -> Element<'a, Message> {
    let name = labeled(
        fl!("name-optional"),
        widget::text_input("", s.name.as_str())
            .id(app.name_id.clone())
            .on_input(Message::Name)
            .style(field_style(false)),
    )
    .width(Length::Fill);
    let warns = same(&app.lib, s.id).is_some() || overlap(&app.lib, s.id).is_some();
    let abbreviation = widget::text_input("", s.abbreviation.as_str())
        .id(app.abbreviation_id.clone())
        .on_input(Message::Abbreviation)
        .style(field_style(warns || too_short(s)));
    let switch = labeled(
        fl!("on"),
        // A button around the switch takes the keyboard, which the switch cannot.
        switch_button(s.on, app.switch_id.clone(), Message::On(!s.on), Message::On),
    );
    let width = if warns { 200.0 } else { ABBREVIATION_W };
    // Counted with the widest abbreviation, so the fields don't move while one is typed.
    let sidebar = if app.has_sidebar_beside() {
        SIDEBAR_W + gap()
    } else {
        0.0
    };
    let pane = app.room() - sidebar - LIST_W - gap();
    let wide = app.has_two_panes() && pane >= FIELDS_BESIDE;
    let abbreviation = labeled(fl!("abbreviation"), abbreviation).width(if wide {
        Length::Fixed(width)
    } else {
        Length::Fill
    });
    let message = conflict(app, s.id);
    let fields: Element<'a, Message> = if wide {
        row::with_capacity(3)
            .spacing(spacing().space_s)
            .push(name)
            .push(abbreviation)
            .push(switch)
            .into()
    } else {
        column::with_capacity(2)
            .spacing(spacing().space_xs)
            .push(name)
            .push(
                row::with_capacity(2)
                    .spacing(spacing().space_s)
                    .push(abbreviation)
                    .push(switch),
            )
            .into()
    };
    // In line with the abbreviation, and as far as the switch goes.
    let below = |e: Element<'a, Message>| {
        let room = if wide {
            // The switch with the room around it.
            Length::Fixed(width + f32::from(spacing().space_s) + SWITCH_W + 2.0 * row_gap())
        } else {
            Length::Fill
        };
        container(container(e).width(room))
            .width(Length::Fill)
            .align_x(Alignment::End)
    };
    let mut c = column::with_capacity(3).spacing(gap()).push(fields);
    if too_short(s) {
        let words = text::caption(fl!("too-short")).class(theme::Text::Custom(warning));
        c = c.push(below(words.into()));
    }
    if let Some(m) = message {
        c = c.push(below(m));
    }
    let shadowed = matches!(same(&app.lib, s.id), Some(Same::Theirs(_)));
    if let Some(abbreviation) = letters(s).filter(|_| app.config.expand) {
        if after_word(abbreviation) {
            c = c.push(below(caption(fl!("after-word"))));
        } else if !shadowed {
            let words = fl!("type-anywhere", abbreviation = abbreviation);
            c = c.push(below(caption(words)));
        }
    }
    c.into()
}

fn menu_entry<'a>(
    glyph: &'static [u8],
    label: String,
    m: Option<Message>,
    marked: bool,
) -> Element<'a, Message> {
    let off = m.is_none();
    let words = text::body(label);
    let words = if off {
        words.class(theme::Text::Custom(disabled))
    } else {
        words
    };
    let line = row::with_capacity(2)
        .spacing(spacing().space_xs)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .push(symbol(glyph, 16))
        .push(words);
    button::custom(line)
        .padding([0, spacing().space_xs])
        .width(Length::Fill)
        .height(Length::Fixed(f32::from(spacing().space_l)))
        .class(plain_style(marked))
        .on_press_maybe(m)
        .into()
}

fn menu_divider<'a>() -> Element<'a, Message> {
    container(widget::divider::horizontal::default())
        .padding([spacing().space_xxxs, spacing().space_xxs])
        .into()
}

/// One entry of the Insert menu: its picture, its words, and what it does. None: it cannot be used now.
type Entry = (&'static [u8], String, Option<Message>);

pub fn insert_entries(app: &App) -> [Entry; 7] {
    let other = (!app.offered("").is_empty()).then_some(Message::AskSnippet);
    [
        (
            include_bytes!("../res/icons/date.svg"),
            fl!("insert-date"),
            Some(Message::AskDate),
        ),
        (
            include_bytes!("../res/icons/time.svg"),
            fl!("insert-time"),
            Some(Message::Insert(Piece::Time)),
        ),
        (
            include_bytes!("../res/icons/clipboard.svg"),
            fl!("insert-clipboard"),
            Some(Message::Insert(Piece::Clipboard)),
        ),
        (
            include_bytes!("../res/icons/snippet.svg"),
            fl!("insert-snippet"),
            other,
        ),
        (
            include_bytes!("../res/icons/blank.svg"),
            fl!("insert-blank"),
            Some(Message::AskBlank),
        ),
        (
            include_bytes!("../res/icons/choice.svg"),
            fl!("insert-choice"),
            Some(Message::AskChoice),
        ),
        (
            include_bytes!("../res/icons/cursor.svg"),
            fl!("insert-cursor"),
            Some(Message::Insert(Piece::Cursor)),
        ),
    ]
}

/// A menu that hangs on its button, `at` from the button's corner.
fn hanging<'a>(
    button: impl Into<Element<'a, Message>>,
    entries: Option<widget::Column<'a, Message, Theme>>,
    width: f32,
    at: Point,
    close: Message,
) -> Element<'a, Message> {
    let mut popover = widget::popover(button).position(widget::popover::Position::Point(at));
    if let Some(entries) = entries {
        let menu = container(widget::scrollable(entries.padding(spacing().space_xxs)))
            .max_height(menu_most())
            .width(Length::Fixed(width))
            .class(theme::Container::Dropdown);
        popover = popover
            // A press on the menu between its entries does not close it.
            .popup(widget::mouse_area(menu).on_press(Message::None))
            .on_close(close);
    }
    popover.into()
}

fn insert_button<'a>(app: &App) -> Element<'a, Message> {
    let toggle = button::standard(fl!("insert"))
        .id(app.insert_id.clone())
        .trailing_icon(icon::from_name("pan-down-symbolic").size(16))
        .on_press(Message::InsertMenu(!app.insert_open));
    let entries = app.insert_open.then(|| {
        let mut list = column::with_capacity(9);
        for (i, (glyph, label, m)) in insert_entries(app).into_iter().enumerate() {
            // Lines part what comes from elsewhere, what is asked for, and the cursor's place.
            if i == 4 || i == 6 {
                list = list.push(menu_divider());
            }
            list = list.push(menu_entry(glyph, label, m, app.menu_mark == Some(i)));
        }
        list
    });
    // Its right edge under the button's, which is its word and arrow and the padding beside them.
    let s = spacing();
    let button = 56.0 + 2.0 * f32::from(s.space_s);
    let at = Point::new(button - 220.0, f32::from(s.space_l) + gap());
    hanging(toggle, entries, 220.0, at, Message::InsertMenu(false))
}

/// The open snippet's group, and the list to choose another from.
fn group_button<'a>(app: &'a App) -> Element<'a, Message> {
    let chosen = app.group_index();
    let name = app.group_names.get(chosen).cloned().unwrap_or_default();
    let toggle = button::standard(name)
        .id(app.group_id.clone())
        .trailing_icon(icon::from_name("pan-down-symbolic").size(16))
        .on_press(Message::GroupMenu(!app.group_open));
    let marked = app.menu_mark.unwrap_or(chosen);
    let entries = app.group_open.then(|| {
        let rows = app.group_names.iter().enumerate().map(|(i, name)| {
            button::custom(one(text::body(name.clone())).height(Length::Fill).center())
                .padding([0, spacing().space_xs])
                .width(Length::Fill)
                .height(Length::Fixed(f32::from(spacing().space_l)))
                .class(plain_style(i == marked))
                .on_press(Message::SetGroup(i))
                .into()
        });
        column::with_children(rows.collect::<Vec<_>>())
    });
    let rows = app.group_names.len() as f32 * f32::from(spacing().space_l);
    let height = (rows + 2.0 * gap()).min(menu_most());
    let at = Point::new(0.0, -height - row_gap());
    hanging(toggle, entries, 220.0, at, Message::GroupMenu(false))
}

/// A box of several lines, outlined as the one-line boxes are.
pub fn box_style(t: &Theme, status: text_editor::Status) -> text_editor::Style {
    let c = t.cosmic();
    let focused = matches!(status, text_editor::Status::Focused { .. });
    text_editor::Style {
        background: Background::Color(c.background(false).base.into()),
        border: Border {
            radius: c.corner_radii.radius_s.into(),
            width: if focused { 2.0 } else { 1.0 },
            color: if focused {
                c.accent_text_color().into()
            } else {
                c.primary(false).component.divider.into()
            },
        },
        placeholder: c.primary(false).on.into(),
        value: c.primary(false).on.into(),
        selection: {
            let mut s: Color = c.accent_color().into();
            s.a = 0.4;
            s
        },
    }
}

fn text_box<'a>(app: &'a App) -> Element<'a, Message> {
    let text = app.editor.content.text();
    // The snippets in the text that are no more.
    let gone: Vec<u32> = app
        .editor
        .pieces()
        .into_iter()
        .filter_map(|p| match p {
            Piece::Snippet(id) => app.lib.get(id).is_none().then_some(id),
            _ => None,
        })
        .collect();
    let editor = text_editor(&app.editor.content)
        .id(app.editor_id.clone())
        .on_action(Message::Edit)
        .size(chips::SIZE)
        .line_height(cosmic::iced::widget::text::LineHeight::Absolute(
            chips::LINE.into(),
        ))
        .padding(chips::PAD)
        .min_height(BOX_MIN)
        .height(Length::Shrink)
        .wrapping(Wrapping::Word)
        .key_binding(|press| {
            let change = press.modifiers.alt()
                && press.key == Key::Named(Named::Enter)
                && matches!(press.status, text_editor::Status::Focused { .. });
            if change {
                Some(Binding::Custom(Message::ChangeInsert))
            } else {
                Binding::from_key_press(press)
            }
        })
        .style(|t: &Theme, status| {
            let mut style = box_style(t, status);
            // The chips are drawn under the text, so the editor's own fill lets them through.
            style.background = Background::Color(Color::TRANSPARENT);
            style
        })
        .highlight_with::<Marks>(gone.clone(), |gone, t: &Theme| highlighter::Format {
            color: Some(if *gone {
                t.cosmic().warning_text_color().into()
            } else {
                t.cosmic().accent_text_color().into()
            }),
            font: None,
        });
    let filled = container(chips::chips(
        text,
        gone,
        editor,
        app.box_width.clone(),
        Message::ChipClicked,
    ))
    .class(theme::Container::custom(|t| {
        let c = t.cosmic();
        container::Style {
            background: Some(Background::Color(c.background(false).base.into())),
            border: Border {
                radius: c.corner_radii.radius_s.into(),
                ..Border::default()
            },
            ..Default::default()
        }
    }));
    filled.width(Length::Fill).into()
}

/// Gives the words on the chips the accent color.
struct Marks {
    gone: Vec<u32>,
    line: usize,
}

impl cosmic::iced::advanced::text::Highlighter for Marks {
    type Settings = Vec<u32>;
    /// Whether the marker is a deleted snippet's.
    type Highlight = bool;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, bool)>;

    fn new(gone: &Vec<u32>) -> Marks {
        Marks {
            gone: gone.clone(),
            line: 0,
        }
    }

    fn update(&mut self, gone: &Vec<u32>) {
        self.gone = gone.clone();
        self.line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.line += 1;
        tokens::spans(line)
            .into_iter()
            .map(|(r, _)| {
                let gone = tokens::is_one_of(&line[r.clone()], &self.gone);
                (r, gone)
            })
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

fn preview_box<'a>(app: &App, s: &Snippet) -> Element<'a, Message> {
    let t = theme::active();
    let c = t.cosmic();
    let accent: Color = c.accent_text_color().into();
    let mut faded: Color = c.primary(false).on.into();
    faded.a = 0.75;
    let spans: Vec<_> = preview(&app.lib, s, &app.dates)
        .into_iter()
        .map(|shown| match shown {
            Shown::Text(t) => span::<(), _>(t),
            Shown::Clipboard => span(fl!("what-you-copied")).color(faded).underline(true),
            Shown::Field(name) => span(name).color(faded).underline(true),
            // A thin bar where the cursor will be.
            Shown::Cursor => span("\u{200a}").background(accent),
        })
        .collect();
    let words = rich_text(spans)
        .size(14)
        .line_height(cosmic::iced::widget::text::LineHeight::Absolute(
            22.0.into(),
        ))
        .width(Length::Fill)
        .on_link_click(|()| Message::None);
    container(words)
        .padding(spacing().space_xs)
        .width(Length::Fill)
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            container::Style {
                background: Some(Background::Color(c.primary(false).component.base.into())),
                border: Border {
                    radius: c.corner_radii.radius_s.into(),
                    ..Border::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

fn editor<'a>(app: &'a App, s: &'a Snippet) -> Element<'a, Message> {
    let wide = app.has_two_panes();
    let s_ = spacing();
    let (side, top) = if wide {
        (s_.space_m, s_.space_s)
    } else {
        (s_.space_s, s_.space_xs)
    };
    let (side, top) = (f32::from(side), f32::from(top));
    let mut body = column::with_capacity(5).spacing(if wide { s_.space_s } else { s_.space_xs });
    if !wide {
        let back = app
            .group
            .and_then(|g| app.lib.group(g))
            .map_or_else(|| fl!("back-all"), |g| g.name.clone());
        body = body.push(
            button::text(back)
                .leading_icon(icon::from_name("go-previous-symbolic").size(16))
                .padding(0)
                .on_press(Message::Back),
        );
    }
    let head = row::with_capacity(2)
        .align_y(Alignment::Center)
        .push(container(caption(fl!("text"))).width(Length::Fill))
        .push(insert_button(app));
    body = body
        .push(fields(app, s))
        .push(
            column::with_capacity(2)
                .spacing(gap())
                .push(head)
                .push(text_box(app)),
        )
        .push_maybe(
            s.text
                .iter()
                .any(|p| !matches!(p, Piece::Text(_) | Piece::Other(_)))
                .then(|| labeled(fl!("preview"), preview_box(app, s))),
        );
    let body = widget::scrollable(container(body).padding(Padding {
        top,
        bottom: top,
        left: side,
        right: side,
    }))
    .id(app.pane_id.clone())
    .on_scroll(|v| Message::PaneScrolled(v.absolute_offset().y, v.bounds().height))
    .height(Length::Fill);
    let foot = row::with_capacity(4)
        .spacing(gap())
        .align_y(Alignment::Center)
        .padding(Padding {
            top: gap(),
            bottom: top,
            left: side,
            right: side,
        })
        .push(caption(fl!("group")))
        .push(group_button(app))
        .push(widget::space::horizontal().width(Length::Fill))
        .push(
            button::standard(fl!("delete"))
                .id(app.delete_id.clone())
                .leading_icon(icon::from_name("edit-delete-symbolic").size(16))
                .on_press(Message::Delete(s.id)),
        );
    pane(
        column::with_capacity(2)
            .push(cosmic_ext_parts::named::alone(body))
            .push(foot),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn empty_page<'a>(app: &App) -> Element<'a, Message> {
    // The shared empty page takes a system icon only; this one is the app's own.
    let body = column::with_capacity(5)
        .spacing(spacing().space_xs)
        .align_x(Alignment::Center)
        .max_width(520.0)
        .push(symbol(include_bytes!("../res/icons/snippet.svg"), 64))
        .push(text::title3(fl!("empty-title")).align_x(Alignment::Center))
        .push(
            text::body(fl!("empty-line"))
                .class(theme::Text::Custom(muted))
                .align_x(Alignment::Center),
        )
        .push(
            text::caption(fl!("empty-private"))
                .class(theme::Text::Custom(muted))
                .align_x(Alignment::Center),
        )
        .push(
            row::with_capacity(2)
                .spacing(gap())
                .push(
                    button::standard(fl!("menu-import"))
                        .on_press_maybe((!app.locked).then_some(Message::Menu(MenuAction::Import))),
                )
                .push(
                    button::suggested(fl!("new-snippet"))
                        .leading_icon(icon::from_name("list-add-symbolic").size(16))
                        .on_press(Message::Menu(MenuAction::New)),
                ),
        );
    pane(
        container(body)
            .center(Length::Fill)
            .padding(spacing().space_m),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// A line above the bottom edge: words, and what to do about them.
fn bar<'a>(warns: bool, words: String, buttons: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut line = row::with_capacity(4)
        .spacing(spacing().space_xs)
        .align_y(Alignment::Center);
    if warns {
        line = line.push(warning_icon());
    }
    line = line.push(text::body(words).width(Length::Fill));
    for b in buttons {
        line = line.push(b);
    }
    pane(line)
        .padding(Padding {
            top: gap(),
            bottom: gap(),
            left: f32::from(spacing().space_s),
            right: gap(),
        })
        .width(Length::Fill)
        .center_y(Length::Shrink)
        .into()
}

fn bars(app: &App) -> Vec<Element<'_, Message>> {
    let mut bars = Vec::new();
    if !app.config.expand {
        let on = button::standard(fl!("turn-on")).on_press(Message::Expand(true));
        bars.push(bar(false, fl!("expanding-off"), vec![on.into()]));
    }
    if app.locked {
        bars.push(bar(true, fl!("locked"), Vec::new()));
    } else if app.save_failed {
        bars.push(bar(true, fl!("save-failed"), Vec::new()));
    }
    if let Some(file) = &app.damaged {
        let file = file.clone();
        bars.push(bar(true, fl!("damaged", file = file), Vec::new()));
    }
    if app.typing.keyboard_off {
        bars.push(bar(true, fl!("keyboard-off"), Vec::new()));
    } else if app.config.expand
        && app.typing.blocked
        && app.lib.snippets.iter().any(|s| expands(&app.lib, s))
    {
        bars.push(bar(true, fl!("blocked"), Vec::new()));
    }
    if app.shows_offer() {
        let key = crate::keys::KEY_LABEL;
        bars.push(bar(
            false,
            fl!("offer", key = key),
            vec![
                button::standard(fl!("not-now"))
                    .on_press(Message::OfferNotNow)
                    .into(),
                button::suggested(fl!("set-up"))
                    .on_press(Message::OfferSetUp)
                    .into(),
            ],
        ));
    }
    bars
}

pub fn content(app: &App) -> Element<'_, Message> {
    let open = app.open.and_then(|id| app.lib.get(id));
    let mut panes = row::with_capacity(3).spacing(gap()).height(Length::Fill);
    panes = panes.push(cosmic_ext_parts::named::alone(container(
        if app.has_sidebar_beside() {
            side(app, false)
        } else {
            widget::space::horizontal().width(0).into()
        },
    )));
    if app.lib.snippets.is_empty() {
        panes = panes.push(empty_page(app));
    } else if app.has_two_panes() {
        panes = panes.push(list(app, Length::Fixed(LIST_W)));
        panes = panes.push(match open {
            Some(s) => editor(app, s),
            None => pane(widget::space::horizontal())
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        });
    } else {
        panes = panes.push(match open.filter(|_| app.in_editor) {
            Some(s) => editor(app, s),
            None => list(app, Length::Fill),
        });
    }
    let mut all = column::with_capacity(4).spacing(gap()).push(panes);
    for b in bars(app) {
        all = all.push(b);
    }
    let base = container(all).padding(Padding {
        bottom: gap(),
        ..Padding::ZERO
    });
    // The stack is there without the overlay too, so the content keeps its place in it.
    let mut layers = cosmic::iced::widget::stack([base.into()]);
    if app.sidebar_over && app.room() < WIDE {
        let rest = widget::mouse_area(
            widget::space::horizontal()
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::Menu(MenuAction::Sidebar));
        layers = layers.push(row::with_capacity(2).push(side(app, true)).push(rest));
    }
    layers.into()
}
