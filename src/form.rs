//! The form that asks for a snippet's blanks and choices before its text goes in. What is written here is kept only
//! until the text is made.

use cosmic::iced::keyboard::{Key, key::Named};
use cosmic::iced::widget::text_editor::{self, Action, Binding, Content, KeyPress};
use cosmic::iced::widget::{operation, rich_text, scrollable, span};
use cosmic::iced::{Alignment, Background, Border, Length};
use cosmic::theme::spacing;
use cosmic::widget::{self, button, column, container, row, text};
use cosmic::{Element, Theme, theme};
use shorthand_core::render::{Answers, Shown, preview};
use shorthand_core::{Dates, Field, Library, Snippet};

use crate::editor::title;
use crate::fl;
use crate::view::{box_style, one};

/// The height the fields and the preview may take before they scroll.
const MOST_HEIGHT: f32 = 480.0;
/// The id of the popup's one scrolling area, the list's and the form's alike: a form that takes the list's place gets
/// the list's widget state, and with it the list's id.
pub const SCROLL: &str = "shorthand-popup-scroll";
/// A one-line box: its line of text and the padding the theme gives it.
fn line_box() -> f32 {
    20.0 + 2.0 * f32::from(spacing().space_xxs)
}

/// The box of a blank that takes several lines: four of them.
fn lines_box() -> f32 {
    4.0 * 18.2 + 2.0 * f32::from(spacing().space_xxs)
}

/// About what one field takes, its name and the space below it included, to scroll to the one that gets the
/// keyboard.
fn field_height() -> f32 {
    let s = spacing();
    17.0 + f32::from(s.space_xxxs) + line_box() + f32::from(s.space_xs)
}

/// What the title, the buttons and the margins take, with some room below.
fn around_fields() -> f32 {
    let s = spacing();
    let gaps = 2.0 * f32::from(s.space_s) + 3.0 * f32::from(s.space_m);
    32.0 + f32::from(s.space_l) + gaps
}

#[derive(Clone, Debug)]
pub enum Msg {
    Written(usize, String),
    /// Something done in a box of several lines.
    Edited(usize, Action),
    /// A one-line box was clicked.
    Entered(usize),
    Picked(usize, usize),
    Insert,
    Cancel,
}

pub struct Form {
    pub snippet: Snippet,
    fields: Vec<Field>,
    pub answers: Answers,
    /// The field that has the keyboard.
    at: usize,
    ids: Vec<widget::Id>,
    scroll: widget::Id,
    /// The boxes of the blanks that take several lines.
    boxes: Vec<Option<Content>>,
    /// The fields that have not had the keyboard yet. The first time, a default is selected.
    fresh: Vec<bool>,
}

impl Form {
    /// None: the snippet asks for nothing.
    pub fn new(library: &Library, snippet: &Snippet) -> Option<Form> {
        let fields = library.fields(snippet);
        if fields.is_empty() {
            return None;
        }
        let answers = fields
            .iter()
            .filter(|f| !f.initial().is_empty())
            .map(|f| (f.name.clone(), f.initial().to_string()))
            .collect();
        Some(Form {
            snippet: snippet.clone(),
            at: fields.iter().position(|f| f.of.is_empty()).unwrap_or(0),
            ids: (0..fields.len()).map(|_| widget::Id::unique()).collect(),
            scroll: widget::Id::new(SCROLL),
            boxes: fields
                .iter()
                .map(|f| f.lines.then(|| Content::with_text(&f.default)))
                .collect(),
            fresh: vec![true; fields.len()],
            fields,
            answers,
        })
    }

    pub fn update(&mut self, message: &Msg) {
        match message {
            Msg::Written(at, words) => {
                self.entered(*at);
                self.answers
                    .insert(self.fields[*at].name.clone(), words.clone());
            }
            Msg::Picked(at, word) => {
                self.at = *at;
                let field = &self.fields[*at];
                self.answers
                    .insert(field.name.clone(), field.of[*word].clone());
            }
            Msg::Edited(at, action) => {
                // A box also reports that it lets go of the keyboard, and the wheel turned over it. Neither moves
                // the keyboard there.
                let let_go = matches!(action, Action::ClearSelection);
                if !let_go && !matches!(action, Action::Scroll { .. }) {
                    self.entered(*at);
                }
                // The report can come after the keyboard is back, with the default selected.
                if let Some(content) = &mut self.boxes[*at]
                    && !(let_go && *at == self.at)
                {
                    content.perform(action.clone());
                    if action.is_edit() {
                        let text = content.text().replace("\r\n", "\n");
                        self.answers.insert(self.fields[*at].name.clone(), text);
                    }
                }
            }
            Msg::Entered(at) => self.entered(*at),
            Msg::Insert | Msg::Cancel => {}
        }
    }

    /// The user put the keyboard into this field.
    fn entered(&mut self, at: usize) {
        self.at = at;
        self.fresh[at] = false;
    }

    /// Whether Enter makes a new line where the keyboard is.
    pub fn in_box(&self) -> bool {
        self.fields[self.at].lines
    }

    /// Gives the keyboard to the current field, and scrolls to it. A row of choices has no text to focus, so every
    /// box lets go. `screen`: the height of the screen, where it is known.
    pub fn focus<M: 'static + Send>(&mut self, screen: Option<f32>) -> cosmic::iced::Task<M> {
        let at = self.at;
        let field = &self.fields[at];
        let to = if field.of.is_empty() {
            self.ids[at].clone()
        } else {
            widget::Id::unique()
        };
        let mut tasks = vec![operation::focus(to)];
        if std::mem::replace(&mut self.fresh[at], false) && !field.default.is_empty() {
            match &mut self.boxes[at] {
                Some(content) => content.perform(Action::SelectAll),
                None if field.of.is_empty() => {
                    tasks.push(widget::text_input::select_all(self.ids[at].clone()));
                }
                None => {}
            }
        }
        // Two fields above stay in sight, unless that would hide the lower end of this one.
        let top = |n: usize| -> f32 { self.fields[..n].iter().map(height).sum() };
        let y = top(at.saturating_sub(2))
            .max(top(at + 1) - most(screen))
            .min(top(at));
        tasks.push(operation::scroll_to(
            self.scroll.clone(),
            scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        ));
        cosmic::iced::Task::batch(tasks)
    }

    /// To the next field, or the one before.
    pub fn step(&mut self, back: bool) {
        let n = self.fields.len();
        self.at = (self.at + if back { n - 1 } else { 1 }) % n;
    }

    /// The choice beside the chosen one, in the row that has the keyboard.
    pub fn turn(&mut self, back: bool) {
        let field = &self.fields[self.at];
        let n = field.of.len();
        if n == 0 {
            return;
        }
        let chosen = self.answers.get(&field.name);
        let at = field.of.iter().position(|w| Some(w) == chosen).unwrap_or(0);
        let to = (at + if back { n - 1 } else { 1 }) % n;
        self.answers
            .insert(field.name.clone(), field.of[to].clone());
    }

    fn field<'a>(&'a self, at: usize, field: &'a Field) -> Element<'a, Msg> {
        let answer = self.answers.get(&field.name).map_or("", String::as_str);
        let control: Element<'a, Msg> = if let Some(content) = &self.boxes[at] {
            text_editor::TextEditor::new(content)
                .id(self.ids[at].clone())
                .on_action(move |a| Msg::Edited(at, a))
                .key_binding(box_keys)
                .size(14)
                .padding([spacing().space_xxs, spacing().space_xs])
                .height(Length::Fixed(lines_box()))
                .style(box_style)
                .into()
        } else if field.of.is_empty() {
            widget::text_input("", answer)
                .id(self.ids[at].clone())
                .on_input(move |t| Msg::Written(at, t))
                .on_focus(Msg::Entered(at))
                .into()
        } else {
            let words = field.of.iter().enumerate().map(|(i, word)| {
                let chosen = word == answer;
                let choice = if chosen {
                    button::suggested(word.as_str())
                } else {
                    button::standard(word.as_str())
                };
                choice.on_press(Msg::Picked(at, i)).into()
            });
            row::with_children(words.collect::<Vec<_>>())
                .spacing(spacing().space_xxs)
                .wrap()
                .into()
        };
        let mut name = text::caption(field.name.as_str());
        // The row the arrow keys turn has no box to outline.
        if self.at == at && !field.of.is_empty() {
            name = name.class(theme::Text::Accent).font(cosmic::font::bold());
        }
        column::with_capacity(2)
            .spacing(spacing().space_xxxs)
            .push(name)
            .push(control)
            .into()
    }

    fn preview<'a>(&self, library: &Library, dates: &Dates) -> Element<'a, Msg> {
        let spans: Vec<_> = preview(library, &self.snippet, dates)
            .into_iter()
            .map(|shown| match shown {
                Shown::Text(t) => span::<(), _>(t),
                Shown::Clipboard => span(fl!("what-you-copied")).underline(true),
                Shown::Field(name) => match self.answers.get(&name).filter(|a| !a.is_empty()) {
                    Some(answer) => span(answer.clone()).font(cosmic::font::bold()),
                    None => span(name).underline(true),
                },
                Shown::Cursor => span(""),
            })
            .collect();
        let words = rich_text(spans)
            .size(14)
            .width(Length::Fill)
            .on_link_click(|()| Msg::Insert);
        container(words)
            .padding(spacing().space_xs)
            .width(Length::Fill)
            .class(theme::Container::custom(|t: &Theme| {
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

    /// `screen`: the height of the screen, where it is known. The fields scroll, so that the buttons stay on it.
    pub fn view<'a>(
        &'a self,
        library: &Library,
        dates: &Dates,
        screen: Option<f32>,
    ) -> Element<'a, Msg> {
        let mut fields = column::with_capacity(self.fields.len() + 1).spacing(spacing().space_xs);
        for (at, field) in self.fields.iter().enumerate() {
            fields = fields.push(self.field(at, field));
        }
        fields = fields.push(
            column::with_capacity(2)
                .spacing(spacing().space_xxxs)
                .push(text::caption(fl!("preview")))
                .push(self.preview(library, dates)),
        );
        let hint = self
            .boxes
            .iter()
            .any(Option::is_some)
            .then(|| key_hint("Ctrl+Enter", fl!("key-insert")));
        let buttons = row::with_capacity(4)
            .spacing(spacing().space_xxs)
            .align_y(Alignment::Center)
            .push_maybe(hint)
            .push(widget::space::horizontal().width(Length::Fill))
            .push(button::standard(fl!("cancel")).on_press(Msg::Cancel))
            .push(button::suggested(fl!("insert")).on_press(Msg::Insert));
        // Inside the scrolling area, which cuts off what stands out of it: the outline of a field, and the scroll bar at the
        // right.
        let margin = [0, spacing().space_s];
        let title = one(text::title3(title(library, &self.snippet, dates))).width(Length::Fill);
        column::with_capacity(3)
            .spacing(spacing().space_m)
            .padding([spacing().space_s, 0])
            .push(container(title).padding(margin))
            .push(
                container(
                    widget::scrollable(container(fields).padding(margin)).id(self.scroll.clone()),
                )
                .max_height(most(screen)),
            )
            .push(container(buttons).padding(margin))
            .into()
    }
}

/// The height the fields may take on a screen of this height. The popup begins a fifth of the way down.
fn most(screen: Option<f32>) -> f32 {
    screen.map_or(MOST_HEIGHT, |h| {
        (h * 0.8 - around_fields()).clamp(field_height(), MOST_HEIGHT)
    })
}

/// About what this field takes with the space below it.
fn height(field: &Field) -> f32 {
    if field.lines {
        field_height() - line_box() + lines_box()
    } else {
        field_height()
    }
}

/// The keys of a box with several lines. Ctrl+Enter belongs to the form.
fn box_keys<M>(press: KeyPress) -> Option<Binding<M>> {
    if press.modifiers.control() && press.key == Key::Named(Named::Enter) {
        None
    } else {
        Binding::from_key_press(press)
    }
}

/// A key and what it does.
pub fn key_hint<'a, M: 'a>(key: &'static str, what: String) -> Element<'a, M> {
    row::with_capacity(2)
        .spacing(spacing().space_xxs)
        .push(text::caption(key).font(cosmic::font::semibold()))
        .push(text::caption(what))
        .into()
}
