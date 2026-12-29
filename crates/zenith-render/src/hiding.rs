//! A dock on its way behind the edge of the screen, or back
//! (docs/specs/dock.md §4.14): when it goes, and one frame of it, made from
//! its finished picture.

use std::time::Duration;

use crate::element::Edge;

/// How long it takes at the ordinary speed.
const LENGTH: Duration = Duration::from_millis(260);

/// When a dock is out of the way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoHide {
    #[default]
    Never,
    Always,
    /// While a window is over its place.
    Covered,
}

impl AutoHide {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "never" => Self::Never,
            "always" => Self::Always,
            "covered" => Self::Covered,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HideEffect {
    #[default]
    Slide,
    Fade,
    /// Into the middle of the edge.
    Shrink,
    /// Each icon with its piece of the bar after the one before it.
    OneByOne,
}

impl HideEffect {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "slide" => Self::Slide,
            "fade" => Self::Fade,
            "shrink" => Self::Shrink,
            "one-by-one" => Self::OneByOne,
            _ => return None,
        })
    }
}

/// How a dock hides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hides {
    pub when: AutoHide,
    pub effect: HideEffect,
    /// From the moment nothing keeps it.
    pub delay: Duration,
    /// How long it is on its way.
    pub length: Duration,
}

impl Default for Hides {
    fn default() -> Self {
        Self {
            when: AutoHide::default(),
            effect: HideEffect::default(),
            delay: Duration::from_millis(500),
            length: LENGTH,
        }
    }
}

impl Hides {
    /// At `percent` of the ordinary speed.
    pub(crate) fn at_speed(&mut self, percent: i64) {
        self.length = LENGTH.mul_f32(100.0 / percent.max(1) as f32);
    }
}

/// Where a dock is between there and away.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hiding {
    /// 0 is there, 1 is away.
    away: f32,
    /// Since when nothing has kept it.
    free: Option<Duration>,
    /// It stays at least until then.
    until: Duration,
    last: Option<Duration>,
}

impl Hiding {
    /// It is there until `until` at least, for the user to see it.
    pub fn show_until(&mut self, until: Duration) {
        self.until = self.until.max(until);
    }

    /// Nothing of it is to be seen.
    pub fn is_away(&self) -> bool {
        self.away >= 1.0
    }

    /// 0 there, 1 away, 0.5 on its way at a moment it is neither: eased.
    pub fn away(&self) -> f32 {
        self.away * self.away * (3.0 - 2.0 * self.away)
    }

    /// Goes on to `now`, `kept` where it is seen or not, `length` for the
    /// whole way: whether it moves, and else how long until it does.
    pub fn advance(
        &mut self,
        now: Duration,
        kept: bool,
        delay: Duration,
        length: Duration,
    ) -> (bool, Option<Duration>) {
        let passed = self.last.map_or(Duration::ZERO, |last| now - last.min(now));
        let mut wait = None;
        let goes = if kept || now < self.until {
            self.free = None;
            if !kept {
                wait = Some(self.until - now);
            }
            false
        } else {
            let since = *self.free.get_or_insert(now);
            let left = (since + delay).saturating_sub(now);
            wait = (!left.is_zero()).then_some(left);
            left.is_zero()
        };
        let to = f32::from(u8::from(goes));
        // The first step of a move is one frame, however long it stood.
        let part = if length.is_zero() {
            1.0
        } else {
            passed.as_secs_f32().clamp(1.0 / 60.0, 0.05) / length.as_secs_f32()
        };
        self.away = if goes {
            (self.away + part).min(1.0)
        } else {
            (self.away - part).max(0.0)
        };
        let moving = self.away != to;
        self.last = moving.then_some(now);
        (moving, wait)
    }
}

/// A dock's finished picture, and where on it what matters is.
pub struct Whole<'a> {
    /// Premultiplied, `size` pixels.
    pub rgba: &'a [u8],
    pub size: (u32, u32),
    pub edge: Edge,
    /// Where each piece of the bar begins along the edge, for one by one.
    pub pieces: &'a [f32],
}

/// The frame of `whole` that is `away` (0 there, 1 gone), into `into`.
pub fn draw(effect: HideEffect, whole: &Whole<'_>, away: f32, into: &mut Vec<u8>) {
    let (w, h) = (whole.size.0 as usize, whole.size.1 as usize);
    into.clear();
    into.resize(whole.rgba.len(), 0);
    let from = whole.rgba.as_chunks::<4>().0;
    if from.len() != w * h || w == 0 || away >= 1.0 {
        return;
    }
    let (lies, across) = (whole.edge.lies(), if whole.edge.lies() { h } else { w });
    let away = away.max(0.0);
    // Behind the edge it is also let go of, so that nothing is cut off hard
    // at the gap the dock keeps from it.
    let shown = |gone: f32| 1.0 - ((gone - 0.6) / 0.4).clamp(0.0, 1.0);
    let count = whole.pieces.len().max(1) as f32;
    // How far the piece at `along` is on its way.
    let gone = |along: usize| {
        if effect != HideEffect::OneByOne {
            return away;
        }
        let along = along as f32;
        let n = whole.pieces.iter().filter(|from| **from <= along).count();
        let late = 0.6 * (n.saturating_sub(1) as f32) / count;
        ((away - late) / 0.4).clamp(0.0, 1.0)
    };
    let middle = (w as f32 / 2.0, h as f32 / 2.0);
    for (y, row) in into.as_chunks_mut::<4>().0.chunks_exact_mut(w).enumerate() {
        for (x, px) in row.iter_mut().enumerate() {
            let gone = gone(if lies { x } else { y });
            let (sx, sy, much) = match effect {
                HideEffect::Fade => (x as f32, y as f32, 1.0 - gone),
                HideEffect::Shrink => {
                    let size = 1.0 - gone;
                    let along = |at: usize, middle: f32| (at as f32 - middle) / size + middle;
                    // From the edge, which stays where it is.
                    let far = |at: usize, all: usize, near: bool| {
                        let end = if near { 0.0 } else { all as f32 - 1.0 };
                        (at as f32 - end) / size + end
                    };
                    let (sx, sy) = match whole.edge {
                        Edge::Bottom | Edge::Top => {
                            (along(x, middle.0), far(y, h, whole.edge == Edge::Top))
                        }
                        Edge::Left | Edge::Right => {
                            (far(x, w, whole.edge == Edge::Left), along(y, middle.1))
                        }
                    };
                    (sx, sy, shown(gone))
                }
                HideEffect::Slide | HideEffect::OneByOne => {
                    let by = gone * across as f32;
                    let (x, y) = (x as f32, y as f32);
                    let (sx, sy) = match whole.edge {
                        Edge::Bottom => (x, y - by),
                        Edge::Top => (x, y + by),
                        Edge::Left => (x + by, y),
                        Edge::Right => (x - by, y),
                    };
                    (sx, sy, shown(gone))
                }
            };
            let (sx, sy) = (sx.round(), sy.round());
            if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
                continue;
            }
            let share = (much * 256.0) as u32;
            *px = from[sy as usize * w + sx as usize].map(|c| ((u32::from(c) * share) >> 8) as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn it_goes_once_nothing_has_kept_it_for_the_delay_and_then_rests() {
        let mut hiding = Hiding::default();
        let (delay, length) = (500 * MS, 200 * MS);
        assert_eq!(hiding.advance(MS, true, delay, length), (false, None));
        let free = hiding.advance(1000 * MS, false, delay, length);
        assert_eq!(free, (false, Some(delay)));
        // Something kept it again: the delay starts over.
        hiding.advance(1200 * MS, true, delay, length);
        let again = hiding.advance(1300 * MS, false, delay, length);
        assert_eq!(again, (false, Some(delay)));
        let mut now = 1800 * MS;
        let mut frames = 0;
        while hiding.advance(now, false, delay, length).0 {
            now += 16 * MS;
            frames += 1;
        }
        assert!(hiding.is_away());
        assert!((10..=14).contains(&frames), "{frames}");
        assert_eq!(hiding.advance(now, false, delay, length), (false, None));
        // Back at once when something keeps it.
        assert!(hiding.advance(now + 5000 * MS, true, delay, length).0);
        assert!(!hiding.is_away());
    }

    #[test]
    fn without_animations_it_is_there_or_not() {
        let mut hiding = Hiding::default();
        let none = Duration::ZERO;
        assert_eq!(hiding.advance(MS, false, none, none), (false, None));
        assert!(hiding.is_away());
        hiding.advance(2 * MS, true, none, none);
        assert!(!hiding.is_away());
    }

    #[test]
    fn a_change_shows_it_for_a_while() {
        let mut hiding = Hiding::default();
        hiding.show_until(2000 * MS);
        let none = Duration::ZERO;
        let waits = hiding.advance(500 * MS, false, none, none);
        assert_eq!(waits, (false, Some(1500 * MS)));
        hiding.advance(2000 * MS, false, none, none);
        assert!(hiding.is_away());
    }

    #[test]
    fn every_effect_ends_with_nothing_and_begins_with_all() {
        let (w, h) = (40u32, 20u32);
        let rgba = [90, 60, 30, 255].repeat((w * h) as usize);
        for effect in [
            HideEffect::Slide,
            HideEffect::Fade,
            HideEffect::Shrink,
            HideEffect::OneByOne,
        ] {
            for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
                let whole = Whole {
                    rgba: &rgba,
                    size: (w, h),
                    edge,
                    pieces: &[0.0, 10.0],
                };
                let mut out = Vec::new();
                draw(effect, &whole, 0.0, &mut out);
                assert!(out == rgba, "{effect:?} {edge:?}");
                draw(effect, &whole, 0.5, &mut out);
                let left: u64 = out.iter().map(|c| u64::from(*c)).sum();
                let all: u64 = rgba.iter().map(|c| u64::from(*c)).sum();
                assert!(left > 0 && left < all, "{effect:?} {edge:?}");
                draw(effect, &whole, 1.0, &mut out);
                assert!(out.iter().all(|c| *c == 0), "{effect:?} {edge:?}");
            }
        }
    }

    #[test]
    fn it_slides_towards_its_own_edge() {
        let (w, h) = (3u32, 4u32);
        let mut rgba = vec![0; (w * h * 4) as usize];
        // One pixel in the top left.
        rgba[..4].copy_from_slice(&[255; 4]);
        let whole = Whole {
            rgba: &rgba,
            size: (w, h),
            edge: Edge::Bottom,
            pieces: &[],
        };
        let mut out = Vec::new();
        draw(HideEffect::Slide, &whole, 0.25, &mut out);
        assert_eq!(out[(w * 4) as usize..][..4], [255; 4]);
        assert_eq!(out[..4], [0; 4]);
    }
}
