//! The `terminal` element: a make-believe console that types commands and
//! shows their answers (docs/specs/console-runner.md §6). It plays the rows
//! of a round; nothing in them is ever run.
//!
//! It is drawn when something on it changes: between two letters, or while
//! an answer is waited for, it asks to be woken and nothing runs.

use std::collections::VecDeque;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use tiny_skia::{Color, Pixmap, Rect, Transform};
use zenith_core::fonts::Role;
use zenith_core::value::{Key, Table, Value};
use zenith_core::widget::Setting;

use super::code::{
    BLINK, Colors, GLOW, Going, LABEL, Look, PAGE, Piece, Playing, Shade, blit, cell, paint_label,
    paint_scanlines, parts, pictures, text,
};
use super::{Frame, Px, glow_reach, solid};
use crate::text::{Face, Fonts};
use crate::theme::{Theme, Token};

/// How many lines are kept to look back at.
const KEPT: usize = 500;
/// How far behind a draw may be before what it missed is let go.
const LATE: f32 = 0.25;
/// How often a bar, a counter or a spinner is drawn while it moves.
const STEP: f32 = 1.0 / 12.0;
/// The parts of a bar, and the lines of falling signs.
const BAR: usize = 24;
const RAIN: usize = 6;
/// A glitch lasts this long, and comes after so many seconds.
const GLITCH: Duration = Duration::from_millis(120);
const GLITCH_EVERY: (f32, f32) = (8.0, 20.0);
/// Quicker than three times a second could harm (photosensitive epilepsy):
/// the light changes no more often than this, and by little.
const FLICKER: Duration = Duration::from_millis(400);
const DIMMEST: f32 = 0.9;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    /// The theme's `code_*` colours.
    #[default]
    Editor,
    Green,
    Amber,
    /// The accent and the secondary colour.
    Accent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Block,
    Bar,
    Underline,
}

/// Rows from a `Table` value with the columns `kind`, `text`, `spans`,
/// `color`, `seconds`, `from`, `to` and `label`.
#[derive(Clone, Debug, PartialEq)]
pub struct Terminal {
    pub bind: Option<Key>,
    pub role: Role,
    /// Text size in DIPs.
    pub size: f32,
    /// Characters a second.
    pub typing: f32,
    /// Seconds after a command, where it does not say its own.
    pub answer_delay: f32,
    /// Lines a second.
    pub answer_speed: f32,
    /// Seconds before a command.
    pub pause: f32,
    pub palette: Palette,
    pub cursor: Cursor,
    pub blink: bool,
    /// A wrong letter now and then, taken back.
    pub slips: bool,
    /// A long path may be there at once.
    pub tab_complete: bool,
    pub hover_pause: bool,
    pub scanlines: bool,
    pub glow: bool,
    pub flicker: bool,
    pub glitch: bool,
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            bind: None,
            role: Role::WidgetMono,
            size: 11.0,
            typing: 16.0,
            answer_delay: 0.4,
            answer_speed: 25.0,
            pause: 1.2,
            palette: Palette::Editor,
            cursor: Cursor::Block,
            blink: true,
            slips: true,
            tab_complete: true,
            hover_pause: false,
            scanlines: true,
            glow: false,
            flicker: false,
            glitch: false,
        }
    }
}

/// How a line is coloured where none of its parts says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tone {
    #[default]
    Plain,
    Good,
    Warn,
    Bad,
    Dim,
    Accent,
}

impl Tone {
    fn named(name: &str) -> Self {
        match name {
            "good" => Self::Good,
            "warn" => Self::Warn,
            "bad" => Self::Bad,
            "dim" => Self::Dim,
            "accent" => Self::Accent,
            _ => Self::Plain,
        }
    }
}

/// A line of the console, and its pictures once it was seen.
#[derive(Default)]
struct Entry {
    text: String,
    /// The prompt is `u`, the rest as a `code` element's.
    spans: String,
    tone: Tone,
    pieces: Option<Vec<Piece>>,
}

impl Entry {
    fn new(text: String, tone: Tone) -> Self {
        Self {
            text,
            tone,
            ..Self::default()
        }
    }

    /// The same line, not drawn yet.
    fn again(&self) -> Self {
        Self {
            text: self.text.clone(),
            spans: self.spans.clone(),
            tone: self.tone,
            pieces: None,
        }
    }
}

/// One change of a command being typed: how much of it is there then, a
/// wrong letter behind that, and how long it takes, in letters.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stroke {
    shown: usize,
    wrong: Option<char>,
    takes: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Phase {
    /// The next row is due.
    #[default]
    Next,
    /// The prompt waits for a command, so many seconds.
    Rest(f32),
    /// The stroke at `at` comes in `left` letters' time.
    Type {
        strokes: Vec<Stroke>,
        at: usize,
        left: f32,
    },
    /// Nothing is seen to happen, for so many seconds.
    Wait(f32),
    /// Something that takes `of` seconds and has `left`.
    Show { of: f32, left: f32 },
}

/// How far a `terminal` element has got.
#[derive(Default)]
pub(super) struct State {
    table: Option<Arc<Table>>,
    /// The row played, or the next one before any is.
    row: usize,
    phase: Phase,
    entries: VecDeque<Entry>,
    /// What is still being typed or moves, under the rest.
    live: Vec<Entry>,
    /// The characters of the prompt being typed after, and of the command
    /// that are there; a wrong one behind them.
    prompt: usize,
    typed: usize,
    wrong: Option<char>,
    ended: bool,
    paused: bool,
    over: bool,
    /// What is left of the command is to be there at the next draw.
    skipped: bool,
    /// How many lines it is scrolled back.
    back: f32,
    last: Option<Duration>,
    /// When the next command is shown, while nothing may move.
    page: Option<Duration>,
    label: Option<(String, Option<Duration>)>,
    /// The cursor is on.
    lit: bool,
    /// How much light there is, and until when.
    light: f32,
    dimmed: Option<Duration>,
    glitched: Option<Duration>,
    glitch_at: Option<Duration>,
    seed: u64,
    look: Option<Look>,
    /// Raised whenever it looks different.
    pub changes: u32,
}

/// xorshift: enough to vary a hand.
fn random(seed: &mut u64) -> f32 {
    let mut x = *seed | 0x5EED;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    (x >> 40) as f32 / (1_u64 << 24) as f32
}

fn number(table: &Table, row: &[Value], name: &str) -> f64 {
    match cell(table, row, name) {
        Some(Value::Number(n)) if n.is_finite() => *n,
        _ => 0.0,
    }
}

/// The key beside that of `c`.
fn beside(c: char) -> Option<char> {
    ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        .iter()
        .find_map(|keys| {
            let at = keys.find(c)?;
            let other = if at + 1 < keys.len() { at + 1 } else { at - 1 };
            keys[other..].chars().next()
        })
}

impl Terminal {
    /// Follows the widget's own settings, each by its name; one the widget
    /// does not have, or that is something else, leaves its field as it is.
    pub fn follow(&mut self, value: &dyn Fn(&str) -> Option<Setting>) {
        let number = |name: &str, field: &mut f32, range: RangeInclusive<i64>, part: f32| {
            if let Some(Setting::Integer(n)) = value(name) {
                *field = n.clamp(*range.start(), *range.end()) as f32 / part;
            }
        };
        number("typing", &mut self.typing, 1..=200, 1.0);
        number("answer_delay", &mut self.answer_delay, 0..=60_000, 1000.0);
        number("answer_speed", &mut self.answer_speed, 1..=1000, 1.0);
        number("pause", &mut self.pause, 0..=600_000, 1000.0);
        number("font_size", &mut self.size, 6..=48, 1.0);
        if let Some(Setting::Text(colors)) = value("colors") {
            self.palette = match colors.as_str() {
                "green" => Palette::Green,
                "amber" => Palette::Amber,
                "accent" => Palette::Accent,
                _ => Palette::Editor,
            };
        }
        if let Some(Setting::Text(cursor)) = value("cursor") {
            self.cursor = match cursor.as_str() {
                "bar" => Cursor::Bar,
                "underline" => Cursor::Underline,
                _ => Cursor::Block,
            };
        }
        for (name, field) in [
            ("blink", &mut self.blink),
            ("slips", &mut self.slips),
            ("tab_complete", &mut self.tab_complete),
            ("hover_pause", &mut self.hover_pause),
            ("scanlines", &mut self.scanlines),
            ("glow", &mut self.glow),
            ("flicker", &mut self.flicker),
            ("glitch", &mut self.glitch),
        ] {
            if let Some(Setting::Bool(on)) = value(name) {
                *field = on;
            }
        }
    }

    /// The colour of a line, and of its parts by their letter.
    fn color(&self, theme: &Theme, tone: Tone, part: Option<char>) -> Option<Color> {
        let faint = |token: Token, much: f32| {
            let mut color = theme.color(token);
            color.apply_opacity(much);
            color
        };
        // What went wrong is told from the rest in every palette.
        match (part, tone) {
            (None, Tone::Warn) | (Some('w'), _) => return Some(theme.color(Token::Warn)),
            (None, Tone::Bad) | (Some('e'), _) => return Some(theme.color(Token::Crit)),
            _ => {}
        }
        let one = |token: Token| match part {
            Some('f') => Some(faint(token, 1.0)),
            Some('u') => Some(faint(token, 0.6)),
            Some('d' | 'c') => Some(faint(token, 0.5)),
            Some('k' | 's' | 't' | 'n' | 'i') => Some(faint(token, 0.9)),
            Some(_) => None,
            None => Some(match tone {
                Tone::Good | Tone::Accent => faint(token, 1.0),
                Tone::Dim => faint(token, 0.5),
                _ => faint(token, 0.8),
            }),
        };
        match self.palette {
            Palette::Green => one(Token::ConsoleGreen),
            Palette::Amber => one(Token::ConsoleAmber),
            Palette::Accent => Some(match (part, tone) {
                (Some('f' | 's' | 't'), _) => theme.color(Token::Accent),
                (Some('u' | 'k' | 'n' | 'i'), _) => theme.color(Token::AccentAlt),
                (Some('d' | 'c'), _) | (None, Tone::Dim) => theme.color(Token::TextDim),
                (Some(_), _) => return None,
                (None, Tone::Good | Tone::Accent) => theme.color(Token::Accent),
                (None, _) => theme.color(Token::Text),
            }),
            Palette::Editor => Some(theme.color(match (part, tone) {
                (Some('f'), _) => Token::CodeFunction,
                (Some('k'), _) => Token::CodeKeyword,
                (Some('s'), _) | (None, Tone::Good) => Token::CodeString,
                (Some('t'), _) => Token::CodeType,
                (Some('n'), _) => Token::CodeNumber,
                (Some('i'), _) => Token::Info,
                (Some('c'), _) => Token::CodeComment,
                (Some('d'), _) | (None, Tone::Dim) => Token::TextDim,
                (Some('u'), _) | (None, Tone::Accent) => Token::Accent,
                (Some(_), _) => return None,
                (None, _) => Token::Text,
            })),
        }
    }

    /// How `run` is typed, by a hand that is quicker inside a word.
    fn strokes(&self, run: &str, seed: &mut u64) -> Vec<Stroke> {
        let letters: Vec<char> = run.chars().collect();
        let mut strokes = Vec::with_capacity(letters.len() + 8);
        let mut stroke = |shown, wrong, takes| {
            strokes.push(Stroke {
                shown,
                wrong,
                takes,
            });
        };
        // Up to here a path is typed before the rest of it is there.
        let mut whole: Option<(usize, usize)> = None;
        for (at, letter) in letters.iter().enumerate() {
            let begins = at == 0 || letters[at - 1] == ' ';
            if begins && self.tab_complete {
                let word = letters[at..].iter().take_while(|c| **c != ' ');
                let (long, path) = word.fold((0, false), |(n, path), c| (n + 1, path || *c == '/'));
                if path && long >= 10 && random(seed) < 0.5 {
                    whole = Some((at + 4, at + long));
                }
            }
            if let Some((from, to)) = whole {
                if at == from {
                    stroke(to, None, 4.0);
                }
                if (from..to).contains(&at) {
                    continue;
                }
            }
            let takes = (0.6 + 0.8 * random(seed)) * if begins { 1.6 } else { 1.0 };
            if self.slips
                && at > 2
                && let Some(wrong) = beside(*letter)
                && random(seed) < 0.025
            {
                stroke(at, Some(wrong), takes);
                stroke(at, None, 5.0);
            }
            stroke(at + 1, None, takes);
        }
        // Enter.
        stroke(letters.len(), None, 3.0);
        strokes
    }

    /// Plays `time` seconds on.
    fn play(&self, state: &mut State, mut time: f32) {
        loop {
            match std::mem::take(&mut state.phase) {
                Phase::Next => {
                    if !self.begin(state) {
                        return;
                    }
                }
                Phase::Rest(left) => {
                    if left > time {
                        state.phase = Phase::Rest(left - time);
                        return;
                    }
                    time -= left;
                    let run = state
                        .row()
                        .map_or("", |(table, row)| text(table, row, "text"));
                    let run = run.to_owned();
                    let strokes = self.strokes(&run, &mut state.seed);
                    let left = strokes.first().map_or(0.0, |s| s.takes);
                    state.phase = Phase::Type {
                        strokes,
                        at: 0,
                        left,
                    };
                }
                Phase::Type { strokes, at, left } => {
                    let letters = time * self.typing;
                    if left > letters {
                        let left = left - letters;
                        state.phase = Phase::Type { strokes, at, left };
                        return;
                    }
                    time -= left / self.typing;
                    if let Some(stroke) = strokes.get(at) {
                        (state.typed, state.wrong) = (stroke.shown, stroke.wrong);
                        state.changed();
                    }
                    match strokes.get(at + 1) {
                        Some(next) => {
                            let left = next.takes;
                            state.phase = Phase::Type {
                                strokes,
                                at: at + 1,
                                left,
                            };
                        }
                        None => self.done(state),
                    }
                }
                Phase::Wait(left) => {
                    if left > time {
                        state.phase = Phase::Wait(left - time);
                        return;
                    }
                    time -= left;
                }
                Phase::Show { of, left } => {
                    if left > time {
                        let left = left - time;
                        state.show(1.0 - left / of.max(0.001));
                        state.phase = Phase::Show { of, left };
                        return;
                    }
                    time -= left;
                    self.done(state);
                }
            }
        }
    }

    /// Begins the row that is next; whether there is one.
    fn begin(&self, state: &mut State) -> bool {
        let Some((table, row)) = state.row() else {
            if !state.ended {
                state.ended = true;
                state.changed();
            }
            return false;
        };
        let words = text(table, row, "text").to_owned();
        let tone = Tone::named(text(table, row, "color"));
        let seconds = number(table, row, "seconds") as f32;
        let kind = text(table, row, "kind").to_owned();
        match kind.as_str() {
            "command" => {
                let prompt = text(table, row, "label");
                let mut entry = Entry::new(format!("{prompt}{words}"), Tone::Plain);
                entry.spans = format!("{}u{}", prompt.len(), text(table, row, "spans"));
                state.prompt = prompt.chars().count();
                (state.typed, state.wrong) = (0, None);
                state.live = vec![entry];
                state.phase = Phase::Rest(self.pause);
            }
            "progress" | "spinner" | "counter" | "rain" => {
                state.phase = Phase::Show {
                    of: seconds,
                    left: seconds,
                };
                state.show(0.0);
            }
            "end" => {
                // The prompt stands there until the next round.
                let prompt = text(table, row, "label");
                let mut entry = Entry::new(prompt.to_owned(), Tone::Plain);
                entry.spans = format!("{}u", prompt.len());
                state.prompt = prompt.chars().count();
                (state.typed, state.wrong) = (0, None);
                state.live = vec![entry];
                state.row += 1;
            }
            "wait" => {
                state.row += 1;
                state.phase = Phase::Wait(seconds);
            }
            "banner" => {
                let wide: String = words
                    .chars()
                    .flat_map(|c| [c, ' '])
                    .collect::<String>()
                    .trim_end()
                    .to_owned();
                let line = format!("+{}+", "-".repeat(wide.chars().count() + 4));
                for text in [line.clone(), format!("|  {wide}  |"), line] {
                    state.push(Entry::new(text, tone));
                }
                state.row += 1;
                state.phase = Phase::Wait(1.0 / self.answer_speed);
            }
            _ => {
                let mut entry = Entry::new(words, tone);
                entry.spans = text(table, row, "spans").to_owned();
                state.push(entry);
                state.row += 1;
                state.phase = Phase::Wait(1.0 / self.answer_speed);
            }
        }
        state.changed();
        true
    }

    /// The row being played is all there: it is one of the lines above, and
    /// what comes next is due.
    fn done(&self, state: &mut State) {
        let Some((table, row)) = state.row() else {
            return;
        };
        let seconds = number(table, row, "seconds") as f32;
        let command = text(table, row, "kind") == "command";
        if !command {
            state.show(1.0);
        }
        for entry in std::mem::take(&mut state.live) {
            state.push(entry);
        }
        state.wrong = None;
        state.row += 1;
        state.phase = Phase::Wait(match (command, seconds) {
            (true, own) if own >= 0.0 => own,
            (true, _) => self.answer_delay,
            _ => 1.0 / self.answer_speed,
        });
        state.changed();
    }

    /// The command being played, or the next one, is there with its whole
    /// answer.
    fn finish(&self, state: &mut State) {
        let mut begun = !state.live.is_empty();
        loop {
            match std::mem::take(&mut state.phase) {
                Phase::Next => {
                    let next = state.row();
                    let command =
                        next.is_some_and(|(table, row)| text(table, row, "kind") == "command");
                    if !self.begin(state) || (command && begun) {
                        // The next one's prompt stands there and waits.
                        return;
                    }
                    begun = true;
                }
                Phase::Rest(_) | Phase::Type { .. } | Phase::Show { .. } => self.done(state),
                Phase::Wait(_) => begun = true,
            }
        }
    }

    /// Takes the time since the last draw, and says when the next is due.
    pub(super) fn advance(
        &self,
        state: &mut State,
        face: &Face,
        rect: Px,
        frame: &Frame<'_>,
    ) -> Going {
        let mut going = Going::default();
        let now = frame.now;
        state.follow(match self.bind.as_deref().and_then(frame.values) {
            Some(Value::Table(table)) => Some(table),
            _ => None,
        });
        if let Some((_, until)) = &mut state.label {
            let until = *until.get_or_insert(now + LABEL);
            if now < until {
                going.wake_in(until - now);
            } else {
                state.label = None;
            }
            state.changed();
        }
        if state.table.is_none() || rect.w < 1.0 || rect.h < 1.0 {
            return going;
        }
        self.look(state, face, rect, frame);
        if state.seed == 0 {
            state.seed = now.as_nanos() as u64 | 1;
        }
        if std::mem::take(&mut state.skipped) {
            self.finish(state);
        }
        let lit = std::mem::replace(&mut state.lit, true);
        if self.is_still(state) {
            (state.last, state.page) = (None, None);
        } else if !frame.scrolling {
            state.last = None;
            let due = *state.page.get_or_insert(now);
            if now >= due {
                self.finish(state);
                state.page = Some(now + PAGE);
            }
            if !state.ended {
                going.wake_in(state.page.unwrap_or(now).saturating_sub(now));
            }
        } else {
            state.page = None;
            if state.back != 0.0 {
                state.back = 0.0;
                state.changed();
            }
            let passed = state.last.map_or(0.0, |last| {
                let due = self.due(state).unwrap_or(0.0);
                now.saturating_sub(last).as_secs_f32().min(due + LATE)
            });
            self.play(state, passed);
            state.last = Some(now);
            self.disturb(state, frame, &mut going);
            if let Some(due) = self.due(state) {
                going.wake_in(Duration::from_secs_f32(due));
            } else {
                state.last = None;
            }
            if self.blink && matches!(state.phase, Phase::Rest(_)) {
                let into = now.as_millis() / BLINK.as_millis();
                state.lit = into.is_multiple_of(2);
                going.wake_in((BLINK * (into as u32 + 1)).saturating_sub(now));
            }
        }
        if lit != state.lit {
            state.changed();
        }
        going
    }

    /// The seconds until something changes; `None` at the end.
    fn due(&self, state: &State) -> Option<f32> {
        match &state.phase {
            Phase::Next if state.ended => None,
            Phase::Next => Some(0.0),
            Phase::Rest(left) | Phase::Wait(left) => Some(*left),
            Phase::Type { left, .. } => Some(left / self.typing),
            Phase::Show { left, .. } => Some(left.min(STEP)),
        }
    }

    fn is_still(&self, state: &State) -> bool {
        state.paused || (state.over && (self.hover_pause || state.ended))
    }

    /// The wheel turned `lines` towards what is above; taken only while it
    /// stands still.
    pub(super) fn turn(&self, state: &mut State, lines: f32) -> bool {
        let still = self.is_still(state);
        if still {
            state.back = (state.back + lines).max(0.0);
            state.changed();
        }
        still
    }

    /// The light and the glitches of an old screen, while something moves.
    fn disturb(&self, state: &mut State, frame: &Frame<'_>, going: &mut Going) {
        let (now, ended) = (frame.now, state.ended);
        let was = (state.light, state.glitched.is_some());
        if !self.flicker || !frame.effects || ended {
            (state.light, state.dimmed) = (1.0, None);
        } else if state.dimmed.is_none_or(|until| now >= until) {
            state.light = DIMMEST + (1.0 - DIMMEST) * random(&mut state.seed);
            state.dimmed = Some(now + FLICKER);
        }
        if !self.glitch || !frame.effects || ended {
            (state.glitched, state.glitch_at) = (None, None);
        } else {
            let (least, most) = GLITCH_EVERY;
            let wait = least + (most - least) * random(&mut state.seed);
            let at = *state
                .glitch_at
                .get_or_insert(now + Duration::from_secs_f32(wait));
            if now >= at {
                state.glitched = Some(now + GLITCH);
                state.glitch_at = Some(now + Duration::from_secs_f32(wait));
            }
            match state.glitched {
                Some(until) if now < until => going.wake_in(until - now),
                _ => state.glitched = None,
            }
        }
        if was != (state.light, state.glitched.is_some()) {
            state.changed();
        }
    }

    /// The pictures are made again when what they are made for is another.
    fn look(&self, state: &mut State, face: &Face, rect: Px, frame: &Frame<'_>) {
        let size = self.size * frame.scale;
        let look = Look {
            size,
            step: (size * 1.45).round().max(1.0),
            width: rect.w,
            gutter: 0.0,
            pad: glow_reach(self.glow.then_some(GLOW), frame.scale),
            theme: *frame.theme,
            face: face.clone(),
            wrap: true,
        };
        if state.look.as_ref() != Some(&look) {
            for entry in state.entries.iter_mut().chain(&mut state.live) {
                entry.pieces = None;
            }
            state.look = Some(look);
            state.changed();
        }
    }

    /// The pictures of `entry`, made once.
    fn pieces<'a>(
        &self,
        entry: &'a mut Entry,
        look: &Look,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
    ) -> &'a [Piece] {
        let Entry {
            text,
            spans,
            tone,
            pieces,
        } = entry;
        pieces.get_or_insert_with(|| {
            let theme = frame.theme;
            let ink = self
                .color(theme, *tone, None)
                .unwrap_or_else(|| theme.color(Token::Text));
            let colors = Colors {
                ink,
                parts: parts(spans, |part| self.color(theme, *tone, Some(part))),
                glow: self.glow.then_some(ink),
            };
            pictures(text, None, &colors, look, fonts, frame)
        })
    }

    pub(super) fn paint(
        &self,
        state: &mut State,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let Some(look) = state.look.clone().filter(|_| state.table.is_some()) else {
            return;
        };
        let step = look.step;
        // From the last line up, as far as the page goes; what is further
        // back needs no picture any more.
        let typing = matches!(state.phase, Phase::Rest(_) | Phase::Type { .. })
            || (state.ended && !state.live.is_empty());
        let shown = state.prompt + state.typed;
        let mut page: Vec<(&mut Entry, usize, bool)> = Vec::new();
        let mut high = 0.0;
        let far = rect.h + state.back * step;
        for (at, entry) in state
            .entries
            .iter_mut()
            .chain(&mut state.live)
            .rev()
            .enumerate()
        {
            if high >= far {
                entry.pieces = None;
                continue;
            }
            let cursor = typing && at == 0;
            let pieces = self.pieces(entry, &look, fonts, frame);
            let mut lines = pieces.len();
            if cursor {
                // Only as many lines as the typing has reached.
                let mut left = shown;
                lines = 1;
                for piece in pieces {
                    if left <= piece.stops.len() {
                        break;
                    }
                    left -= piece.stops.len();
                    lines += 1;
                }
                lines = lines.min(pieces.len().max(1));
            }
            high += lines as f32 * step;
            page.push((entry, lines, cursor));
        }
        let most = ((high - rect.h) / step).max(0.0);
        state.back = state.back.min(most);
        let within = Shade {
            top: rect.y.round() as i32,
            bottom: (rect.y + rect.h).round() as i32,
            fade_top: 0.0,
            fade_bottom: 0.0,
            light: if state.light > 0.0 { state.light } else { 1.0 },
        };
        // The page is full from the bottom; a short one starts at the top.
        let up = (high - rect.h).max(0.0) - state.back * step;
        let mut y = (rect.y - up).round() as i32;
        let x = rect.x.round() as i32;
        let mut line = 0_u64;
        for (entry, lines, cursor) in page.into_iter().rev() {
            let mut left = if cursor { shown } else { usize::MAX };
            let pieces = entry.pieces.as_deref().unwrap_or(&[]);
            for (n, piece) in pieces.iter().take(lines).enumerate() {
                let far = left.min(piece.stops.len());
                let end = far.checked_sub(1).map_or(0.0, |last| piece.stops[last]);
                let right = if left > piece.stops.len() {
                    f32::MAX
                } else {
                    end
                };
                // A few lines slip aside for a moment.
                let aside = match state.glitched {
                    Some(_) if (line + state.seed).is_multiple_of(4) => (step * 0.4) as i32,
                    _ => 0,
                };
                blit(
                    &piece.pixmap,
                    right,
                    pixmap,
                    (x + aside, y - look.pad),
                    within,
                );
                if cursor && n + 1 == lines && y + step as i32 <= within.bottom {
                    let at = (rect.x + end, y as f32);
                    self.paint_cursor((state.wrong, state.lit), at, &look, fonts, frame, pixmap);
                }
                left = left.saturating_sub(piece.stops.len());
                y += step as i32;
                line += 1;
            }
        }
        if self.scanlines {
            paint_scanlines(rect, frame, pixmap);
        }
        if let Some((text, _)) = &state.label {
            paint_label(text, &look, rect, fonts, frame, pixmap);
        }
    }

    /// The cursor behind what is typed, and a wrong letter before it.
    fn paint_cursor(
        &self,
        (wrong, lit): (Option<char>, bool),
        (mut x, y): (f32, f32),
        look: &Look,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let color = self
            .color(frame.theme, Tone::Accent, None)
            .unwrap_or_else(|| frame.theme.color(Token::Accent));
        if let Some(wrong) = wrong {
            let mut line = fonts.line(&look.face, wrong.encode_utf8(&mut [0; 4]), look.size, true);
            let (wide, high) = fonts.measure(&mut line);
            let ink = self
                .color(frame.theme, Tone::Plain, None)
                .unwrap_or_else(|| frame.theme.color(Token::Text));
            let at = (x.round() as i32, (y + (look.step - high) / 2.0) as i32);
            fonts.draw(&mut line, pixmap, at.0, at.1, ink);
            x += wide;
        }
        if !lit {
            return;
        }
        let thin = (look.size * 0.14).round().max(1.0);
        let (wide, high) = ((look.size * 0.55).round(), (look.step * 0.7).round());
        let (x, y) = (x.round() + 1.0, (y + look.step * 0.15).round());
        let block = match self.cursor {
            Cursor::Block => Rect::from_xywh(x, y, wide, high),
            Cursor::Bar => Rect::from_xywh(x, y, thin, high),
            Cursor::Underline => Rect::from_xywh(x, y + high - thin, wide, thin),
        };
        if let Some(block) = block {
            pixmap.fill_rect(block, &solid(color), Transform::identity(), None);
        }
    }
}

impl State {
    pub fn point(&mut self, over: bool) {
        self.over = over;
    }

    /// Pauses, or goes on.
    pub fn toggle(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    /// Shows `text` for a moment.
    pub fn say(&mut self, text: &str) {
        self.label = Some((text.to_owned(), None));
    }

    pub fn playing(&self) -> Option<Playing> {
        self.table.as_ref()?;
        Some(Playing {
            top: self.row as u64,
            paused: self.paused,
            ended: self.ended,
        })
    }

    /// What is left of the command being played is there at once.
    pub fn skip(&mut self) {
        // Done by the next draw, which knows the settings.
        self.skipped = true;
    }

    /// Nothing is on it, and it waits for the next table.
    pub fn wipe(&mut self) {
        *self = Self {
            row: self.table.as_ref().map_or(0, |table| table.rows.len()),
            ended: true,
            table: self.table.take(),
            seed: self.seed,
            over: self.over,
            look: self.look.take(),
            changes: self.changes.wrapping_add(1),
            ..Self::default()
        };
    }

    /// Goes on from where `old` stood.
    pub fn go_on_from(&mut self, old: &Self) {
        self.table.clone_from(&old.table);
        (self.row, self.ended) = (old.row, old.ended);
        self.phase.clone_from(&old.phase);
        self.entries = old.entries.iter().map(Entry::again).collect();
        self.live = old.live.iter().map(Entry::again).collect();
        (self.prompt, self.typed, self.wrong) = (old.prompt, old.typed, old.wrong);
        (self.paused, self.over, self.seed) = (old.paused, old.over, old.seed);
        self.label.clone_from(&old.label);
    }

    fn changed(&mut self) {
        self.changes = self.changes.wrapping_add(1);
    }

    fn row(&self) -> Option<(&Table, &[Value])> {
        let table = self.table.as_ref()?;
        Some((table, table.rows.get(self.row)?))
    }

    /// Another table is another round, played under what is there.
    fn follow(&mut self, table: Option<Arc<Table>>) {
        let same = match (&self.table, &table) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if same {
            return;
        }
        self.table = table;
        (self.row, self.phase, self.ended) = (0, Phase::Next, false);
        self.last = None;
        self.live.clear();
        self.changed();
    }

    fn push(&mut self, entry: Entry) {
        if self.entries.len() == KEPT {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// What moves, `part` of the way through, 0 to 1.
    fn show(&mut self, part: f32) {
        let Some((table, row)) = self.row() else {
            return;
        };
        let part = part.clamp(0.0, 1.0);
        let words = text(table, row, "text");
        let kind = text(table, row, "kind");
        let seconds = number(table, row, "seconds") as f32;
        let tick = (part * seconds / STEP) as u64;
        let mut tone = Tone::Plain;
        let lines = match kind {
            "progress" => {
                let full = (part * BAR as f32) as usize;
                let (done, rest) = ("#".repeat(full), ".".repeat(BAR - full));
                vec![format!("{words} [{done}{rest}] {:>3.0}%", part * 100.0)]
            }
            "spinner" if part >= 1.0 => vec![format!("{words} {}", text(table, row, "label"))],
            "spinner" => {
                let sign = ["|", "/", "-", "\\"][tick as usize % 4];
                vec![format!("{words} {sign}")]
            }
            "counter" => {
                let (from, to) = (number(table, row, "from"), number(table, row, "to"));
                let at = from + (to - from) * f64::from(part);
                vec![format!("{words} {at:.0}")]
            }
            // The rain is gone when it ends.
            _ if part >= 1.0 => Vec::new(),
            _ => {
                tone = Tone::Good;
                rain(tick, self.look.as_ref())
            }
        };
        let was = self.live.iter().map(|entry| entry.text.as_str());
        if !was.eq(lines.iter().map(String::as_str)) {
            self.live = lines.into_iter().map(|l| Entry::new(l, tone)).collect();
            self.changed();
        }
    }
}

/// Signs that fall: each column is a stream of its own.
fn rain(tick: u64, look: Option<&Look>) -> Vec<String> {
    const SIGNS: &[u8] = b"01<>[]{}#$%&*+=/\\ABCDEF23456789";
    let wide = look.map_or(40.0, |look| look.width / (look.size * 0.62));
    let wide = (wide as u64).clamp(8, 120);
    (0..RAIN as u64)
        .map(|line| {
            let signs = (0..wide).map(|column| {
                let own = column.wrapping_mul(2_654_435_761) >> 7;
                let at = (tick + own).wrapping_sub(line);
                if (at / 3 + own).is_multiple_of(3) {
                    ' '
                } else {
                    char::from(SIGNS[(at.wrapping_mul(31) + own) as usize % SIGNS.len()])
                }
            });
            signs.collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(kind: &str, words: &str, seconds: f64, label: &str) -> Vec<Value> {
        let text = |text: &str| Value::Text(Arc::from(text));
        vec![
            text(kind),
            text(words),
            text(""),
            text(""),
            Value::Number(seconds),
            Value::Number(9.0),
            Value::Number(1.0),
            text(label),
        ]
    }

    fn state(rows: Vec<Vec<Value>>) -> State {
        let names = [
            "kind", "text", "spans", "color", "seconds", "from", "to", "label",
        ];
        let mut state = State {
            seed: 7,
            ..State::default()
        };
        state.follow(Some(Arc::new(Table {
            columns: names.iter().map(|name| Key::from(*name)).collect(),
            rows,
        })));
        state
    }

    fn plain() -> Terminal {
        Terminal {
            slips: false,
            tab_complete: false,
            ..Terminal::default()
        }
    }

    fn seen(state: &State) -> Vec<&str> {
        let all = state.entries.iter().chain(&state.live);
        all.map(|entry| entry.text.as_str()).collect()
    }

    #[test]
    fn a_command_is_typed_then_answered_after_its_wait() {
        let terminal = plain();
        let mut state = state(vec![
            cells("command", "ls", -1.0, "$ "),
            cells("", "one", 0.0, ""),
            cells("command", "id", 2.0, "$ "),
            cells("", "two", 0.0, ""),
        ]);
        terminal.play(&mut state, 0.0);
        assert_eq!((state.typed, terminal.due(&state)), (0, Some(1.2)));
        terminal.play(&mut state, 1.2);
        assert!(matches!(state.phase, Phase::Type { .. }));
        // Two letters and Enter are typed in less than a second.
        terminal.play(&mut state, 0.55);
        assert_eq!((state.typed, seen(&state)), (2, vec!["$ ls"]));
        terminal.play(&mut state, 0.4);
        assert_eq!(seen(&state), ["$ ls", "one", "$ id"]);
        // This one waits as long as it says itself.
        terminal.play(&mut state, 1.2 + 1.0);
        assert_eq!(seen(&state), ["$ ls", "one", "$ id"]);
        assert!(!state.ended);
        terminal.play(&mut state, 3.0);
        assert_eq!(seen(&state), ["$ ls", "one", "$ id", "two"]);
        assert!(state.ended);
        assert_eq!(terminal.due(&state), None);
    }

    #[test]
    fn what_moves_is_drawn_in_its_place_and_ends_whole() {
        let terminal = plain();
        let mut state = state(vec![
            cells("progress", "Ports", 2.0, ""),
            cells("counter", "Left", 2.0, ""),
            cells("spinner", "Asking", 1.0, "done"),
            cells("rain", "", 1.0, ""),
            cells("banner", "OK", 0.0, ""),
        ]);
        terminal.play(&mut state, 1.0);
        assert_eq!(seen(&state), ["Ports [############............]  50%"]);
        assert!(terminal.due(&state).unwrap() <= STEP);
        terminal.play(&mut state, 1.0 + 0.04 + 1.0);
        assert_eq!(seen(&state)[0], "Ports [########################] 100%");
        assert_eq!(seen(&state)[1], "Left 5");
        terminal.play(&mut state, 1.0 + 0.04 + 1.0 + 0.04 + 0.5);
        assert_eq!(seen(&state).len(), 3 + RAIN);
        assert_eq!(seen(&state)[2], "Asking done");
        terminal.play(&mut state, 9.0);
        assert_eq!(
            seen(&state)[1..],
            [
                "Left 1",
                "Asking done",
                "+-------+",
                "|  O K  |",
                "+-------+"
            ]
        );
    }

    #[test]
    fn slips_are_taken_back_and_a_long_path_comes_at_once() {
        let terminal = Terminal::default();
        let run = "copy the /srv/vault/keys/master.key to the other side of the world";
        let (mut slipped, mut completed) = (false, false);
        for seed in 1..60 {
            let strokes = terminal.strokes(run, &mut (seed * 7919));
            let mut last = 0;
            for (n, stroke) in strokes.iter().enumerate() {
                assert!(stroke.shown >= last && stroke.takes > 0.0);
                completed |= stroke.shown > last + 1;
                last = stroke.shown;
                if stroke.wrong.is_some() {
                    slipped = true;
                    assert_eq!(strokes[n + 1].wrong, None);
                    assert_eq!(strokes[n + 1].shown, stroke.shown);
                }
            }
            assert_eq!(last, run.chars().count());
        }
        assert!(slipped && completed);
        let strokes = plain().strokes(run, &mut 1);
        assert_eq!(strokes.len(), run.chars().count() + 1);
    }

    #[test]
    fn finishing_shows_one_command_with_its_whole_answer() {
        let terminal = plain();
        let mut state = state(vec![
            cells("command", "ls", -1.0, "$ "),
            cells("progress", "Ports", 30.0, ""),
            cells("wait", "", 30.0, ""),
            cells("command", "id", -1.0, "$ "),
        ]);
        terminal.finish(&mut state);
        assert_eq!(
            seen(&state),
            ["$ ls", "Ports [########################] 100%", "$ id"]
        );
        assert_eq!(state.typed, 0);
        assert!(!state.ended);
        terminal.finish(&mut state);
        assert_eq!(seen(&state).last(), Some(&"$ id"));
        assert!(state.ended);
    }

    #[test]
    fn another_round_goes_on_under_the_last_and_old_lines_are_let_go() {
        let terminal = plain();
        let rows = || {
            (0..300)
                .map(|n| cells("", &n.to_string(), 0.0, ""))
                .collect()
        };
        let mut state = state(rows());
        terminal.play(&mut state, 60.0);
        assert_eq!((state.entries.len(), state.ended), (300, true));
        let next = self::state(rows()).table;
        state.follow(next);
        assert!(!state.ended);
        terminal.play(&mut state, 60.0);
        assert_eq!(state.entries.len(), KEPT);
        assert_eq!(seen(&state)[0], "100");
        state.wipe();
        assert!(seen(&state).is_empty());
    }
}
