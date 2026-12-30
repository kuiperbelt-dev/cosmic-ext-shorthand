//! The search popup: choose a snippet, and it is put into the program that had the focus. A snippet with blanks or
//! choices asks for them in the same place first, and so does one whose abbreviation was typed.

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cosmic::app::{Core, Settings, Task};
use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::platform_specific::runtime::wayland::layer_surface::{
    IcedOutput, SctkLayerSurfaceSettings,
};
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    self, Anchor, KeyboardInteractivity, Layer,
};
use cosmic::iced::widget::operation;
use cosmic::iced::{
    Alignment, Background, Border, Color, Event, Length, Limits, Shadow, Subscription, Vector,
    event, window,
};
use cosmic::theme::spacing;
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Element, Theme, theme};
use cosmic_ext_typing::client::Client;
use cosmic_ext_typing::proto::{Ask, Line, Outcome};
use shorthand_core::check::letters;
use shorthand_core::render::{Answers, Shown, ended, one_line, render};
use shorthand_core::search::search;
use shorthand_core::{Dates, Library, Snippet, store};

use crate::form::{self, Form, key_hint};
use crate::view::{line, row_gap, row_h, title_key};
use crate::{clip, fl, recent};

const WIDTH: f32 = 560.0;
/// The argument that opens the form for a typed abbreviation.
pub const FILL: &str = "fill";
/// Rows seen at once; the rest scrolls.
const ROWS: usize = 6;
/// A result's two lines: its title and the text under it.
fn result_h() -> f32 {
    row_h(36.0)
}
/// How long the service may take to say what has the focus, and to insert.
const PATIENCE: Duration = Duration::from_secs(2);
/// A program that just got the keyboard back may drop text that comes at once; a terminal does.
const SETTLE: Duration = Duration::from_millis(250);
const NOTE_LASTS: Duration = Duration::from_secs(3);

/// The program that had the focus when the popup was asked for.
#[derive(Clone, Copy, Debug, Default)]
struct Target {
    /// The service's number for the window; 0 when it knows none.
    window: u32,
}

/// The connection made before the popup took the focus.
struct Service {
    client: Client,
    lines: Mutex<Receiver<Line>>,
    target: Target,
}

impl Service {
    fn open() -> Option<Service> {
        let (client, lines) = Client::open(&crate::typing_program()).ok()?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in lines {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        client.ask(Ask::Watch).ok()?;
        let end = Instant::now() + PATIENCE;
        let target = loop {
            match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Line::Field(f)) => {
                    break Target { window: f.window };
                }
                Ok(_) => {}
                Err(_) => break Target::default(),
            }
        };
        Some(Service {
            client,
            lines: Mutex::new(rx),
            target,
        })
    }

    fn outcome(&self, ask: Ask) -> Outcome {
        let Ok(n) = self.client.ask(ask) else {
            return Outcome::Unknown;
        };
        let Ok(lines) = self.lines.lock() else {
            return Outcome::Unknown;
        };
        let end = Instant::now() + PATIENCE;
        loop {
            match lines.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Line::Answer { n: of, outcome }) if of == n => return outcome,
                Ok(_) => {}
                Err(_) => return Outcome::Unknown,
            }
        }
    }

    /// Puts `text` where the focus was, and the cursor `back` steps before its end. A terminal or a code editor without
    /// a text field gets it as typed.
    fn insert(&self, text: String, back: u32) -> bool {
        let _ = self.client.ask(Ask::Quiet { on: false });
        std::thread::sleep(SETTLE);
        let window = (self.target.window != 0).then_some(self.target.window);
        let mut outcome = self.outcome(Ask::Insert {
            text: text.clone(),
            window,
            back,
            careful: true,
        });
        if outcome == Outcome::NoField {
            outcome = self.outcome(Ask::Type { text, window, back });
        }
        if outcome != Outcome::Done {
            cosmic_ext_log::warning!("insert-failed", "The text was not inserted: {outcome:?}");
        }
        outcome == Outcome::Done
    }
}

#[derive(Clone, Debug)]
enum Message {
    Query(String),
    Key(Key, keyboard::Modifiers, bool),
    Form(form::Msg),
    Choose(usize),
    Close,
    Nothing,
    Focus,
    /// The size of one of the popup's surfaces.
    Sized(window::Id, f32),
    Delivered {
        done: bool,
        text: String,
    },
    Leave,
}

struct Popup {
    core: Core,
    service: Option<Arc<Service>>,
    lib: Library,
    dates: Dates,
    query: String,
    at: usize,
    /// The snippets last chosen here, the latest first.
    recent: Vec<u32>,
    /// The popup's surface, until something was chosen.
    surface: Option<window::Id>,
    note: Option<(window::Id, String)>,
    /// What the open snippet asks for.
    form: Option<Form>,
    /// The abbreviation that was taken away for the form. Canceling puts it back.
    typed: Option<String>,
    /// What was typed after it to end its word. It goes in behind whatever takes the abbreviation's place.
    ending: String,
    input: widget::Id,
    rows: widget::Id,
    /// The height of the screen the popup covers; none until the compositor says.
    screen: Option<f32>,
}

fn surface(keyboard: bool) -> (window::Id, Task<Message>) {
    let id = window::Id::unique();
    let (anchor, size) = if keyboard {
        (
            Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            Some((None, None)),
        )
    } else {
        (Anchor::BOTTOM, Some((Some(420), Some(96))))
    };
    let task = layer_surface::get_layer_surface(SctkLayerSurfaceSettings {
        id,
        layer: Layer::Overlay,
        keyboard_interactivity: if keyboard {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        },
        input_zone: None,
        anchor,
        output: IcedOutput::Active,
        namespace: crate::APP_ID.to_string(),
        margin: Default::default(),
        size,
        exclusive_zone: -1,
        size_limits: Limits::NONE,
    });
    (id, task)
}

impl Popup {
    /// Snippets with a text, switched off or not: choosing one here is asking for it. Without a query the last used
    /// come first, then the others by title.
    fn found(&self) -> Vec<&Snippet> {
        let mut found: Vec<&Snippet> = search(&self.lib, &self.query, &self.dates)
            .into_iter()
            .filter(|s| !self.lib.puts_nothing(s))
            .collect();
        if self.query.trim().is_empty() {
            found.sort_by_cached_key(|s| {
                let used = self.recent.iter().position(|id| *id == s.id);
                let title = title_key(&self.lib, &self.dates, s);
                (used.unwrap_or(usize::MAX), title)
            });
        }
        found
    }

    fn choose(&mut self) -> Task<Message> {
        let Some(snippet) = self.found().get(self.at).map(|s| (*s).clone()) else {
            return Task::none();
        };
        if self.surface.is_none() {
            return Task::none();
        }
        recent::used(snippet.id);
        if let Some(mut form) = Form::new(&self.lib, &snippet) {
            let focus = form.focus(self.screen);
            self.form = Some(form);
            return focus;
        }
        self.fill_in(&snippet, &Answers::new())
    }

    /// Makes the text and puts it in.
    fn fill_in(&mut self, snippet: &Snippet, answers: &Answers) -> Task<Message> {
        let clipboard = if self.lib.uses_clipboard(snippet) {
            clip::read()
        } else {
            None
        };
        let dates = Dates::now();
        let made = render(&self.lib, snippet, &dates, clipboard.as_deref(), answers);
        let (text, back) = ended(made, &self.ending);
        self.deliver(text, back, false)
    }

    /// Closes the popup and puts `text` where the focus was. `restoring`: it is the abbreviation going back, which
    /// is not copied when it cannot be put in.
    fn deliver(&mut self, text: String, back: u32, restoring: bool) -> Task<Message> {
        let Some(id) = self.surface.take() else {
            return Task::none();
        };
        let service = self.service.clone();
        let deliver = cosmic::task::future(async move {
            tokio::task::spawn_blocking(move || {
                let done = text.is_empty() || service.is_some_and(|s| s.insert(text.clone(), back));
                if restoring {
                    return Message::Leave;
                }
                Message::Delivered { done, text }
            })
            .await
            .unwrap_or(Message::Leave)
        });
        Task::batch([layer_surface::destroy_layer_surface(id), deliver])
    }

    fn cancel(&mut self) -> Task<Message> {
        match self.typed.take() {
            Some(abbreviation) => {
                let (text, back) = ended((abbreviation, 0), &self.ending);
                self.deliver(text, back, true)
            }
            None => cosmic::iced::exit(),
        }
    }

    fn form_key(
        &mut self,
        key: Key,
        modifiers: keyboard::Modifiers,
        repeat: bool,
    ) -> Task<Message> {
        let Some(form) = &mut self.form else {
            return Task::none();
        };
        match key {
            Key::Named(Named::Escape) => return self.cancel(),
            // A key still held from the list must not send the form off.
            Key::Named(Named::Enter) if !repeat && (modifiers.control() || !form.in_box()) => {
                return cosmic::task::message(cosmic::Action::App(Message::Form(
                    form::Msg::Insert,
                )));
            }
            Key::Named(Named::Tab) => {
                form.step(modifiers.shift());
                return form.focus(self.screen);
            }
            Key::Named(Named::ArrowLeft) => form.turn(true),
            Key::Named(Named::ArrowRight) => form.turn(false),
            Key::Character(c) if c == " " => form.turn(false),
            _ => {}
        }
        Task::none()
    }

    fn scroll(&self) -> Task<Message> {
        let y = self.at.saturating_sub(ROWS - 1) as f32 * (result_h() + row_gap());
        operation::scroll_to(
            self.rows.clone(),
            cosmic::iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        )
    }

    fn result<'a>(&self, i: usize, s: &Snippet) -> Element<'a, Message> {
        let chosen = i == self.at;
        let text_line = one_line(&self.lib, s, &self.dates);
        let (title, rest) = if s.name.trim().is_empty() {
            (text_line, Vec::new())
        } else {
            (vec![Shown::Text(s.name.clone())], text_line)
        };
        let one = |t: widget::Text<'a, Theme>| {
            t.wrapping(Wrapping::None)
                .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
        };
        let pill = container(one(text::caption(s.abbreviation.clone())))
            .padding([2, spacing().space_xxs])
            .center_x(Length::Fixed(72.0))
            .class(theme::Container::custom(move |t| {
                let c = t.cosmic();
                let under = if chosen {
                    c.background(false).base
                } else {
                    c.background(false).component.base
                };
                container::Style {
                    background: Some(Background::Color(under.into())),
                    border: Border {
                        radius: c.corner_radii.radius_xl.into(),
                        ..Border::default()
                    },
                    ..Default::default()
                }
            }));
        let words = column::with_capacity(2)
            .push(line(&title, 14.0, cosmic::font::semibold()))
            .push_maybe((!rest.is_empty()).then(|| line(&rest, 12.0, cosmic::font::default())));
        let content = row::with_capacity(2)
            .spacing(spacing().space_xs)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .push(pill)
            .push(words.width(Length::Fill));
        button::custom(content)
            .padding([0, spacing().space_xs])
            .width(Length::Fill)
            .height(Length::Fixed(result_h()))
            .class(row_style(chosen))
            .on_press(Message::Choose(i))
            .into()
    }

    fn panel(&self) -> Element<'_, Message> {
        let field = widget::search_input(fl!("search-snippets"), self.query.as_str())
            .id(self.input.clone())
            .on_input(Message::Query);
        let found = self.found();
        let results: Element<'_, Message> = if found.is_empty() {
            container(text::body(fl!("no-results")))
                .padding(spacing().space_s)
                .center_x(Length::Fill)
                .into()
        } else {
            let rows: Vec<_> = found
                .iter()
                .enumerate()
                .map(|(i, s)| self.result(i, s))
                .collect();
            let height = found.len().min(ROWS) as f32 * (result_h() + row_gap());
            widget::scrollable(column::with_children(rows).spacing(row_gap()))
                .id(self.rows.clone())
                .height(Length::Fixed(height))
                .into()
        };
        let keys = row::with_capacity(5)
            .spacing(spacing().space_s)
            .padding([0, spacing().space_xs])
            .push(key_hint("↑ ↓", fl!("key-choose")))
            .push(key_hint("Enter", fl!("key-insert")))
            .push(key_hint("Ctrl+E", fl!("key-edit")))
            .push(widget::space::horizontal().width(Length::Fill))
            .push(key_hint("Esc", fl!("key-close")));
        let body = column::with_capacity(4)
            .spacing(spacing().space_xxs)
            .push(field)
            .push(results)
            .push(widget::divider::horizontal::default())
            .push(keys);
        card(body.into()).width(Length::Fixed(WIDTH)).into()
    }
}

fn card(content: Element<'_, Message>) -> widget::Container<'_, Message, Theme> {
    container(content)
        .padding(spacing().space_xxs)
        .class(theme::Container::custom(|t| {
            let c = t.cosmic();
            container::Style {
                background: Some(Background::Color(c.primary(false).base.into())),
                text_color: Some(c.primary(false).on.into()),
                icon_color: Some(c.primary(false).on.into()),
                border: Border {
                    radius: c.corner_radii.radius_m.into(),
                    width: 1.0,
                    color: c.primary(false).divider.into(),
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 24.0,
                },
                ..Default::default()
            }
        }))
}

fn row_style(chosen: bool) -> theme::Button {
    fn look(t: &Theme, chosen: bool, over: bool) -> button::Style {
        let c = t.cosmic();
        let mut s = button::Style::new();
        let mut tint: Color = if chosen {
            c.accent_text_color().into()
        } else {
            c.primary(false).on.into()
        };
        tint.a = if chosen {
            0.2
        } else if over {
            0.08
        } else {
            0.0
        };
        s.background = Some(Background::Color(tint));
        s.border_radius = c.corner_radii.radius_s.into();
        s.text_color = Some(c.primary(false).on.into());
        s
    }
    theme::Button::Custom {
        active: Box::new(move |_, t| look(t, chosen, false)),
        disabled: Box::new(move |t| look(t, chosen, false)),
        hovered: Box::new(move |_, t| look(t, chosen, true)),
        pressed: Box::new(move |_, t| look(t, chosen, true)),
    }
}

impl cosmic::Application for Popup {
    type Executor = cosmic::executor::Default;
    /// The connection, and for a typed abbreviation its snippet and what ended its word.
    type Flags = (Option<Arc<Service>>, Option<(u32, String)>);
    type Message = Message;
    const APP_ID: &'static str = crate::APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, (service, asked): Self::Flags) -> (Self, Task<Message>) {
        crate::fl::init();
        let lib = store::read(&crate::snippet_file()).unwrap_or_default();
        // Typing in the search box must not expand anything.
        if let Some(s) = &service {
            let _ = s.client.ask(Ask::Quiet { on: true });
        }
        // Tab is the form's own.
        core.set_keyboard_nav(false);
        let (id, ending) = asked.unzip();
        let snippet = id.and_then(|id| lib.get(id));
        let form = snippet.and_then(|s| Form::new(&lib, s));
        let typed = snippet.and_then(letters).map(str::to_string);
        let (id, open) = surface(true);
        let mut popup = Popup {
            core,
            service,
            lib,
            dates: Dates::now(),
            query: String::new(),
            at: 0,
            recent: recent::read(),
            surface: Some(id),
            note: None,
            form,
            typed,
            ending: ending.unwrap_or_default(),
            input: widget::Id::new("shorthand-popup-search"),
            rows: widget::Id::new(form::SCROLL),
            screen: None,
        };
        // The box has to be drawn before it can take the keyboard.
        let focus = cosmic::task::future(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            Message::Focus
        });
        // Nothing left to ask: the abbreviation goes back.
        let first = if popup.typed.is_some() && popup.form.is_none() {
            popup.cancel()
        } else {
            focus
        };
        (popup, Task::batch([open, first]))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Query(q) => {
                self.query = q;
                self.at = 0;
                return self.scroll();
            }
            Message::Focus => {
                return match &mut self.form {
                    Some(form) => form.focus(self.screen),
                    None => widget::text_input::focus(self.input.clone()),
                };
            }
            Message::Form(msg) => {
                let Some(form) = &mut self.form else {
                    return Task::none();
                };
                form.update(&msg);
                match msg {
                    form::Msg::Insert => {
                        let (snippet, answers) = (form.snippet.clone(), form.answers.clone());
                        return self.fill_in(&snippet, &answers);
                    }
                    form::Msg::Cancel => return self.cancel(),
                    _ => {}
                }
            }
            Message::Key(key, modifiers, repeat) => {
                if self.surface.is_none() {
                    return Task::none();
                }
                if self.form.is_some() {
                    return self.form_key(key, modifiers, repeat);
                }
                let ctrl = modifiers.control();
                let last = self.found().len().saturating_sub(1);
                match key {
                    Key::Named(Named::Escape) => return cosmic::iced::exit(),
                    Key::Named(Named::Enter) => return self.choose(),
                    Key::Named(Named::ArrowDown) => {
                        self.at = (self.at + 1).min(last);
                        return self.scroll();
                    }
                    Key::Named(Named::ArrowUp) => {
                        self.at = self.at.saturating_sub(1);
                        return self.scroll();
                    }
                    Key::Character(c) if ctrl && c.eq_ignore_ascii_case("e") => {
                        if let Some(s) = self.found().get(self.at) {
                            crate::start(&["--show", &s.id.to_string()]);
                        }
                        return cosmic::iced::exit();
                    }
                    _ => {}
                }
            }
            Message::Choose(i) => {
                self.at = i;
                return self.choose();
            }
            Message::Close => return cosmic::iced::exit(),
            Message::Delivered { done: true, .. } | Message::Leave => return cosmic::iced::exit(),
            Message::Delivered { done: false, text } => {
                if !clip::copy(&text) {
                    return cosmic::iced::exit();
                }
                let (id, open) = surface(false);
                self.note = Some((id, fl!("copied")));
                let asked = another_asked();
                let leave = cosmic::task::future(async {
                    let lasts = std::pin::pin!(tokio::time::sleep(NOTE_LASTS));
                    futures::future::select(lasts, asked).await;
                    Message::Leave
                });
                return Task::batch([open, leave]);
            }
            Message::Sized(id, height) => {
                if self.surface == Some(id) {
                    self.screen = Some(height);
                }
            }
            Message::Nothing => {}
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        event::listen_with(|e, _, id| match e {
            Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => {
                Some(Message::Sized(id, size.height))
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => Some(Message::Key(key, modifiers, repeat)),
            _ => None,
        })
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        let c = theme::active();
        let on: Color = c.cosmic().primary(false).on.into();
        Some(cosmic::iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: on,
            icon_color: on,
        })
    }

    fn view(&self) -> Element<'_, Message> {
        widget::space::horizontal().into()
    }

    fn view_window(&self, id: window::Id) -> Element<'_, Message> {
        if let Some((note, words)) = &self.note
            && *note == id
        {
            let line = row::with_capacity(2)
                .spacing(spacing().space_xs)
                .align_y(Alignment::Center)
                .push(icon::from_name("edit-paste-symbolic").size(16))
                .push(text::body(words.as_str()));
            return container(card(
                container(line)
                    .padding([spacing().space_xxxs, spacing().space_xxs])
                    .into(),
            ))
            .center(Length::Fill)
            .into();
        }
        if self.surface != Some(id) {
            return widget::space::horizontal().into();
        }
        // A press on the panel stays there; one beside it closes the list. A form keeps what was written in it.
        let content: Element<'_, Message> = match &self.form {
            Some(form) => card(
                form.view(&self.lib, &self.dates, self.screen)
                    .map(Message::Form),
            )
            .width(Length::Fixed(WIDTH))
            .into(),
            None => self.panel(),
        };
        let panel = widget::mouse_area(content).on_press(Message::Nothing);
        // The top edge stays where it is, however tall the panel is.
        let placed = column::with_capacity(2)
            .align_x(Alignment::Center)
            .push(widget::space::vertical().height(Length::FillPortion(1)))
            .push(container(panel).height(Length::FillPortion(4)));
        widget::mouse_area(
            container(placed)
                .center_x(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(if self.form.is_some() {
            Message::Nothing
        } else {
            Message::Close
        })
        .into()
    }
}

fn open(service: Option<Arc<Service>>, asked: Option<(u32, String)>) -> bool {
    let settings = Settings::default()
        .no_main_window(true)
        .exit_on_close(false);
    match cosmic::app::run::<Popup>(settings, (service, asked)) {
        Ok(()) => true,
        Err(_) => {
            cosmic_ext_log::error!("popup-failed", "The search popup stopped with an error");
            false
        }
    }
}

/// Where the popup that shows its note listens for the next one.
fn note_socket() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let display = display.rsplit('/').next().unwrap_or_default();
    Some(PathBuf::from(dir).join(format!("{}.{display}.note.sock", crate::NAME)))
}

/// Resolves when a new popup wants the note gone. Without a socket it never does.
fn another_asked() -> futures::channel::oneshot::Receiver<()> {
    let (tx, rx) = futures::channel::oneshot::channel();
    let listener = note_socket().and_then(|path| {
        let _ = std::fs::remove_file(&path);
        UnixListener::bind(path).ok()
    });
    std::thread::spawn(move || match listener {
        Some(l) if l.accept().is_ok() => {
            let _ = tx.send(());
        }
        // Held, so that the note lasts its time.
        _ => {
            std::thread::sleep(NOTE_LASTS * 2);
            drop(tx);
        }
    });
    rx
}

/// The lock of the one popup. A popup that only shows its note closes and gives it up. None: another is in use.
fn only_popup() -> Option<std::fs::File> {
    if let Some(lock) = crate::claim("search") {
        return Some(lock);
    }
    UnixStream::connect(note_socket()?).ok()?;
    crate::serve::claim_within("search", PATIENCE)
}

pub fn run() {
    // A second press of the shortcut while the popup is up does nothing.
    let Some(_only) = only_popup() else {
        return;
    };
    // Before the popup opens: afterwards the popup has the focus.
    let service = Service::open().map(Arc::new);
    open(service, None);
}

/// The form for the snippet `id`, whose abbreviation was just taken away, with `ending` typed after it. Where it
/// cannot open, both go back.
pub fn fill(id: u32, ending: String) {
    let service = Service::open().map(Arc::new);
    let only = only_popup();
    if only.is_some() && open(service.clone(), Some((id, ending.clone()))) {
        return;
    }
    let lib = store::read(&crate::snippet_file()).unwrap_or_default();
    if let (Some(service), Some(typed)) = (service, lib.get(id).and_then(letters)) {
        service.insert(format!("{typed}{ending}"), 0);
    }
}
