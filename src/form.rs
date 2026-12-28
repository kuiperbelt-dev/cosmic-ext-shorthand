//! The form that asks for a snippet's blanks and choices before its text goes in. What is written here is kept only
//! until the text is made.

use cosmic::iced::widget::{operation, rich_text, scrollable, span};
use cosmic::iced::{Alignment, Background, Border, Length};
use cosmic::widget::{self, button, column, container, row, text};
use cosmic::{Element, Theme, theme};
use shorthand_core::render::{Answers, Shown, preview};
use shorthand_core::{Dates, Field, Library, Snippet};

use crate::editor::title;
use crate::fl;
use crate::view::one;

/// The height the fields and the preview may take before they scroll.
const MOST_HEIGHT: f32 = 480.0;
/// What the title, the buttons and the margins take, with some room below.
const AROUND_FIELDS: f32 = 168.0;
/// The id of the popup's one scrolling area, the list's and the form's alike: a form that takes the list's place gets
/// the list's widget state, and with it the list's id.
pub const SCROLL: &str = "shorthand-popup-scroll";
/// About what one field takes, to scroll to the one that gets the keyboard.
const FIELD_HEIGHT: f32 = 66.0;

#[derive(Clone, Debug)]
pub enum Msg {
    Written(usize, String),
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
            .filter_map(|f| Some((f.name.clone(), f.of.first()?.clone())))
            .collect();
        Some(Form {
            snippet: snippet.clone(),
            at: fields.iter().position(|f| f.of.is_empty()).unwrap_or(0),
            ids: (0..fields.len()).map(|_| widget::Id::unique()).collect(),
            scroll: widget::Id::new(SCROLL),
            fields,
            answers,
        })
    }

    pub fn update(&mut self, message: &Msg) {
        match message {
            Msg::Written(at, words) => {
                self.at = *at;
                self.answers
                    .insert(self.fields[*at].name.clone(), words.clone());
            }
            Msg::Picked(at, word) => {
                self.at = *at;
                let field = &self.fields[*at];
                self.answers
                    .insert(field.name.clone(), field.of[*word].clone());
            }
            Msg::Insert | Msg::Cancel => {}
        }
    }

    /// Gives the keyboard to the current field. A row of choices has no text to focus, so every box lets go.
    pub fn focus<M: 'static + Send>(&self) -> cosmic::iced::Task<M> {
        let to = if self.fields[self.at].of.is_empty() {
            self.ids[self.at].clone()
        } else {
            widget::Id::unique()
        };
        let y = (self.at as f32 - 2.0).max(0.0) * FIELD_HEIGHT;
        cosmic::iced::Task::batch([
            operation::focus(to),
            operation::scroll_to(
                self.scroll.clone(),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                },
            ),
        ])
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
        let control: Element<'a, Msg> = if field.of.is_empty() {
            widget::text_input("", answer)
                .id(self.ids[at].clone())
                .on_input(move |t| Msg::Written(at, t))
                .into()
        } else {
            let words = field.of.iter().enumerate().map(|(i, word)| {
                let chosen = word == answer;
                let class = if chosen {
                    theme::Button::Suggested
                } else {
                    theme::Button::Standard
                };
                button::custom(text::body(word.as_str()))
                    .padding([6, 16])
                    .class(class)
                    .selected(chosen)
                    .on_press(Msg::Picked(at, i))
                    .into()
            });
            row::with_children(words.collect::<Vec<_>>())
                .spacing(8)
                .wrap()
                .into()
        };
        let mut name = text::caption(field.name.as_str());
        // The row the arrow keys turn has no box to outline.
        if self.at == at && !field.of.is_empty() {
            name = name.class(theme::Text::Accent).font(cosmic::font::bold());
        }
        column::with_capacity(2)
            .spacing(4)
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
            .padding(12)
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
        // The popup begins a fifth of the way down.
        let most = screen.map_or(MOST_HEIGHT, |h| {
            (h * 0.8 - AROUND_FIELDS).clamp(FIELD_HEIGHT, MOST_HEIGHT)
        });
        let mut fields = column::with_capacity(self.fields.len() + 1).spacing(12);
        for (at, field) in self.fields.iter().enumerate() {
            fields = fields.push(self.field(at, field));
        }
        fields = fields.push(
            column::with_capacity(2)
                .spacing(4)
                .push(text::caption(fl!("preview")))
                .push(self.preview(library, dates)),
        );
        let buttons = row::with_capacity(3)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(widget::space::horizontal().width(Length::Fill))
            .push(button::standard(fl!("cancel")).on_press(Msg::Cancel))
            .push(button::suggested(fl!("insert")).on_press(Msg::Insert));
        // The scroll bar has the margin at the right to itself.
        let margin = [0, 16, 0, 0];
        let title = one(text::title3(title(library, &self.snippet, dates))).width(Length::Fill);
        column::with_capacity(3)
            .spacing(20)
            .padding([16, 0, 16, 16])
            .push(container(title).padding(margin))
            .push(
                container(
                    widget::scrollable(container(fields).padding(margin)).id(self.scroll.clone()),
                )
                .max_height(most),
            )
            .push(container(buttons).padding(margin))
            .into()
    }
}
