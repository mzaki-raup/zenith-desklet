//! What moves on a dock (docs/specs/dock.md §4.4 to §4.6): the pointer's
//! wave, the hover and click effects, and an icon being carried to another
//! place. All of it goes by the frame's clock, and stops with it.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::time::Duration;

use zenith_core::value::{Table, Value};

use super::Px;
use super::dock::{Click, Dock, Hover, ITEM_COLUMNS, Laid};

/// How fast something goes where it is going: most of the way in this.
const EASE: f32 = 0.055;
/// Between two rounds of an effect that repeats.
const PAUSE: f32 = 0.25;
/// How much larger a carried icon is.
pub(super) const CARRIED: f32 = 1.12;

/// How one item is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    /// Its middle along the bar and its size over its size at rest.
    pub at: Px,
    /// Turned by this, clockwise, in radians.
    pub turn: f32,
    /// How much of its width shows: a flip goes through 0.
    pub flip: f32,
    /// How much it is the one under the pointer, 0 to 1.
    pub lit: f32,
    /// How bright it flashes.
    pub flash: f32,
    /// Everything but the one under the pointer is this far on its way back.
    pub dim: f32,
}

/// An icon being carried.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// Where it was taken from and where it is now, as places on the bar.
    from: usize,
    to: usize,
    /// The pointer along the bar, and how far from the icon's middle it
    /// took it.
    at: f32,
    grab: f32,
    /// It is too far from the bar to be on it.
    off: bool,
}

/// What became of an icon that was let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LetGo {
    /// It went from the first place to the second.
    Moved(usize, usize),
    /// It was let go away from the bar, from this place.
    Off(usize),
}

#[derive(Default)]
pub(super) struct State {
    table: Option<Arc<Table>>,
    /// Which row is at each place, until the items come in that order.
    order: Option<Vec<usize>>,
    before: Option<Vec<usize>>,
    /// The place under the pointer, and the pointer along the resting bar.
    pub over: Option<usize>,
    along: f32,
    /// It is on the bar, if on no item.
    inside: bool,
    /// How much the pointer is on the dock, 0 to 1.
    on: f32,
    /// By place: how much the pointer is on it, when its hover and its
    /// click effect began, and how far it still is from where it goes.
    lit: Vec<f32>,
    hovers: Vec<Option<Duration>>,
    clicks: Vec<Option<Duration>>,
    shift: Vec<f32>,
    held: Option<Held>,
    /// The place of one let go away from the bar, until the items come
    /// without it.
    gone: Option<usize>,
    /// What a click on the label over the bar does, while there is that.
    offer: Option<String>,
    offer_lit: bool,
    pressed: Option<usize>,
    drawn: Option<Duration>,
    moving: bool,
    now: Duration,
    /// Goes up with every change of what is to be seen.
    pub changes: u64,
}

impl State {
    pub fn order(&self) -> Option<&[usize]> {
        self.order.as_deref()
    }

    pub fn carrying(&self) -> Option<usize> {
        self.held.map(|held| held.to)
    }

    /// The place whose icon is not on the bar: carried away from it, or gone.
    pub fn away(&self) -> Option<usize> {
        let off = self.held.filter(|held| held.off);
        off.map(|held| held.to).or(self.gone)
    }

    /// An icon is being carried away from the bar.
    pub fn off(&self) -> bool {
        self.held.is_some_and(|held| held.off)
    }

    /// The label over the bar that can be clicked, and whether the pointer
    /// is on it.
    pub fn offer(&self) -> Option<(&str, bool)> {
        Some((self.offer.as_deref()?, self.offer_lit))
    }

    pub fn set_offer(&mut self, offer: Option<&str>) {
        if self.offer.as_deref() != offer {
            self.offer = offer.map(str::to_owned);
            self.changes += 1;
        }
    }

    /// Whether to draw for the pointer being on the offer, or not.
    pub fn light_offer(&mut self, lit: bool) -> bool {
        let changed = self.offer_lit != lit;
        self.offer_lit = lit;
        self.changes += u64::from(changed);
        changed
    }

    /// The kinds of what is at each place.
    pub fn kinds(&self, dock: &Dock, table: Option<&Table>) -> Vec<bool> {
        let rows = dock.separators(table);
        match &self.order {
            Some(order) if order.len() == rows.len() => order.iter().map(|&r| rows[r]).collect(),
            _ => rows,
        }
    }

    /// The pointer is on the bar at `along` and there on `over`, or gone:
    /// whether to draw now. A dock that is moving is drawn at its next frame
    /// anyway.
    pub fn point(&mut self, dock: &Dock, along: Option<f32>, over: Option<usize>) -> bool {
        if self.held.is_some() {
            return false;
        }
        let inside = along.is_some();
        let along = along.unwrap_or(self.along);
        let follows = dock.hover == Hover::Magnify && along != self.along;
        let changed = over != self.over || inside != self.inside || follows;
        if over != self.over
            && let Some(start) = over.and_then(|n| self.hovers.get_mut(n))
        {
            // From the next frame; one still playing goes on.
            start.get_or_insert(Duration::MAX);
        }
        self.over = over;
        self.inside = inside;
        self.along = along;
        let draw = changed && !self.moving;
        self.moving |= changed;
        self.changes += u64::from(changed);
        draw
    }

    /// The item at the place `n` was clicked.
    pub fn press(&mut self, n: usize) {
        self.pressed = Some(n);
        self.moving = true;
        self.changes += 1;
    }

    /// The icon at the place `n` is taken up at `along`.
    pub fn take(&mut self, dock: &Dock, laid: &Laid, n: usize, along: f32) {
        let Some(cell) = laid.cells.get(n) else {
            return;
        };
        self.held = Some(Held {
            from: n,
            to: n,
            at: along,
            grab: along - dock.middle(cell),
            off: false,
        });
        self.before.clone_from(&self.order);
        self.over = None;
        self.inside = false;
        self.moving = true;
        self.changes += 1;
    }

    /// It is carried to `at`: the others make room where it would go. Away
    /// from the bar that is where it came from. Whether to draw now, as for
    /// [`Self::point`].
    pub fn carry(
        &mut self,
        dock: &Dock,
        table: &Table,
        rect: Px,
        scale: f32,
        at: (f32, f32),
    ) -> bool {
        let Some(mut held) = self.held else {
            return false;
        };
        let along = dock.along(at);
        held.at = along;
        let kinds = self.kinds(dock, Some(table));
        let laid = dock.lay_out(&kinds, rect, scale);
        let middles: Vec<f32> = laid.cells.iter().map(|c| dock.middle(c)).collect();
        // Past the middle of a neighbour is that neighbour's place.
        let here = along - held.grab;
        let mut to = held.to;
        while to + 1 < middles.len()
            && here > middles[to + 1] - (middles[to + 1] - middles[to]) / 2.0
        {
            to += 1;
        }
        while to > 0 && here < middles[to - 1] + (middles[to] - middles[to - 1]) / 2.0 {
            to -= 1;
        }
        held.off = !laid.near(at);
        if held.off {
            to = held.from;
        }
        if to != held.to {
            let mut order = self
                .order
                .take()
                .unwrap_or_else(|| (0..kinds.len()).collect());
            // Where each is seen now, by row, so it slides from there.
            let seen: Vec<(usize, f32)> = order
                .iter()
                .enumerate()
                .map(|(n, &row)| (row, middles[n] + self.shift.get(n).copied().unwrap_or(0.0)))
                .collect();
            let row = order.remove(held.to);
            order.insert(to, row);
            self.order = Some(order);
            let laid = dock.lay_out(&self.kinds(dock, Some(table)), rect, scale);
            let order = self.order.as_deref().unwrap_or_default();
            self.shift = order
                .iter()
                .zip(&laid.cells)
                .map(|(row, cell)| {
                    let was = seen.iter().find(|(r, _)| r == row);
                    was.map_or(0.0, |(_, was)| was - dock.middle(cell))
                })
                .collect();
            held.to = to;
        }
        self.held = Some(held);
        self.changes += 1;
        !std::mem::replace(&mut self.moving, true)
    }

    /// It is let go, `done` where it is or else back where it was: what
    /// became of it, if that is anything.
    pub fn drop(
        &mut self,
        dock: &Dock,
        table: &Table,
        rect: Px,
        scale: f32,
        done: bool,
    ) -> Option<LetGo> {
        let held = self.held.take()?;
        self.moving = true;
        self.changes += 1;
        if done && held.off {
            self.gone = Some(held.from);
            return Some(LetGo::Off(held.from));
        }
        let at = held.at - held.grab;
        if !done {
            self.order = self.before.take();
            self.shift.iter_mut().for_each(|s| *s = 0.0);
        }
        let place = if done { held.to } else { held.from };
        let laid = dock.lay_out(&self.kinds(dock, Some(table)), rect, scale);
        if let (Some(shift), Some(cell)) = (self.shift.get_mut(place), laid.cells.get(place)) {
            *shift = at - dock.middle(cell);
        }
        (done && held.from != held.to).then_some(LetGo::Moved(held.from, held.to))
    }

    /// Goes on to `now`; whether there is more to come.
    pub fn advance(
        &mut self,
        dock: &Dock,
        table: Option<&Arc<Table>>,
        now: Duration,
        animations: bool,
    ) -> bool {
        self.now = now;
        let count = table.map_or(0, |t| t.rows.len());
        // Another number of windows is the same items: one that is being
        // carried stays in the hand.
        fn item(row: &[Value]) -> &[Value] {
            &row[..row.len().min(ITEM_COLUMNS)]
        }
        let same = match (&self.table, table) {
            (Some(a), Some(b)) => {
                Arc::ptr_eq(a, b)
                    || a.rows.len() == b.rows.len()
                        && a.rows.iter().zip(&b.rows).all(|(a, b)| item(a) == item(b))
            }
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            // The items came, in the order they were put or another.
            self.order = None;
            self.before = None;
            self.held = None;
            self.gone = None;
        }
        self.table = table.cloned();
        if self.lit.len() != count {
            self.over = self.over.filter(|n| *n < count);
            self.lit = vec![0.0; count];
            self.shift = vec![0.0; count];
            self.hovers = vec![None; count];
            self.clicks = vec![None; count];
            self.moving = true;
        }
        if !self.moving {
            self.drawn = None;
            return false;
        }
        let passed = self
            .drawn
            .map_or(1.0 / 60.0, |last| now.saturating_sub(last).as_secs_f32());
        self.drawn = Some(now);
        let part = if animations {
            1.0 - (-passed.min(0.1) / EASE).exp()
        } else {
            1.0
        };
        let mut more = false;
        let mut go = |value: &mut f32, to: f32, near: f32| {
            *value += (to - *value) * part;
            if (to - *value).abs() < near {
                *value = to;
            }
            more |= *value != to;
        };
        go(&mut self.on, f32::from(u8::from(self.inside)), 0.004);
        for (n, lit) in self.lit.iter_mut().enumerate() {
            go(lit, f32::from(u8::from(self.over == Some(n))), 0.004);
        }
        for shift in &mut self.shift {
            go(shift, 0.0, 0.3);
        }
        if let Some(start) = self.pressed.take().and_then(|n| self.clicks.get_mut(n)) {
            *start = Some(now);
        }
        let (hover, click) = (dock.hover.seconds(), dock.click.seconds());
        for (n, start) in self.hovers.iter_mut().enumerate() {
            if *start == Some(Duration::MAX) {
                *start = Some(now);
            }
            let Some(began) = *start else {
                continue;
            };
            let gone = now.saturating_sub(began).as_secs_f32();
            let again = dock.repeat && self.over == Some(n) && gone >= hover + PAUSE;
            if !animations || hover == 0.0 || (gone >= hover && !dock.repeat) {
                *start = None;
            } else if again {
                *start = Some(now);
            } else if gone >= hover && self.over != Some(n) {
                *start = None;
            }
        }
        for start in &mut self.clicks {
            let gone = start.map(|began| now.saturating_sub(began).as_secs_f32());
            if !animations || gone.is_some_and(|gone| gone >= click) {
                *start = None;
            }
        }
        more |= self.hovers.iter().chain(&self.clicks).any(Option::is_some);
        self.moving = more;
        self.changes += 1;
        more
    }

    /// Where the bar and everything on it is now, over where `laid` has it
    /// at rest.
    pub fn poses(&self, dock: &Dock, laid: &Laid) -> (Px, Vec<Pose>) {
        let lies = dock.edge.lies();
        let unit = laid.icon;
        let wave = if dock.hover == Hover::Magnify {
            (dock.hover_size - 1.0) * self.on
        } else {
            0.0
        };
        let reach = dock.spread * laid.pitch;
        // The point under the pointer stays under it.
        let push = |c: f32| {
            let d = c - self.along;
            let near = d.clamp(-reach, reach);
            c + wave * (near / 2.0 + reach / TAU * (PI * near / reach).sin())
        };
        let grown = |c: f32| {
            let d = (c - self.along).abs() / reach;
            if d < 1.0 {
                1.0 + wave * (PI / 2.0 * d).cos().powi(2)
            } else {
                1.0
            }
        };
        let poses = laid.cells.iter().enumerate().map(|(n, cell)| {
            let of = |list: &[f32]| list.get(n).copied().unwrap_or(0.0);
            let (lit, rest) = (of(&self.lit), dock.middle(cell));
            let separator = cell.w.min(cell.h) < unit * 0.9;
            let mut size = if separator { 1.0 } else { grown(rest) };
            let mut middle = push(rest) + of(&self.shift);
            let (mut away, mut turn, mut flip, mut flash) = (0.0, 0.0, 1.0f32, 0.0);
            let through = |start: Option<&Option<Duration>>, length: f32| {
                let began = (*start?)?;
                let gone = self.now.checked_sub(began)?.as_secs_f32();
                (length > 0.0 && gone < length).then_some(gone / length)
            };
            let extra = dock.hover_size - 1.0;
            match dock.hover {
                Hover::Grow => size += extra * lit,
                Hover::Lift => away += 0.22 * lit,
                _ => {}
            }
            if let Some(t) = through(self.hovers.get(n), dock.hover.seconds()) {
                match dock.hover {
                    Hover::Jump => away += 1.6 * t * (1.0 - t),
                    Hover::Bounce => away += 0.4 * (3.0 * PI * t).sin().abs() * (1.0 - t),
                    Hover::Wiggle => turn = 0.24 * (4.0 * TAU * t).sin() * (1.0 - t),
                    Hover::Pulse => size += extra * (PI * t).sin(),
                    Hover::Spin => turn = TAU * t * t * (3.0 - 2.0 * t),
                    Hover::Flip => flip = (TAU * t).cos(),
                    _ => {}
                }
            }
            if let Some(t) = through(self.clicks.get(n), dock.click.seconds()) {
                match dock.click {
                    Click::Bounce => away += 0.4 * (3.0 * PI * t).sin().abs() * (1.0 - t),
                    Click::Press => size *= 1.0 - 0.18 * (PI * t).sin(),
                    Click::Flash => flash = 1.0 - t,
                    Click::None => {}
                }
            }
            if let Some(held) = self.held.filter(|held| held.to == n) {
                (middle, size) = (held.at - held.grab, CARRIED);
                // It stays on the bar it is carried along.
                let (from, to) = dock.ends(&laid.panel);
                let half = unit / 2.0;
                middle = middle.clamp(from + half, (to - half).max(from + half));
            }
            Pose {
                at: dock.grown(cell, middle, size, away * unit),
                turn,
                flip,
                lit,
                flash,
                dim: if dock.dim {
                    1.0 - 0.55 * self.on * (1.0 - lit)
                } else {
                    1.0
                },
            }
        });
        let poses = poses.collect();
        let mut panel = laid.panel;
        if wave > 0.0 && !laid.cells.is_empty() {
            let (from, to) = dock.ends(&panel);
            let (from, to) = (push(from).round(), push(to).round());
            if lies {
                (panel.x, panel.w) = (from, to - from);
            } else {
                (panel.y, panel.h) = (from, to - from);
            }
        }
        (panel, poses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::dock::{DockRow, dock_rows};

    const ALL: Px = Px {
        x: 0.0,
        y: 0.0,
        w: 500.0,
        h: 140.0,
    };

    fn table(names: &[&str]) -> Arc<Table> {
        with_windows(names, 0)
    }

    fn with_windows(names: &[&str], windows: usize) -> Arc<Table> {
        let row = |name: &&str| DockRow {
            label: Arc::from(*name),
            windows,
            ..DockRow::default()
        };
        match dock_rows(names.iter().map(row)) {
            Value::Table(table) => table,
            _ => unreachable!("a dock's rows are a table"),
        }
    }

    fn at_rest(dock: &Dock) -> Laid {
        dock.lay_out(&[false; 5], ALL, 1.0)
    }

    /// Draws `state` 60 times a second until it is still; how many draws.
    fn settle(state: &mut State, dock: &Dock, table: &Arc<Table>, from: &mut Duration) -> usize {
        for n in 1..600 {
            *from += Duration::from_millis(16);
            if !state.advance(dock, Some(table), *from, true) {
                return n;
            }
        }
        panic!("it never came to rest");
    }

    #[test]
    fn a_window_that_opens_does_not_take_a_carried_icon_out_of_the_hand() {
        let dock = Dock::default();
        let names = ["a", "b", "c", "d", "e"];
        let (none, laid) = (table(&names), at_rest(&dock));
        let (mut state, mut now) = (State::default(), Duration::ZERO);
        settle(&mut state, &dock, &none, &mut now);
        state.take(&dock, &laid, 1, dock.middle(&laid.cells[1]));
        now += Duration::from_millis(16);
        state.advance(&dock, Some(&with_windows(&names, 2)), now, true);
        assert_eq!(state.carrying(), Some(1));
        now += Duration::from_millis(16);
        state.advance(&dock, Some(&table(&["b", "a", "c", "d", "e"])), now, true);
        assert_eq!(state.carrying(), None);
    }

    #[test]
    fn the_wave_keeps_the_point_under_the_pointer_and_then_stops() {
        let dock = Dock {
            spread: 2.0,
            ..Dock::default()
        };
        let (table, laid) = (table(&["a", "b", "c", "d", "e"]), at_rest(&dock));
        let (mut state, mut now) = (State::default(), Duration::ZERO);
        settle(&mut state, &dock, &table, &mut now);
        let (still, before) = state.poses(&dock, &laid);
        assert_eq!((still.x, still.w), (laid.panel.x, laid.panel.w));
        assert_eq!(before[2].at.w, dock.icon);

        let middle = dock.middle(&laid.cells[2]);
        assert!(state.point(&dock, Some(middle), Some(2)));
        settle(&mut state, &dock, &table, &mut now);
        let (wide, poses) = state.poses(&dock, &laid);
        assert!((poses[2].at.w - dock.icon * 1.5).abs() < 0.1);
        assert!((dock.middle(&poses[2].at) - middle).abs() < 0.1);
        assert!(poses[1].at.w > dock.icon && poses[1].at.w < poses[2].at.w);
        assert!(wide.w > still.w && wide.x >= 0.0 && wide.x + wide.w <= ALL.w);
        for pair in poses.windows(2) {
            assert!(pair[0].at.x + pair[0].at.w <= pair[1].at.x + 0.1);
        }

        assert!(state.point(&dock, None, None));
        settle(&mut state, &dock, &table, &mut now);
        assert_eq!(state.poses(&dock, &laid).0.w, still.w);
        assert!(!state.advance(&dock, Some(&table), now, true));
    }

    #[test]
    fn an_effect_plays_once_and_again_only_when_asked() {
        for hover in [Hover::Jump, Hover::Wiggle, Hover::Spin, Hover::Flip] {
            let mut dock = Dock {
                hover,
                ..Dock::default()
            };
            let table = table(&["a", "b", "c", "d", "e"]);
            let (mut state, mut now) = (State::default(), Duration::ZERO);
            settle(&mut state, &dock, &table, &mut now);
            state.point(&dock, Some(100.0), Some(1));
            let draws = settle(&mut state, &dock, &table, &mut now);
            assert!(draws > 20 && draws < 80, "{hover:?}: {draws}");
            dock.repeat = true;
            state.point(&dock, None, None);
            settle(&mut state, &dock, &table, &mut now);
            state.point(&dock, Some(100.0), Some(1));
            for _ in 0..200 {
                now += Duration::from_millis(16);
                assert!(state.advance(&dock, Some(&table), now, true));
            }
            // Without animations it is over at once.
            assert!(!state.advance(&dock, Some(&table), now, false));
        }
    }

    #[test]
    fn a_carried_icon_makes_the_others_give_way() {
        let dock = Dock::default();
        let (table, laid) = (table(&["a", "b", "c", "d", "e"]), at_rest(&dock));
        let (mut state, mut now) = (State::default(), Duration::ZERO);
        settle(&mut state, &dock, &table, &mut now);
        let middle = |n: usize| (dock.middle(&laid.cells[n]), laid.cells[n].y + 10.0);
        state.take(&dock, &laid, 1, middle(1).0);
        assert!(!state.point(&dock, Some(middle(4).0), Some(4)));
        state.carry(&dock, &table, ALL, 1.0, middle(3));
        assert_eq!(state.order(), Some(&[0, 2, 3, 1, 4][..]));
        assert_eq!(state.carrying(), Some(3));
        // The one that gave way is still on its way.
        let (_, poses) = state.poses(&dock, &laid);
        assert!(dock.middle(&poses[1].at) > middle(1).0 + 10.0);
        // Far from the bar it is back where it was, and goes nowhere.
        state.carry(&dock, &table, ALL, 1.0, (middle(3).0, -200.0));
        assert_eq!(state.order(), Some(&[0, 1, 2, 3, 4][..]));
        state.carry(&dock, &table, ALL, 1.0, middle(0));
        assert_eq!(
            state.drop(&dock, &table, ALL, 1.0, true),
            Some(LetGo::Moved(1, 0))
        );
        settle(&mut state, &dock, &table, &mut now);
        assert_eq!(state.order(), Some(&[1, 0, 2, 3, 4][..]));

        // The items as they were put come from the host: the same picture.
        let put = self::table(&["b", "a", "c", "d", "e"]);
        settle(&mut state, &dock, &put, &mut now);
        assert_eq!(state.order(), None);
        state.take(&dock, &laid, 0, middle(0).0);
        state.carry(&dock, &put, ALL, 1.0, middle(2));
        assert_eq!(state.drop(&dock, &put, ALL, 1.0, false), None);
        assert_eq!(state.order(), None);
    }
}
