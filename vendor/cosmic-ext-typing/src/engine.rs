//! Finds abbreviations in what is typed and says what to do about them. It knows nothing of the desktop: keys and news
//! of the text field go in, with the time, and orders come out.
//!
//! The key that completes an abbreviation is held back, and all that follow, until the text is in: programs take
//! inserted text and key presses by two ways, and one can overtake the other.

use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::proto::{Snippet, When};

use unicode_segmentation::UnicodeSegmentation;

/// How long the field gets to report the letters before the last one. After that they are removed with Backspace.
const REPORT: Duration = Duration::from_millis(80);
/// Between the Backspaces and the text, and how much longer for each one beyond the first few: text that comes earlier
/// goes in before the last of them.
const ERASE: Duration = Duration::from_millis(30);
const ERASE_EACH: Duration = Duration::from_millis(4);
/// The same in a field that reports its text, which it works out anew each time.
const ERASE_REPORTED: Duration = Duration::from_millis(8);
const ERASE_FEW: usize = 8;
/// How long the field gets to say that the text is in.
const TAKE: Duration = Duration::from_millis(60);
/// How long the app gets to make a text.
const ANSWER: Duration = Duration::from_millis(1000);
/// Letters this far apart belong to no abbreviation: the user may have clicked elsewhere, which nobody tells.
const PAUSE: Duration = Duration::from_secs(10);
/// An undo by key presses takes out no longer a text than this.
const MOST_ERASED: usize = 300;

/// What a key press adds to the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Text(String),
    /// A letter made of several keys. The program is still at it when the last one arrives, so none is held back.
    Composed(String),
    Backspace,
    /// Return or Enter alone. It ends a word, and what was typed before is no longer in front of the cursor.
    Enter,
    /// Shift alone, or an accent that waits for its letter.
    Nothing,
    /// An arrow, a shortcut: what was typed before is no longer in front of the cursor.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Key {
        time: u32,
        code: u32,
        down: bool,
        said: Said,
    },
    /// Modifiers held, latched, locked, and the layout.
    Mods([u32; 4]),
}

/// An order to whoever talks to the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Key {
        time: u32,
        code: u32,
        down: bool,
    },
    Mods([u32; 4]),
    /// Presses Backspace this often.
    Erase(usize),
    /// Has the field delete this many bytes before and after the cursor, together with the `Put` that follows.
    Cut(usize, usize),
    Put(String),
    /// Presses Left this often.
    Left(u32),
    /// Presses Right this often.
    Right(u32),
    /// Asks the app of snippet `of` for its text. `ending`: what was typed after the abbreviation, for one that
    /// waits for the end of the word.
    Want {
        request: u64,
        of: usize,
        ending: String,
    },
    Used(usize),
}

/// Whether line breaks may go in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lines {
    /// A terminal, or a program that may be one: a line break runs a command.
    #[default]
    No,
    /// A program with a terminal in the same window: only where the field reports the letters just typed.
    IfSeen,
    Yes,
}

/// The characters that arrive intact. An abbreviation for others stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Takes {
    #[default]
    All,
    /// Programs made with Chromium take the first 65,536 characters of Unicode as key presses, and cut others down.
    NoEmoji,
    Only(Rc<HashSet<char>>),
}

/// What the text field says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    /// The window it is in.
    pub window: u32,
    pub active: bool,
    /// There is no field, but the program takes text as key presses.
    pub keys: bool,
    pub secret: bool,
    /// The end of the text before the cursor, if the field reports it.
    pub before: Option<String>,
    /// How many bytes before the cursor it reports. Some report no more than the paragraph.
    pub reported: usize,
    /// Some of its text is selected.
    pub selection: bool,
    pub lines: Lines,
    pub takes: Takes,
}

impl Field {
    pub fn is_open(&self) -> bool {
        (self.active || self.keys) && !self.secret
    }
    fn takes(&self, text: &str) -> bool {
        text.chars().all(|c| match &self.takes {
            Takes::All => true,
            Takes::NoEmoji => c <= '\u{ffff}',
            Takes::Only(these) => c == '\n' || these.contains(&c),
        })
    }
}

#[derive(Debug)]
struct Match {
    /// The snippet. None: an expansion is being taken back.
    of: Option<usize>,
    window: u32,
    /// The letters to remove, in front of the cursor and behind it.
    sofar: String,
    after: String,
    /// The key that is held back, and whether it goes in after the text.
    key: Input,
    goes_on: bool,
    text: Option<(String, u32)>,
    request: u64,
    /// The field did not report the letters typed, and they went by Backspaces.
    by_keys: bool,
    /// What it reported when the text went in, or when an expansion began to be taken back.
    old: Option<String>,
    /// How long the program gets for the Backspaces.
    erasing: Duration,
}

/// The last expansion, as long as a Backspace takes it back.
#[derive(Debug)]
struct Undo {
    window: u32,
    /// The abbreviation and what ended it.
    typed: String,
    /// What the expansion put in front of the cursor, and behind it.
    before: String,
    after: String,
    /// The expansion went by Backspaces, and the field has not reported its text. Chromium does not: what it reports
    /// says nothing about the text in front of the cursor.
    by_keys: bool,
    /// What the field reported when the text went in, until it reports that text. Firefox is a step behind, and goes
    /// on with the old report until the next key.
    old: Option<String>,
    until: Instant,
}

/// What a key press calls for.
enum Hit {
    /// An abbreviation is complete: its snippet, the letters that are in the field, and whether the key itself goes in
    /// after the text.
    Abbreviation(usize, String, bool),
    Undo(Undo),
}

#[derive(Debug)]
enum Step {
    Idle,
    /// Found. The text may still be on its way from the app, and the letters on their way to the field.
    Found(Match),
    Erased(Match),
    Sent(Match),
}

pub struct Engine {
    snippets: Vec<Snippet>,
    quiet: bool,
    /// The end of what was typed. Never longer than the longest abbreviation and one letter.
    typed: String,
    last_key: Option<Instant>,
    /// The key pressed last, while it is down, and when that was by the keyboard's clock.
    down: Option<(u32, u32)>,
    /// A key that is down longer than this repeats.
    repeat: u32,
    waiting: VecDeque<Input>,
    step: Step,
    since: Instant,
    field: Field,
    mods: [u32; 4],
    /// Keys whose press was held back for good. Nobody shall hear of their release.
    swallowed: Vec<u32>,
    undo: Option<Undo>,
    /// The Backspace that took an expansion back, while it is down: its code, and the time by the keyboard's clock and
    /// ours at which the program gets to know of it, to repeat it.
    held: Option<(u32, u32, Instant)>,
    requests: u64,
    acts: Vec<Act>,
}

impl Engine {
    pub fn new(now: Instant) -> Engine {
        Engine {
            snippets: Vec::new(),
            quiet: false,
            typed: String::new(),
            last_key: None,
            down: None,
            repeat: 600,
            waiting: VecDeque::new(),
            step: Step::Idle,
            since: now,
            field: Field::default(),
            mods: [0; 4],
            swallowed: Vec::new(),
            undo: None,
            held: None,
            requests: 0,
            acts: Vec::new(),
        }
    }

    /// The orders since the last call.
    pub fn acts(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.acts)
    }

    /// Ends an expansion that is under way, and passes on all keys that wait for it.
    pub fn drain(&mut self) {
        self.give_up();
        while let Some(i) = self.waiting.pop_front() {
            self.pass(i);
        }
        self.forget();
    }

    /// `Act::Want` and `Act::Used` name a snippet by its place in this list. Do the orders of `drain` before.
    pub fn set_snippets(&mut self, list: Vec<Snippet>) {
        self.drain();
        self.snippets = list;
        for s in &mut self.snippets {
            // Without letters it would be found everywhere, and with one an app would hear of every such key.
            if s.abbreviation.trim().chars().nth(1).is_none() {
                s.abbreviation.clear();
            }
        }
    }

    /// `ms`: how long a key is down before it repeats.
    pub fn set_repeat(&mut self, ms: u32) {
        self.repeat = ms;
    }

    pub fn set_quiet(&mut self, on: bool) {
        if std::mem::replace(&mut self.quiet, on) != on {
            self.forget();
        }
    }

    /// As much of the end of a text as an abbreviation can be long, and at least one character.
    pub fn end_of<'a>(&self, text: &'a str) -> &'a str {
        let longest = self.snippets.iter().map(|s| s.abbreviation.chars().count()).max();
        let from = text.char_indices().rev().take(longest.unwrap_or(0).max(1)).last();
        &text[from.map_or(0, |(at, _)| at)..]
    }

    /// Whether the program with the focus can read all of this text.
    pub fn takes(&self, text: &str) -> bool {
        self.field.takes(text)
    }

    /// The text as this field should get it, and the steps from its end to the place of the cursor.
    pub fn fit(&self, text: &str, back: u32) -> (String, u32) {
        self.fitted(text, back, self.field.before.is_some())
    }

    /// `seen`: the field reports the letters before the text.
    fn fitted(&self, text: &str, back: u32, seen: bool) -> (String, u32) {
        match self.field.lines {
            Lines::Yes => (text.to_string(), back),
            Lines::IfSeen if seen => (text.to_string(), back),
            Lines::IfSeen | Lines::No => one_line(text, back),
        }
    }

    /// The letters typed so far no longer count, and neither does the last expansion: another window, the mouse, or
    /// text that an app put in.
    pub fn forget(&mut self) {
        self.typed.clear();
        self.undo = None;
        self.held = None;
    }

    /// Whether an abbreviation typed here would turn into its text.
    pub fn is_open(&self) -> bool {
        self.field.is_open()
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.step, Step::Idle) && self.waiting.is_empty()
    }

    /// When `tick` has to be called next.
    pub fn deadline(&self) -> Option<Instant> {
        match &self.step {
            Step::Idle => {
                let held = self.held.map(|(_, _, at)| at);
                self.undo.iter().map(|u| u.until).chain(held).min()
            }
            Step::Found(m) if m.text.is_none() => Some(self.since + ANSWER),
            Step::Found(_) => Some(self.since + REPORT),
            Step::Erased(m) => Some(self.since + m.erasing),
            Step::Sent(_) => Some(self.since + TAKE),
        }
    }

    pub fn input(&mut self, i: Input, now: Instant) {
        self.waiting.push_back(i);
        self.pump(now);
    }

    /// The field has said something.
    pub fn set_field(&mut self, field: Field, now: Instant) {
        if !field.is_open() || field.window != self.field.window {
            self.forget();
        }
        self.field = field;
        if let Some(mut u) = self.undo.take() {
            if self.reports(&u.before) {
                (u.by_keys, u.old) = (false, None);
            }
            self.undo = Some(u);
        }
        if let Step::Sent(_) = self.step {
            self.finish(now);
        } else {
            self.tick(now);
        }
    }

    /// The app's answer to `Act::Want`.
    pub fn answer(&mut self, request: u64, text: Option<(String, u32)>, now: Instant) {
        if let Step::Found(m) = &mut self.step
            && m.request == request
            && m.text.is_none()
        {
            if text.is_some() {
                m.text = text;
                self.tick(now);
            } else {
                self.give_up();
                self.pump(now);
            }
        }
    }

    pub fn tick(&mut self, now: Instant) {
        let waited = now.saturating_duration_since(self.since);
        match std::mem::replace(&mut self.step, Step::Idle) {
            Step::Idle => {
                self.undo.take_if(|u| now >= u.until);
                if let Some((code, time, _)) = self.held.take_if(|(_, _, at)| now >= *at) {
                    self.swallowed.retain(|c| *c != code);
                    self.acts.push(Act::Key { time, code, down: true });
                }
            }
            Step::Found(m) => {
                let gone = !self.is_in(&m);
                let garbled = m.text.as_ref().is_some_and(|(t, _)| !self.field.takes(t));
                if gone || garbled || m.text.is_none() && waited >= ANSWER {
                    self.step = Step::Found(m);
                    self.give_up();
                    return self.pump(now);
                }
                let reported = self.field.before.as_ref();
                if m.text.is_none() {
                    self.step = Step::Found(m);
                } else if reported.is_some_and(|b| match m.of {
                    Some(_) => b.ends_with(&m.sofar),
                    None => m.old.as_ref() != Some(b) && is_end(b, &m.sofar) && self.field.reported >= m.sofar.len(),
                }) {
                    self.cut(m, now);
                } else if reported.is_none() || waited >= REPORT {
                    self.erase(m, now);
                } else {
                    self.step = Step::Found(m);
                }
            }
            Step::Erased(m) => {
                if waited < m.erasing {
                    self.step = Step::Erased(m);
                } else {
                    self.put(m, false, now);
                }
            }
            Step::Sent(m) => {
                self.step = Step::Sent(m);
                if waited >= TAKE {
                    self.finish(now);
                }
            }
        }
    }

    /// `seen`: the field reports the letters before the text.
    fn put(&mut self, mut m: Match, seen: bool, now: Instant) {
        // Text meant for one window never goes into another.
        if !self.is_in(&m) {
            m.text = None;
        }
        if let Some((text, back)) = &mut m.text {
            (*text, *back) = self.fitted(text, *back, seen);
            self.acts.push(Act::Put(text.clone()));
            if let Some(of) = m.of {
                self.acts.push(Act::Used(of));
                m.by_keys = !seen;
                m.old = self.field.before.clone();
            }
        }
        self.since = now;
        self.step = Step::Sent(m);
    }

    fn is_in(&self, m: &Match) -> bool {
        self.field.is_open() && self.field.window == m.window
    }

    fn finish(&mut self, now: Instant) {
        let Step::Sent(m) = std::mem::replace(&mut self.step, Step::Idle) else {
            return;
        };
        let back = m.text.as_ref().map_or(0, |(_, back)| *back);
        let back = if self.is_in(&m) { back } else { 0 };
        self.typed.clear();
        let undo = self.undo_of(&m, now);
        // With an empty text the app puts the ending in itself, after a text that comes later. Enter is left out then,
        // so nothing is sent before the person has seen the text.
        let later = m.text.as_ref().is_some_and(|(t, _)| t.is_empty());
        if m.goes_on && !later {
            // The space belongs behind the text, not where the cursor goes.
            self.acts.push(Act::Mods(self.mods));
            // Enter may have sent the text, and the place in it is gone.
            let stays = !matches!(m.key, Input::Key { said: Said::Enter, .. });
            self.pass(m.key);
            if back > 0 && stays {
                self.acts.push(Act::Mods([0, 0, self.mods[2], self.mods[3]]));
                self.acts.push(Act::Left(back + 1));
                self.acts.push(Act::Mods(self.mods));
            }
        } else {
            if back > 0 {
                self.acts.push(Act::Left(back));
            }
            self.acts.push(Act::Mods(self.mods));
            if let Input::Key { code, .. } = m.key {
                self.swallowed.push(code);
            }
        }
        self.undo = undo;
        self.pump(now);
    }

    /// How to take back the expansion that is done. None where it cannot be: nothing went in, or Enter ended the word
    /// and may have sent the text.
    fn undo_of(&self, m: &Match, now: Instant) -> Option<Undo> {
        let (of, (text, back)) = (m.of?, m.text.as_ref()?);
        let ending = match &m.key {
            Input::Key { said: Said::Enter, .. } => return None,
            Input::Key {
                said: Said::Text(t), ..
            } if m.goes_on => t.as_str(),
            _ => "",
        };
        if text.is_empty() || !self.is_in(m) {
            return None;
        }
        let (before, after) = text.split_at(cursor_at(text, *back));
        let (mut before, mut after) = (before.to_string(), after.to_string());
        // The ending went in at the end of the text.
        if *back > 0 {
            after.push_str(ending);
        } else {
            before.push_str(ending);
        }
        Some(Undo {
            window: m.window,
            typed: format!("{}{ending}", self.snippets[of].abbreviation),
            before,
            after,
            by_keys: m.by_keys && !self.reports(text),
            old: m.old.clone().filter(|_| !self.reports(text)),
            until: now + PAUSE,
        })
    }

    /// Whether the field says that this text is in front of the cursor.
    fn reports(&self, text: &str) -> bool {
        self.field.before.as_deref().is_some_and(|b| is_end(b, text))
    }

    /// Takes the expansion out and puts the abbreviation back, on the steps that an expansion takes. False: the text in
    /// front of the cursor may not be the one that was put in, or it is too long to erase.
    fn take_back(&mut self, u: Undo, key: Input, now: Instant) -> bool {
        if u.window != self.field.window || self.field.selection {
            return false;
        }
        let erase = u.after.graphemes(true).count() + u.before.graphemes(true).count();
        // Whether the field knows what is in it. None: it does not say.
        let knows = match self.field.before.as_deref() {
            Some(b) if is_end(b, &u.before) => Some(self.field.reported >= u.before.len()),
            // Some fields turn a space at the end into one that does not break.
            Some(b) if u.by_keys || u.old.as_deref() == Some(b) || is_end(&b.replace('\u{a0}', " "), &u.before) => {
                Some(false)
            }
            Some(_) => return false,
            None => None,
        };
        if knows != Some(true) && erase > MOST_ERASED {
            return false;
        }
        if let Input::Key { time, code, .. } = key {
            let delay = Duration::from_millis(self.repeat.into());
            self.held = Some((code, time.wrapping_add(self.repeat), now + delay));
        }
        let mut m = Match {
            of: None,
            window: u.window,
            sofar: u.before,
            after: u.after,
            key,
            goes_on: false,
            text: Some((u.typed, 0)),
            request: 0,
            by_keys: false,
            old: None,
            erasing: ERASE,
        };
        self.acts.push(Act::Mods([0, 0, self.mods[2], self.mods[3]]));
        self.since = now;
        let last = m.sofar.grapheme_indices(true).next_back().map(|(at, _)| at);
        match (knows, last) {
            (Some(true), _) => self.cut(m, now),
            // It reports what it holds after the next key, and can delete only what it reported.
            (Some(false), Some(at)) if at > 0 => {
                m.sofar.truncate(at);
                m.old = self.field.before.clone();
                self.acts.push(Act::Erase(1));
                self.step = Step::Found(m);
            }
            _ => self.erase(m, now),
        }
        true
    }

    /// Has the field delete the letters that are to go, and puts the text in.
    fn cut(&mut self, m: Match, now: Instant) {
        self.acts.push(Act::Mods([0, 0, self.mods[2], self.mods[3]]));
        self.acts.push(Act::Cut(m.sofar.len(), m.after.len()));
        self.put(m, true, now);
    }

    /// Deletes them by key presses.
    fn erase(&mut self, mut m: Match, now: Instant) {
        let right = m.after.graphemes(true).count();
        // An abbreviation's letters went in one by one.
        let left = match m.of {
            Some(_) => m.sofar.chars().count(),
            None => m.sofar.graphemes(true).count(),
        };
        let pressed = right + left;
        let each = if self.field.before.is_some() {
            ERASE_REPORTED
        } else {
            ERASE_EACH
        };
        m.erasing = ERASE + each * pressed.saturating_sub(ERASE_FEW) as u32;
        self.acts.push(Act::Mods([0, 0, self.mods[2], self.mods[3]]));
        if right > 0 {
            self.acts.push(Act::Right(right as u32));
        }
        self.acts.push(Act::Erase(pressed));
        self.since = now;
        self.step = Step::Erased(m);
    }

    /// Leaves an abbreviation as it is: the key that was held back goes in.
    fn give_up(&mut self) {
        match std::mem::replace(&mut self.step, Step::Idle) {
            Step::Found(m) => {
                self.pass(m.key);
                self.typed.clear();
            }
            // The letters are gone already. The text has to follow.
            Step::Erased(m) => {
                self.put(m, false, self.since);
                self.finish(self.since);
            }
            Step::Sent(m) => {
                self.step = Step::Sent(m);
                self.finish(self.since);
            }
            Step::Idle => {}
        }
    }

    fn pass(&mut self, i: Input) {
        match i {
            Input::Key { time, code, down, .. } => self.acts.push(Act::Key { time, code, down }),
            Input::Mods(m) => {
                self.mods = m;
                self.acts.push(Act::Mods(m));
            }
        }
    }

    /// Passes keys on until one completes an abbreviation.
    fn pump(&mut self, now: Instant) {
        while matches!(self.step, Step::Idle) {
            let Some(i) = self.waiting.pop_front() else {
                return;
            };
            if let Input::Key { code, down, .. } = i
                && let Some(at) = self.swallowed.iter().position(|c| *c == code)
            {
                self.swallowed.remove(at);
                if !down {
                    // The program never heard of this key, so it did not repeat it.
                    self.down.take_if(|(c, _)| *c == code);
                    self.held.take_if(|(c, _, _)| *c == code);
                    continue;
                }
            }
            match self.found(&i, now) {
                Some(Hit::Undo(u)) => {
                    if !self.take_back(u, i.clone(), now) {
                        self.pass(i);
                    }
                }
                Some(Hit::Abbreviation(of, sofar, goes_on)) => {
                    self.requests += 1;
                    let s = &self.snippets[of];
                    let text = s.text.clone().map(|t| (t, s.back));
                    if text.is_none() {
                        let ending = match &i {
                            Input::Key {
                                said: Said::Text(t), ..
                            } if goes_on => t.clone(),
                            _ => String::new(),
                        };
                        self.acts.push(Act::Want {
                            request: self.requests,
                            of,
                            ending,
                        });
                    }
                    self.since = now;
                    self.step = Step::Found(Match {
                        of: Some(of),
                        window: self.field.window,
                        sofar,
                        after: String::new(),
                        key: i,
                        goes_on,
                        text,
                        request: self.requests,
                        by_keys: false,
                        old: None,
                        erasing: ERASE,
                    });
                    self.tick(now);
                }
                None => self.pass(i),
            }
        }
    }

    /// Notes a key, and says what it calls for.
    fn found(&mut self, i: &Input, now: Instant) -> Option<Hit> {
        let Input::Key { time, code, down, said } = i else {
            return None;
        };
        // The program repeats a held key by itself, and nobody knows how often it did.
        if self
            .down
            .is_some_and(|(_, since)| time.wrapping_sub(since) >= self.repeat)
        {
            self.forget();
        }
        if !down {
            self.down.take_if(|(c, _)| c == code);
            return None;
        }
        // Shift and its like do not repeat.
        if *said != Said::Nothing {
            self.down = Some((*code, *time));
        }
        if self
            .last_key
            .replace(now)
            .is_some_and(|t| now.saturating_duration_since(t) > PAUSE)
        {
            self.forget();
        }
        let can = !self.quiet && self.field.is_open();
        // Any other key than the Backspace right after an expansion ends the chance to take it back.
        let undo = match said {
            Said::Nothing => None,
            _ => {
                self.held = None;
                self.undo.take()
            }
        };
        let text = match said {
            Said::Text(t) if can => t.as_str(),
            // As a line break it ends a word, and no abbreviation holds one.
            Said::Enter if can => "\n",
            Said::Composed(t) if can => {
                self.typed.push_str(t);
                return None;
            }
            Said::Nothing => return None,
            Said::Backspace => {
                self.typed.pop();
                return undo.filter(|u| can && now < u.until).map(Hit::Undo);
            }
            _ => {
                self.forget();
                return None;
            }
        };
        let ends_word = !text.chars().all(char::is_alphanumeric);
        let whole = format!("{}{text}", self.typed);
        // The longest one: ";addr" before "addr".
        let best = self
            .snippets
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.abbreviation.is_empty())
            .filter(|(_, s)| match s.when {
                When::AtOnce => stands_alone(&whole, &s.abbreviation),
                When::AfterWord => ends_word && stands_alone(&self.typed, &s.abbreviation),
            })
            .max_by_key(|(_, s)| s.abbreviation.len());
        if let Some((of, s)) = best {
            let goes_on = s.when == When::AfterWord;
            let sofar = if goes_on {
                s.abbreviation.clone()
            } else {
                // One key can give several letters, more than the abbreviation has.
                let more = s.abbreviation.len().saturating_sub(text.len());
                s.abbreviation.get(..more)?.to_string()
            };
            return Some(Hit::Abbreviation(of, sofar, goes_on));
        }
        if *said == Said::Enter {
            self.forget();
            return None;
        }
        self.typed = whole;
        let most = self
            .snippets
            .iter()
            .map(|s| s.abbreviation.chars().count())
            .max()
            .unwrap_or(0)
            + 1;
        let extra = self.typed.chars().count().saturating_sub(most);
        self.typed = self.typed.chars().skip(extra).collect();
        None
    }
}

/// The text without line breaks and other characters that a terminal acts on. `back`: the steps from its end to the
/// place of the cursor, which are fewer afterward.
pub fn one_line(text: &str, back: u32) -> (String, u32) {
    let before = joined(&text[..cursor_at(text, back)]);
    let all = joined(text);
    let back = all[before.len()..].graphemes(true).count() as u32;
    (all, back)
}

/// Where the cursor is that many steps from the end of a text, in bytes.
fn cursor_at(text: &str, back: u32) -> usize {
    let after = text.grapheme_indices(true).rev().take(back as usize).last();
    after.map_or(text.len(), |(at, _)| at)
}

/// Whether a report ends with this text. A field may report no more than the end of a long one.
fn is_end(reported: &str, text: &str) -> bool {
    reported.ends_with(text) || !reported.is_empty() && text.ends_with(reported)
}

fn joined(text: &str) -> String {
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !breaks(c) {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

/// `typed` ends with `abbreviation`, and it is not the end of a longer word: "brb" is not in "abrb".
fn stands_alone(typed: &str, abbreviation: &str) -> bool {
    typed.strip_suffix(abbreviation).is_some_and(|before| {
        let starts_word = abbreviation.starts_with(char::is_alphanumeric);
        !(starts_word && before.ends_with(char::is_alphanumeric))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text field and a clock around the engine. The field does what it is told and reports it, if it is one that
    /// reports.
    struct Desk {
        e: Engine,
        now: Instant,
        reports: bool,
        text: String,
        /// Where the cursor is, from the end.
        back: usize,
        acts: Vec<Act>,
        codes: Vec<char>,
    }

    impl Desk {
        fn new(reports: bool, list: &[(&str, &str)]) -> Desk {
            let now = Instant::now();
            let mut d = Desk {
                e: Engine::new(now),
                now,
                reports,
                text: String::new(),
                back: 0,
                acts: Vec::new(),
                codes: Vec::new(),
            };
            d.e.set_snippets(
                list.iter()
                    .enumerate()
                    .map(|(i, (a, t))| Snippet {
                        id: i as u32,
                        abbreviation: a.to_string(),
                        text: Some(t.to_string()),
                        ..Snippet::default()
                    })
                    .collect(),
            );
            d.report();
            d
        }
        fn field(&self) -> Field {
            Field {
                window: 1,
                active: true,
                keys: false,
                secret: false,
                before: self
                    .reports
                    .then(|| self.text[..self.text.len() - self.back].to_string()),
                reported: self.text.len() - self.back,
                selection: false,
                lines: Lines::Yes,
                takes: Takes::All,
            }
        }
        fn report(&mut self) {
            self.e.set_field(self.field(), self.now);
            self.obey();
        }
        fn obey(&mut self) {
            for a in self.e.acts() {
                self.acts.push(a.clone());
                match a {
                    Act::Key { code, down: true, .. } => {
                        let c = self.codes[code as usize];
                        if c == '\u{8}' {
                            self.text.pop();
                        } else {
                            self.text.push(c);
                        }
                    }
                    Act::Erase(n) => (0..n).for_each(|_| {
                        self.text.pop();
                    }),
                    Act::Cut(before, after) => {
                        let at = self.text.len() - self.back;
                        self.text.replace_range(at - before..at + after, "");
                        self.back -= after;
                    }
                    Act::Put(t) => self.text.push_str(&t),
                    Act::Left(n) => self.back += n as usize,
                    Act::Right(n) => self.back -= n as usize,
                    _ => {}
                }
            }
        }
        fn key(&mut self, c: char, said: Said) {
            let code = self.codes.len() as u32;
            self.codes.push(c);
            for down in [true, false] {
                let said = said.clone();
                let time = 0;
                self.e.input(Input::Key { time, code, down, said }, self.now);
            }
            self.obey();
        }
        fn wait(&mut self, ms: u64) {
            for _ in 0..ms {
                self.now += Duration::from_millis(1);
                self.e.tick(self.now);
                self.obey();
            }
        }
        /// `gap`: milliseconds between two keys. The field reports in the middle of each.
        fn types(&mut self, s: &str, gap: u64) {
            for c in s.chars() {
                self.key(c, Said::Text(c.into()));
                self.wait(gap / 2);
                self.report();
                self.wait(gap - gap / 2);
            }
        }
        fn pressed(&self) -> usize {
            let down = |a: &&Act| matches!(a, Act::Key { down: true, .. });
            self.acts.iter().filter(down).count()
        }
        fn released(&self) -> usize {
            let up = |a: &&Act| matches!(a, Act::Key { down: false, .. });
            self.acts.iter().filter(up).count()
        }
    }

    const TWO: [(&str, &str); 2] = [(";adr", "42 Example Street"), (";sig", "Best,\nPat")];

    #[test]
    fn an_abbreviation_becomes_its_text_however_fast_one_types() {
        for reports in [true, false] {
            for gap in [2, 24, 70, 300] {
                let mut d = Desk::new(reports, &TWO);
                d.types("hi ;adrx yes ;sigz", gap);
                d.wait(500);
                assert_eq!(
                    d.text, "hi 42 Example Streetx yes Best,\nPatz",
                    "reports {reports}, {gap} ms"
                );
                assert_eq!(d.pressed(), d.released(), "no key hangs");
                assert!(d.e.is_idle());
            }
        }
    }

    #[test]
    fn a_field_that_reports_old_text_gets_backspaces() {
        let mut d = Desk::new(true, &TWO);
        for c in ";adr".chars() {
            d.key(c, Said::Text(c.into()));
        }
        assert!(!d.acts.iter().any(|a| matches!(a, Act::Erase(_) | Act::Cut(..))));
        d.wait(200);
        assert_eq!(d.text, "42 Example Street");
        assert!(d.acts.contains(&Act::Erase(3)));
    }

    #[test]
    fn nothing_expands_in_a_password_field_or_without_a_field() {
        for (active, secret) in [(true, true), (false, false)] {
            let mut d = Desk::new(false, &TWO);
            let field = Field {
                active,
                secret,
                ..d.field()
            };
            d.e.set_field(field, d.now);
            for c in ";adr".chars() {
                d.key(c, Said::Text(c.into()));
            }
            assert_eq!(d.text, ";adr");
            assert_eq!(d.e.typed, "", "and nothing is remembered");
        }
    }

    #[test]
    fn only_the_end_of_what_is_typed_is_remembered() {
        let mut d = Desk::new(false, &TWO);
        d.types("a long letter to a friend", 10);
        assert_eq!(d.e.typed, "riend");
    }

    #[test]
    fn what_moves_the_cursor_ends_an_abbreviation() {
        for between in [Said::Other, Said::Nothing] {
            let mut d = Desk::new(false, &TWO);
            d.types(";ad", 10);
            d.key('_', between.clone());
            d.types("r", 10);
            d.wait(200);
            let expanded = d.text.contains("Example");
            assert_eq!(expanded, between == Said::Nothing, "{between:?}");
        }
        let mut d = Desk::new(false, &TWO);
        d.types(";ad", 10);
        d.wait(11_000);
        d.types("r", 10);
        assert_eq!(d.text, ";adr", "after a long pause");
        let mut d = Desk::new(false, &TWO);
        d.types(";ax", 10);
        d.key('\u{8}', Said::Backspace);
        d.types("dr", 10);
        d.wait(200);
        assert_eq!(d.text, "42 Example Street", "a corrected letter");
    }

    #[test]
    fn the_longest_abbreviation_wins_and_words_are_left_alone() {
        let mut d = Desk::new(false, &[("dr", "Doctor"), (";adr", "Street"), ("brb", "back soon")]);
        d.types("abrb ;adr", 100);
        d.wait(200);
        assert_eq!(d.text, "abrb Street");
        d.types(" brb", 100);
        d.wait(200);
        assert_eq!(d.text, "abrb Street back soon");
    }

    #[test]
    fn after_a_word_the_space_goes_in_behind_the_text() {
        let mut d = Desk::new(true, &[("addr", "Street")]);
        let list = vec![Snippet {
            abbreviation: "addr".into(),
            text: Some("Street".into()),
            back: 2,
            when: When::AfterWord,
            ..Snippet::default()
        }];
        d.e.set_snippets(list);
        d.types("addr", 70);
        assert_eq!(d.text, "addr");
        d.types("ess, addr.", 70);
        d.wait(300);
        assert_eq!((d.text.as_str(), d.back), ("address, Street.", 3));
        assert_eq!(d.pressed(), d.released());
    }

    #[test]
    fn the_app_makes_the_text_and_places_the_cursor() {
        let ask = Snippet {
            abbreviation: ";td".into(),
            ..Snippet::default()
        };
        let mut d = Desk::new(false, &[]);
        d.e.set_snippets(vec![ask]);
        d.types(";tdx", 20);
        let request = d.acts.iter().find_map(|a| match a {
            Act::Want { request, of: 0, .. } => Some(*request),
            _ => None,
        });
        assert_eq!(d.text, ";t", "held back until the answer");
        d.e.answer(request.unwrap() + 1, Some(("wrong".into(), 0)), d.now);
        d.e.answer(request.unwrap(), Some(("Dec 27 ()".into(), 1)), d.now);
        d.wait(200);
        assert_eq!((d.text.as_str(), d.back), ("Dec 27 ()x", 1));
        // An empty text: the app asks the user first, and puts in the space itself.
        let mut d = Desk::new(false, &[]);
        d.e.set_snippets(vec![Snippet {
            abbreviation: "td".into(),
            when: When::AfterWord,
            ..Snippet::default()
        }]);
        d.types("td ", 20);
        let ending = d.acts.iter().find_map(|a| match a {
            Act::Want { ending, .. } => Some(ending.clone()),
            _ => None,
        });
        assert_eq!(ending.as_deref(), Some(" "));
        d.e.answer(1, Some((String::new(), 0)), d.now);
        d.types("x", 200);
        assert_eq!(d.text, "x");
        assert_eq!(d.pressed(), d.released());
        // Enter ends a word too. It goes in after the text, and never before one that is still asked for.
        for (text, enters) in [("Dec 27", 1), ("", 0)] {
            let mut d = Desk::new(false, &[]);
            d.e.set_snippets(vec![Snippet {
                abbreviation: "td".into(),
                when: When::AfterWord,
                ..Snippet::default()
            }]);
            d.types("td", 20);
            d.key('\n', Said::Enter);
            d.e.answer(1, Some((text.into(), 0)), d.now);
            d.wait(200);
            assert_eq!(d.text, format!("{text}{}", "\n".repeat(enters)));
            assert_eq!(d.pressed(), d.released());
        }
        // No answer: the letters stay.
        for late in [false, true] {
            let mut d = Desk::new(false, &[]);
            d.e.set_snippets(vec![Snippet {
                abbreviation: ";td".into(),
                ..Snippet::default()
            }]);
            d.types(";td", 20);
            if !late {
                d.e.answer(1, None, d.now);
            }
            d.wait(1100);
            assert_eq!(d.text, ";td");
            assert_eq!(d.pressed(), d.released());
        }
    }

    #[test]
    fn shift_is_up_while_the_text_goes_in_and_down_again_after() {
        let mut d = Desk::new(false, &[("a!", "hello")]);
        d.types("a", 10);
        d.e.input(Input::Mods([1, 0, 2, 0]), d.now);
        d.types("!", 10);
        d.wait(200);
        let mods: Vec<[u32; 4]> = d
            .acts
            .iter()
            .filter_map(|a| match a {
                Act::Mods(m) => Some(*m),
                _ => None,
            })
            .collect();
        assert_eq!(mods, [[1, 0, 2, 0], [0, 0, 2, 0], [1, 0, 2, 0]]);
    }

    #[test]
    fn a_line_break_does_not_go_into_a_terminal() {
        // The cursor is before the comma. One of the two breaks is gone.
        assert_eq!(one_line("Hi ,\n\nSam", 6), ("Hi , Sam".to_string(), 5));
        let mut d = Desk::new(false, &TWO);
        let field = Field {
            lines: Lines::No,
            ..d.field()
        };
        d.e.set_field(field, d.now);
        for c in ";sig".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d.wait(200);
        assert_eq!(d.text, "Best, Pat");
    }

    #[test]
    fn a_window_that_goes_away_or_a_new_list_leaves_no_key_behind() {
        for gone in [true, false] {
            for after in [0, 40, 100] {
                let mut d = Desk::new(false, &TWO);
                for c in ";adrx".chars() {
                    d.key(c, Said::Text(c.into()));
                }
                d.wait(after);
                if gone {
                    d.e.set_field(Field::default(), d.now);
                } else {
                    d.e.set_snippets(Vec::new());
                }
                d.obey();
                d.wait(300);
                assert!(d.e.is_idle() && d.e.waiting.is_empty());
                assert_eq!(d.pressed(), d.released(), "gone {gone}, after {after}");
                assert!(d.text.ends_with('x'));
            }
        }
    }

    #[test]
    fn text_does_not_follow_into_another_window() {
        for after in [0, 10] {
            let mut d = Desk::new(false, &TWO);
            for c in ";adr".chars() {
                d.key(c, Said::Text(c.into()));
            }
            d.wait(after);
            let field = Field { window: 2, ..d.field() };
            d.e.set_field(field, d.now);
            d.obey();
            d.wait(300);
            assert!(!d.acts.iter().any(|a| matches!(a, Act::Put(_))));
        }
    }

    #[test]
    fn a_program_without_a_field_that_takes_keys_gets_the_text() {
        let mut d = Desk::new(false, &TWO);
        let field = Field {
            active: false,
            keys: true,
            ..d.field()
        };
        d.e.set_field(field, d.now);
        for c in ";adrx".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d.wait(300);
        assert_eq!(d.text, "42 Example Streetx");
    }

    #[test]
    fn an_abbreviation_stays_where_its_text_would_be_garbled() {
        let mut d = Desk::new(false, &[(";z", "Zürich"), (";o", "Oslo")]);
        let field = Field {
            keys: true,
            active: false,
            takes: Takes::Only(Rc::new(('A'..='z').collect())),
            ..d.field()
        };
        d.e.set_field(field, d.now);
        for c in ";z".chars() {
            d.key(c, Said::Text(c.into()));
        }
        assert_eq!(d.text, ";z");
        for c in ";o".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d.wait(200);
        assert_eq!(d.text, ";zOslo");
    }

    #[test]
    fn a_held_key_may_have_repeated() {
        for (ms, expands) in [(100, true), (700, false)] {
            let mut d = Desk::new(false, &TWO);
            d.types(";a", 10);
            let code = d.codes.len() as u32;
            d.codes.push('d');
            for (time, down) in [(5, true), (5 + ms, false)] {
                let said = Said::Text("d".into());
                d.e.input(Input::Key { time, code, down, said }, d.now);
            }
            d.obey();
            d.types("r", 10);
            d.wait(200);
            assert_eq!(d.text.contains("Example"), expands, "{ms} ms");
        }
    }

    #[test]
    fn quiet_means_quiet() {
        let mut d = Desk::new(false, &TWO);
        d.e.set_quiet(true);
        d.types(";adr", 10);
        d.e.set_quiet(false);
        d.types(" ;adr", 100);
        d.wait(200);
        assert_eq!(d.text, ";adr 42 Example Street");
    }

    /// A snippet whose app is asked, with "x" typed after it.
    fn asked_and_typed_on() -> Desk {
        let mut d = Desk::new(false, &[]);
        d.e.set_snippets(vec![Snippet {
            abbreviation: ";td".into(),
            ..Snippet::default()
        }]);
        for c in ";tdx".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d
    }

    #[test]
    fn a_new_list_while_an_app_is_asked_leaves_no_key_behind() {
        let mut d = asked_and_typed_on();
        d.e.set_snippets(Vec::new());
        d.obey();
        d.wait(3000);
        assert_eq!(
            (d.text.as_str(), d.e.waiting.len(), d.pressed(), d.released()),
            (";tdx", 0, 4, 4)
        );
    }

    #[test]
    fn a_new_list_while_the_field_has_not_reported_leaves_no_key_behind() {
        let mut d = Desk::new(true, &TWO);
        for c in ";adrx".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d.e.set_snippets(Vec::new());
        d.obey();
        d.wait(3000);
        assert_eq!(
            (d.text.as_str(), d.e.waiting.len(), d.pressed(), d.released()),
            (";adrx", 0, 5, 5)
        );
    }

    #[test]
    fn left_is_not_pressed_in_another_window() {
        let mut d = Desk::new(false, &[]);
        d.e.set_snippets(vec![Snippet {
            abbreviation: ";a".into(),
            text: Some("f()".into()),
            back: 1,
            ..Snippet::default()
        }]);
        for c in ";a".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d.wait(5);
        d.e.set_field(Field { window: 2, ..d.field() }, d.now);
        d.obey();
        d.wait(300);
        assert!(!d.acts.iter().any(|a| matches!(a, Act::Put(_))));
        assert_eq!(d.back, 0, "Left in window 2");
    }

    #[test]
    fn a_carriage_return_does_not_go_into_a_terminal() {
        let mut d = Desk::new(false, &[(";s", "rm x\r\nls\r")]);
        d.e.set_field(
            Field {
                lines: Lines::No,
                ..d.field()
            },
            d.now,
        );
        for c in ";s".chars() {
            d.key(c, Said::Text(c.into()));
        }
        d.wait(200);
        assert!(!d.text.contains(char::is_control), "{:?}", d.text);
    }

    #[test]
    fn shift_held_long_before_its_letter_is_no_repeat() {
        let mut d = Desk::new(false, &[("a!", "hello")]);
        d.types("a", 10);
        d.codes.extend(['_', '!']);
        for (time, code, down, said) in [
            (1000, 1, true, Said::Nothing),
            (1700, 2, true, Said::Text("!".into())),
            (1750, 2, false, Said::Nothing),
            (1760, 1, false, Said::Nothing),
        ] {
            d.e.input(Input::Key { time, code, down, said }, d.now);
        }
        d.obey();
        d.wait(200);
        assert!(d.text.contains("hello"), "{:?}", d.text);
    }

    #[test]
    fn beside_a_terminal_line_breaks_go_only_where_the_letters_are_seen() {
        for (reports, text) in [(true, "Best,\nPat"), (false, "Best, Pat")] {
            let mut d = Desk::new(reports, &TWO);
            for c in ";sig".chars() {
                d.key(c, Said::Text(c.into()));
                let field = Field {
                    lines: Lines::IfSeen,
                    ..d.field()
                };
                d.e.set_field(field, d.now);
                d.obey();
            }
            d.wait(200);
            assert_eq!(d.text, text);
        }
    }

    fn backspace(d: &mut Desk) {
        // The field has reported all that is in it.
        d.report();
        d.key('\u{8}', Said::Backspace);
        d.wait(100);
        d.report();
        d.wait(100);
    }

    fn after_word(abbreviation: &str, text: &str) -> Snippet {
        Snippet {
            abbreviation: abbreviation.into(),
            text: Some(text.into()),
            when: When::AfterWord,
            ..Snippet::default()
        }
    }

    #[test]
    fn backspace_right_after_an_expansion_brings_the_abbreviation_back() {
        for reports in [true, false] {
            let mut d = Desk::new(reports, &[(";a", "42 Example Street")]);
            d.types("to ;a", 70);
            d.wait(200);
            assert_eq!(d.text, "to 42 Example Street");
            backspace(&mut d);
            assert_eq!(d.text, "to ;a", "reports {reports}");
            backspace(&mut d);
            assert_eq!(d.text, "to ;", "the next one is ordinary");

            let mut d = Desk::new(reports, &[]);
            d.e.set_snippets(vec![after_word("omw", "on my way")]);
            d.types("omw ", 70);
            d.wait(200);
            backspace(&mut d);
            assert_eq!(d.text, "omw ", "reports {reports}");
            d.types(". omw ", 70);
            d.wait(200);
            assert_eq!(d.text, "omw . on my way ", "typed anew it expands");
        }
    }

    #[test]
    fn a_field_that_does_not_report_the_text_gives_the_abbreviation_back() {
        // Chromium: no letters, and then the text without the abbreviation. Firefox: the letters, and nothing new.
        for (reports, after) in [(false, "to "), (true, "to ;")] {
            let mut d = Desk::new(reports, &[(";a", "Street")]);
            d.types("to ;", 70);
            d.report();
            d.key('a', Said::Text("a".into()));
            let field = Field {
                before: Some(after.into()),
                ..d.field()
            };
            d.wait(90);
            d.e.set_field(field, d.now);
            d.wait(200);
            assert_eq!(d.text, "to Street");
            d.key('\u{8}', Said::Backspace);
            d.wait(200);
            assert_eq!(d.text, "to ;a", "reports {reports}");
        }
    }

    #[test]
    fn the_abbreviation_that_came_back_stays() {
        let mut d = Desk::new(false, &[]);
        d.e.set_snippets(vec![after_word("omw", "on my way")]);
        d.types("omw.", 70);
        d.wait(200);
        d.key('\u{8}', Said::Backspace);
        // Typed while the abbreviation is on its way back.
        d.key(' ', Said::Text(" ".into()));
        d.wait(200);
        d.key('\n', Said::Enter);
        d.wait(200);
        assert_eq!(d.text, "omw. \n");
        assert_eq!(d.pressed(), d.released());
    }

    #[test]
    fn after_another_key_backspace_is_ordinary() {
        let mut d = Desk::new(false, &[(";a", "Street")]);
        d.types(";ax", 70);
        d.wait(200);
        backspace(&mut d);
        backspace(&mut d);
        assert_eq!(d.text, "Stree");
    }

    #[test]
    fn backspace_takes_the_text_on_both_sides_of_the_cursor() {
        for reports in [true, false] {
            let mut d = Desk::new(reports, &[]);
            d.e.set_snippets(vec![Snippet {
                back: 1,
                ..after_word("fn", "f()")
            }]);
            d.types("x fn ", 70);
            d.wait(200);
            assert_eq!((d.text.as_str(), d.back), ("x f() ", 2));
            backspace(&mut d);
            assert_eq!((d.text.as_str(), d.back), ("x fn ", 0), "reports {reports}");
        }
    }

    #[test]
    fn an_emoji_is_no_key_press_for_a_code_editor() {
        let field = Field {
            takes: Takes::NoEmoji,
            ..Field::default()
        };
        assert!(field.takes("Zürich €") && !field.takes("hi 😀"));
    }
}
