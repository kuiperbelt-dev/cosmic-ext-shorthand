//! The dialogs of the window: what each one holds, and how it looks.

use cosmic::iced::widget::text_editor;
use cosmic::iced::{Alignment, Border, Length, Padding, window};
use cosmic::widget::{self, button, column, container, row, text};
use cosmic::{Element, theme};
use shorthand_core::{DateFormat, Dates, Shift, Unit};

use crate::app::{App, Message};
use crate::editor::title;
use crate::fl;
use crate::view::{GAP, ROW_GAP, box_style, caption, field_style, labeled, one, pill, plain_style};

/// The words to choose from, as written one on each line. Empty lines are dropped.
pub fn lines_of(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Which way from today a date in the dialog is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Today,
    Later,
    Earlier,
}

impl When {
    pub const ALL: [When; 3] = [When::Today, When::Later, When::Earlier];
}

/// The distance the date dialog asks for. None: the number is missing.
pub fn shift(when: When, number: &str, unit: Unit) -> Option<Option<Shift>> {
    if when == When::Today {
        return Some(None);
    }
    let n = number
        .parse::<i32>()
        .ok()
        .filter(|n| (1..=999).contains(n))?;
    let add = if when == When::Earlier { -n } else { n };
    Some(Some(Shift { add, unit }))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Date {
        format: DateFormat,
        when: When,
        /// How far, as typed. Not used for today.
        number: String,
        unit: Unit,
    },
    /// Another snippet to put into the open one.
    Snippet {
        query: String,
        chosen: Option<u32>,
    },
    Blank {
        name: String,
    },
    /// The words to choose from are in `App::choices`, one on each line.
    Choice {
        name: String,
    },
    /// The name of a new group, or of the one with this number.
    Group {
        rename: Option<u32>,
        name: String,
    },
}

fn date_row<'a>(dates: &Dates, format: DateFormat, chosen: DateFormat) -> Element<'a, Message> {
    let on = format == chosen;
    let example = dates.format(format);
    let (label, extra) = if format == DateFormat::Automatic {
        (fl!("automatic"), Some(example))
    } else {
        (example, None)
    };
    let dot = container(widget::space::horizontal().width(18).height(18)).class(
        theme::Container::custom(move |t| {
            let c = t.cosmic();
            let (width, color) = if on {
                (5.0, c.accent_text_color())
            } else {
                (1.5, c.primary(false).on)
            };
            container::Style {
                border: Border {
                    radius: 9.0.into(),
                    width,
                    color: color.into(),
                },
                ..Default::default()
            }
        }),
    );
    let line = row::with_capacity(3)
        .spacing(12)
        .align_y(Alignment::Center)
        .push(dot)
        .push(text::body(label).width(Length::Fill))
        .push_maybe(extra.map(caption));
    button::custom(line)
        .padding([8, 8])
        .width(Length::Fill)
        .class(plain_style(on))
        .on_press(Message::DateChoice(format))
        .into()
}

/// Above this many snippets the dialog gets a box to search them.
const SEARCH_ABOVE: usize = 10;

fn snippet_dialog<'a>(
    app: &'a App,
    query: &'a str,
    chosen: Option<u32>,
    cancel: widget::button::TextButton<'a, Message>,
) -> Element<'a, Message> {
    let rows: Vec<Element<'a, Message>> = app
        .offered(query)
        .into_iter()
        .map(|s| {
            let on = chosen == Some(s.id);
            let line = row::with_capacity(2)
                .spacing(GAP)
                .align_y(Alignment::Center)
                .push(one(text::body(title(&app.lib, s, &app.dates))).width(Length::Fill))
                .push_maybe((!s.abbreviation.is_empty()).then(|| pill(&s.abbreviation, on)));
            button::custom(line)
                .padding([8, 8])
                .width(Length::Fill)
                .class(plain_style(on))
                .on_press(Message::SnippetChoice(s.id))
                .into()
        })
        .collect();
    let mut body = column::with_capacity(2).spacing(12);
    if app.offered("").len() > SEARCH_ABOVE {
        body = body.push(
            widget::search_input(fl!("search-snippets"), query)
                .id(app.dialog_id.clone())
                .on_input(Message::DialogInput)
                .on_submit(|_| Message::DialogOk),
        );
    }
    body = if rows.is_empty() {
        let none = if query.is_empty() {
            fl!("no-other-snippets")
        } else {
            fl!("no-results")
        };
        body.push(text::body(none))
    } else {
        // The dialog stays inside a low window.
        let most = (app.window.1 - 250.0).clamp(120.0, 300.0);
        body.push(
            container(widget::scrollable(
                column::with_children(rows)
                    .spacing(ROW_GAP)
                    // Clear of the scrollbar.
                    .padding(Padding {
                        right: 12.0,
                        ..Padding::ZERO
                    }),
            ))
            .max_height(most),
        )
    };
    widget::dialog()
        .title(fl!("snippet-title"))
        .control(body)
        .primary_action(
            button::suggested(fl!("insert")).on_press_maybe(chosen.map(|_| Message::DialogOk)),
        )
        .secondary_action(cancel)
        .width(Length::Fixed(400.0))
        .into()
}

/// The one-line box of a dialog that asks for a name.
fn name_field<'a>(app: &App, name: &'a str) -> widget::TextInput<'a, Message> {
    widget::text_input("", name)
        .id(app.dialog_id.clone())
        .on_input(Message::DialogInput)
        .on_submit(|_| Message::DialogOk)
        .style(field_style(false))
}

pub fn view<'a>(app: &'a App, d: &'a Dialog) -> Element<'a, Message> {
    let cancel = button::standard(fl!("cancel")).on_press(Message::DialogCancel);
    match d {
        Dialog::Date {
            format,
            when,
            number,
            unit,
        } => {
            let shift = shift(*when, number, *unit);
            // Until the number is there the examples are today's.
            let dates = app.dates.shifted(shift.flatten());
            let rows: Vec<_> = DateFormat::ALL
                .iter()
                .map(|f| date_row(&dates, *f, *format))
                .collect();
            let at = When::ALL.iter().position(|w| w == when);
            // Each list opens in a surface of its own: one drawn in the window gets no clicks inside a dialog.
            let parent = app
                .core_ref()
                .main_window_id()
                .unwrap_or(window::Id::RESERVED);
            let list = |names: &'a [String], at, on: fn(usize) -> Message| {
                widget::dropdown::popup_dropdown(names, at, on, parent, Message::Surface, |m| m)
            };
            let mut distance = row::with_capacity(3)
                .spacing(GAP)
                .align_y(Alignment::Center)
                .push(list(&app.when_names, at, Message::DateWhen));
            if *when != When::Today {
                let at = Unit::ALL.iter().position(|u| u == unit);
                distance = distance
                    .push(
                        widget::text_input("", number.as_str())
                            .id(app.dialog_id.clone())
                            .on_input(Message::DateNumber)
                            .on_submit(|_| Message::DialogOk)
                            .style(field_style(shift.is_none()))
                            .width(Length::Fixed(64.0)),
                    )
                    .push(list(&app.unit_names, at, Message::DateUnit));
            }
            widget::dialog()
                .title(fl!("date-title"))
                .control(
                    column::with_capacity(2)
                        .spacing(12)
                        .push(distance)
                        .push(column::with_children(rows)),
                )
                .primary_action(
                    button::suggested(fl!("insert"))
                        .on_press_maybe(shift.map(|_| Message::DialogOk)),
                )
                .secondary_action(cancel)
                .width(Length::Fixed(400.0))
                .into()
        }
        Dialog::Snippet { query, chosen } => snippet_dialog(app, query, *chosen, cancel),
        Dialog::Blank { name } => {
            let field = name_field(app, name);
            widget::dialog()
                .title(fl!("blank-title"))
                .control(labeled(fl!("blank-name"), field))
                .primary_action(
                    button::suggested(fl!("insert"))
                        .on_press_maybe((!name.trim().is_empty()).then_some(Message::DialogOk)),
                )
                .secondary_action(cancel)
                .width(Length::Fixed(400.0))
                .into()
        }
        Dialog::Choice { name } => {
            let enough = !name.trim().is_empty() && lines_of(&app.choices.text()).len() >= 2;
            let list = text_editor(&app.choices)
                .id(app.choices_id.clone())
                .on_action(Message::ChoiceEdit)
                .size(14)
                .padding(12)
                .style(box_style)
                // The dialog stays inside a low window.
                .height(Length::Fixed((app.window.1 - 310.0).clamp(72.0, 120.0)));
            widget::dialog()
                .title(fl!("choice-title"))
                .control(
                    column::with_capacity(2)
                        .spacing(12)
                        .push(labeled(fl!("group-name"), name_field(app, name)))
                        .push(labeled(fl!("choice-lines"), list)),
                )
                .primary_action(
                    button::suggested(fl!("insert"))
                        .on_press_maybe(enough.then_some(Message::DialogOk)),
                )
                .secondary_action(cancel)
                .width(Length::Fixed(400.0))
                .into()
        }
        Dialog::Group { rename, name } => {
            let (title, ok) = match rename {
                Some(_) => (fl!("rename-group-title"), fl!("save")),
                None => (fl!("new-group-title"), fl!("create")),
            };
            let field = widget::text_input("", name.as_str())
                .id(app.dialog_id.clone())
                .on_input(Message::DialogInput)
                .on_submit(|_| Message::DialogOk)
                .style(field_style(false));
            widget::dialog()
                .title(title)
                .control(labeled(fl!("group-name"), field))
                .primary_action(
                    button::suggested(ok)
                        .on_press_maybe((!name.trim().is_empty()).then_some(Message::DialogOk)),
                )
                .secondary_action(cancel)
                .width(Length::Fixed(400.0))
                .into()
        }
    }
}
