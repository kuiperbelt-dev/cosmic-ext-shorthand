//! The chips behind the markers in the editor. The editor draws text only, so this lies around it: it lays the same
//! text out the same way, finds where the markers are, and draws a pill with its icon behind each. A click on a chip
//! that holds something asks for it to be changed.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use cosmic::iced::advanced::text::{Paragraph as _, Span};
use cosmic::iced::advanced::widget::{Operation, Tree, tree};
use cosmic::iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, renderer, svg, text,
};
use cosmic::iced::{
    Border, Color, Event, Length, Pixels, Point, Rectangle, Size, Vector, alignment, keyboard,
};
use cosmic::{Element, Renderer, Theme};

use crate::tokens::{self, Kind};

/// The same for the editor and for the layout here.
pub const SIZE: f32 = 14.0;
pub const LINE: f32 = 28.0;
pub const PAD: f32 = 12.0;

const PILL_H: f32 = 22.0;
const ICON: f32 = 12.0;

/// A pointer that moves further than this while pressed is dragging.
const STILL: f32 = 3.0;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// The height of `text` laid out as the editor does it, in a box this wide.
pub fn height(text: &str, width: f32) -> f32 {
    let spans = [Span::<()>::new(text)];
    // An empty last line counts.
    let extra = if text.is_empty() || text.ends_with('\n') {
        LINE
    } else {
        0.0
    };
    layout_of(&spans, width - 2.0 * PAD, cosmic::font::default())
        .min_bounds()
        .height
        + extra
}

fn layout_of(spans: &[Span<'_, ()>], width: f32, font: cosmic::iced::Font) -> Paragraph {
    Paragraph::with_spans(text::Text {
        content: spans,
        bounds: Size::new(width, f32::INFINITY),
        size: Pixels(SIZE),
        line_height: text::LineHeight::Absolute(Pixels(LINE)),
        font,
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::Word,
        ellipsize: text::Ellipsize::None,
    })
}

pub struct Chips<'a, M> {
    text: String,
    /// The deleted snippets that markers still stand for.
    gone: Vec<u32>,
    editor: Element<'a, M>,
    /// Told the width the editor got.
    width: Rc<Cell<f32>>,
    /// Takes the line and columns of a clicked marker.
    on_click: fn(usize, Range<usize>) -> M,
}

pub fn chips<'a, M>(
    text: String,
    gone: Vec<u32>,
    editor: impl Into<Element<'a, M>>,
    width: Rc<Cell<f32>>,
    on_click: fn(usize, Range<usize>) -> M,
) -> Chips<'a, M> {
    Chips {
        text,
        gone,
        editor: editor.into(),
        width,
        on_click,
    }
}

#[derive(Default)]
struct State {
    /// Where the chips go, from the editor's corner.
    pills: Vec<Pill>,
    shift: bool,
    /// The chip the button went down on, while it may still be a click.
    press: Option<(Marker, Point)>,
}

/// The line and columns of a marker.
type Marker = (usize, Range<usize>);

struct Pill {
    place: Rectangle,
    kind: Kind,
    /// Whether what it stands for is deleted.
    deleted: bool,
    marker: Marker,
}

impl State {
    /// The marker of the chip under the pointer that a click would open.
    fn openable(&self, cursor: mouse::Cursor, origin: Point) -> Option<&Marker> {
        let at = cursor.position()?;
        let at = Point::new(at.x - origin.x, at.y - origin.y);
        self.pills
            .iter()
            .find(|p| p.kind.opens() && p.place.contains(at))
            .map(|p| &p.marker)
    }
}

fn pills(text: &str, gone: &[u32], width: f32, renderer: &Renderer) -> Vec<Pill> {
    use text::Renderer as _;
    let mut spans: Vec<Span<'_, ()>> = Vec::new();
    let mut marked = Vec::new();
    let mut done = 0;
    let (mut line, mut line_start) = (0, 0);
    for (range, kind) in tokens::spans(text) {
        for (at, _) in text[done..range.start].match_indices('\n') {
            line += 1;
            line_start = done + at + 1;
        }
        spans.push(Span::new(&text[done..range.start]));
        if kind != Kind::Other {
            let deleted = tokens::is_one_of(&text[range.clone()], gone);
            let marker = (line, range.start - line_start..range.end - line_start);
            marked.push((spans.len(), kind, deleted, marker));
        }
        done = range.end;
        spans.push(Span::new(&text[range]));
    }
    if marked.is_empty() {
        return Vec::new();
    }
    spans.push(Span::new(&text[done..]));
    let paragraph = layout_of(&spans, width, renderer.default_font());
    marked
        .into_iter()
        .flat_map(|(i, kind, deleted, marker)| {
            paragraph
                .span_bounds(i)
                .into_iter()
                .filter(|r| r.width > 1.0)
                .map(move |r| Pill {
                    place: Rectangle {
                        x: PAD + r.x,
                        y: PAD + r.y + (r.height - PILL_H) / 2.0,
                        width: r.width,
                        height: PILL_H,
                    },
                    kind,
                    deleted,
                    marker: marker.clone(),
                })
        })
        .collect()
}

fn icon(kind: Kind) -> &'static [u8] {
    match kind {
        Kind::Date => include_bytes!("../res/icons/date.svg"),
        Kind::Time => include_bytes!("../res/icons/time.svg"),
        Kind::Snippet => include_bytes!("../res/icons/snippet.svg"),
        Kind::Blank => include_bytes!("../res/icons/blank.svg"),
        Kind::Choice => include_bytes!("../res/icons/choice.svg"),
        Kind::Clipboard => include_bytes!("../res/icons/clipboard.svg"),
        Kind::Cursor | Kind::Other => include_bytes!("../res/icons/cursor.svg"),
    }
}

impl<M> Widget<M, Theme, Renderer> for Chips<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.editor)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.editor));
    }

    fn size(&self) -> Size<Length> {
        self.editor.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self
            .editor
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = child.size();
        self.width.set(size.width);
        tree.state.downcast_mut::<State>().pills =
            pills(&self.text, &self.gone, size.width - 2.0 * PAD, renderer);
        layout::Node::with_children(size, vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let child = layout.children().next();
        if let Some(child) = child {
            self.editor
                .as_widget_mut()
                .operate(&mut tree.children[0], child, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some(child) = layout.children().next() {
            self.editor.as_widget_mut().update(
                &mut tree.children[0],
                event,
                child,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => state.shift = m.shift(),
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                state.press = None;
                if *button == mouse::Button::Left
                    && !state.shift
                    && let Some(at) = cursor.position()
                {
                    let marker = state.openable(cursor, layout.position()).cloned();
                    state.press = marker.map(|m| (m, at));
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let (Some((_, from)), Some(to)) = (&state.press, cursor.position())
                    && from.distance(to) > STILL
                {
                    state.press = None;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some((marker, _)) = state.press.take()
                    && state.openable(cursor, layout.position()) == Some(&marker)
                {
                    let (line, columns) = marker;
                    shell.publish((self.on_click)(line, columns));
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if !state.shift && state.openable(cursor, layout.position()).is_some() {
            return mouse::Interaction::Pointer;
        }
        layout
            .children()
            .next()
            .map_or(mouse::Interaction::default(), |child| {
                self.editor.as_widget().mouse_interaction(
                    &tree.children[0],
                    child,
                    cursor,
                    viewport,
                    renderer,
                )
            })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use renderer::Renderer as _;
        use svg::Renderer as _;
        let cosmic = theme.cosmic();
        let accent: Color = cosmic.accent_text_color().into();
        let origin = layout.position();
        for pill in &tree.state.downcast_ref::<State>().pills {
            let accent = if pill.deleted {
                cosmic.warning_text_color().into()
            } else {
                accent
            };
            let bounds = pill.place + Vector::new(origin.x, origin.y);
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        radius: cosmic.corner_radii.radius_xl.into(),
                        ..Border::default()
                    },
                    ..renderer::Quad::default()
                },
                Color { a: 0.18, ..accent },
            );
            let at = Rectangle {
                x: bounds.x + 8.0,
                y: bounds.y + (PILL_H - ICON) / 2.0,
                width: ICON,
                height: ICON,
            };
            let mut mark = svg::Svg::new(svg::Handle::from_memory(icon(pill.kind)));
            mark.color = Some(accent);
            renderer.draw_svg(mark, at, *viewport);
        }
        if let Some(child) = layout.children().next() {
            self.editor.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                child,
                cursor,
                viewport,
            );
        }
    }
}

impl<'a, M: 'a> From<Chips<'a, M>> for Element<'a, M> {
    fn from(c: Chips<'a, M>) -> Self {
        Element::new(c)
    }
}
