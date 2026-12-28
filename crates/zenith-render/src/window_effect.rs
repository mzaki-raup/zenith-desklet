//! How an app's window goes into its icon on a dock and comes out of it
//! (docs/specs/dock.md §4.8): which part of it is where at a moment. What
//! draws it can only move, stretch and fade upright pieces (ADR-045), so
//! that is all an effect is made of.

use std::f32::consts::PI;

use crate::Edge;

/// The most pieces a window is ever cut in.
pub const MOST_PIECES: usize = 180;
/// Strips of the effects that bend: the more, the smaller the steps at their
/// sides.
const STRIPS: usize = MOST_PIECES;
/// Places of a window looked at to say where its strips are cut.
const LOOKS: usize = 360;
/// Tiles across and along the way.
const TILES: (usize, usize) = (12, 8);
const SLATS: usize = 16;
const PLEATS: f32 = 6.0;
/// The thickness of the beam, in pixels.
const BEAM: f32 = 4.0;

/// A rectangle: of the screen in pixels, or of a window with both its sides
/// 1 long.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// One piece of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// What it shows, of a window with both its sides 1 long.
    pub part: Area,
    /// Where, on the screen.
    pub at: Area,
    /// 0 is clear, 1 is solid.
    pub alpha: f32,
}

/// What is seen at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    pub pieces: Vec<Piece>,
    /// A line in the accent colour, over the pieces.
    pub line: Option<Area>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowEffect {
    None,
    #[default]
    Genie,
    Suck,
    Scale,
    Wave,
    Tornado,
    Tiles,
    Shatter,
    Blinds,
    Fold,
    Beam,
}

impl WindowEffect {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "none" => Self::None,
            "genie" => Self::Genie,
            "suck" => Self::Suck,
            "scale" => Self::Scale,
            "wave" => Self::Wave,
            "tornado" => Self::Tornado,
            "tiles" => Self::Tiles,
            "shatter" => Self::Shatter,
            "blinds" => Self::Blinds,
            "fold" => Self::Fold,
            "beam" => Self::Beam,
            _ => return None,
        })
    }

    /// The window at `t` of its way from where it is (0) into the `icon` of
    /// a dock on `edge` (1). Coming out is the same backwards.
    pub fn at(self, t: f32, window: Area, icon: Area, edge: Edge) -> Moment {
        let t = t.clamp(0.0, 1.0);
        let way = Way::new(window, icon, edge);
        let mut moment = Moment::default();
        let out = &mut moment.pieces;
        match self {
            Self::None => {}
            // Beside or behind its icon there is no way to pour along.
            Self::Genie if way.ahead() => way.genie(t, out),
            Self::Suck if way.ahead() => way.suck(t, out),
            Self::Genie | Self::Suck | Self::Scale => way.strips(1, out, |v| {
                let e = ease(t);
                (way.depth(v, e), way.sides(e), fade(t))
            }),
            Self::Wave => way.curved(out, |v| {
                let e = ease(t);
                let swing = 0.08 * way.long() * (PI * t).sin() * (v * 3.0 * PI - t * 9.0).sin();
                (way.depth(v, e), moved(way.sides(e), swing), fade(t))
            }),
            Self::Tornado => way.curved(out, |v| {
                let e = ease(late(t, 1.0 - v, 0.35));
                // Narrow at the icon's end, as a funnel is.
                let narrow = mix(1.0, mix(0.9, 0.12, v), (PI * t).sin());
                let swing = 0.10 * way.long() * (PI * t).sin() * (v * 2.5 * PI - t * 16.0).sin();
                let sides = scaled(way.sides(e), narrow);
                (way.depth(v, e), moved(sides, swing), fade(t))
            }),
            Self::Tiles => way.tiles(out, |n, _, v| {
                let far = (1.0 - v) * 0.8 + noise(n) * 0.2;
                let e = ease(late(t, far, 0.5));
                (e, (0.0, 0.0), 1.0, fade(late(t, far, 0.5)))
            }),
            Self::Shatter => way.tiles(out, |n, across, v| {
                let burst = (PI * t.powf(0.6)).sin() * 0.22;
                let push = |from: f32, seed: usize| (from - 0.5) + (noise(seed) - 0.5) * 0.9;
                let off = (
                    push(across, n) * burst * way.long(),
                    push(v, n + 1000) * burst * way.deep(),
                );
                let small = 1.0 - 0.35 * (PI * t).sin();
                (ease(t * t), off, small, fade(t))
            }),
            Self::Blinds => way.blinds(t, out),
            Self::Fold => {
                let shut = ease(t / 0.55);
                let e = ease((t - 0.35) / 0.65);
                way.strips(STRIPS, out, |v| {
                    // It gathers at its near side, each pleat in and out.
                    let v = mix(v, 1.0 - (1.0 - v) * 0.12, shut);
                    (way.depth(v, e), way.sides(e), fade(t))
                });
                for (n, piece) in out.iter_mut().enumerate() {
                    let pleat = (n as f32 / STRIPS as f32 * PLEATS * 2.0) % 2.0;
                    let inward = 1.0 - (pleat - 1.0).abs();
                    way.narrow(&mut piece.at, 1.0 - 0.16 * inward * (PI * t).sin());
                }
            }
            Self::Beam => {
                let shut = ease(t / 0.5);
                let run = ease((t - 0.45) / 0.55);
                let thin = (BEAM / way.deep().max(BEAM)).min(1.0);
                let depth = |v: f32| {
                    let v = 0.5 + (v - 0.5) * mix(1.0, thin, shut);
                    way.depth(v, 0.0)
                };
                if shut < 1.0 {
                    way.strips(1, out, |v| (depth(v), way.sides(0.0), 1.0 - shut * shut));
                }
                if t > 0.0 && t < 1.0 {
                    let middle = mix(way.depth(0.5, 0.0), way.middle(), run);
                    let sides = way.sides(run);
                    let thick = BEAM * shut;
                    moment.line =
                        Some(way.area((middle - thick / 2.0, middle + thick / 2.0), sides));
                }
            }
        }
        moment
    }
}

/// A window and its icon seen along the way between them: `depth` grows
/// from the far side of the window to the edge the dock is on, whichever
/// that is, and `sides` are across it.
struct Way {
    lies: bool,
    /// Depth grows against the screen's own direction.
    turned: bool,
    /// From and to in depth, then across.
    window: ((f32, f32), (f32, f32)),
    icon: ((f32, f32), (f32, f32)),
}

impl Way {
    fn new(window: Area, icon: Area, edge: Edge) -> Self {
        let lies = edge.lies();
        let turned = matches!(edge, Edge::Top | Edge::Left);
        let seen = |a: Area| {
            let (x, y) = ((a.x, a.x + a.w), (a.y, a.y + a.h));
            let (depth, sides) = if lies { (y, x) } else { (x, y) };
            let depth = if turned { (-depth.1, -depth.0) } else { depth };
            (depth, sides)
        };
        Self {
            lies,
            turned,
            window: seen(window),
            icon: seen(icon),
        }
    }

    fn deep(&self) -> f32 {
        self.window.0.1 - self.window.0.0
    }

    fn long(&self) -> f32 {
        self.window.1.1 - self.window.1.0
    }

    /// The icon's middle in depth.
    fn middle(&self) -> f32 {
        (self.icon.0.0 + self.icon.0.1) / 2.0
    }

    /// Whether the icon is far enough past the window's far side.
    fn ahead(&self) -> bool {
        self.middle() - self.window.0.0 > self.deep() * 0.4
    }

    /// The place `v` of the window's depth, `e` of the way to the icon.
    fn depth(&self, v: f32, e: f32) -> f32 {
        let at = |(from, to): (f32, f32)| mix(from, to, v);
        mix(at(self.window.0), at(self.icon.0), e)
    }

    fn sides(&self, e: f32) -> (f32, f32) {
        let (window, icon) = (self.window.1, self.icon.1);
        (mix(window.0, icon.0, e), mix(window.1, icon.1, e))
    }

    fn area(&self, depth: (f32, f32), sides: (f32, f32)) -> Area {
        let depth = if self.turned {
            (-depth.1, -depth.0)
        } else {
            depth
        };
        let (x, y) = if self.lies {
            (sides, depth)
        } else {
            (depth, sides)
        };
        Area {
            x: x.0,
            y: y.0,
            w: (x.1 - x.0).max(0.0),
            h: (y.1 - y.0).max(0.0),
        }
    }

    /// The part of the window from `v.0` to `v.1` deep and `across`.
    fn part(&self, v: (f32, f32), across: (f32, f32)) -> Area {
        let v = if self.turned {
            (1.0 - v.1, 1.0 - v.0)
        } else {
            v
        };
        let (x, y) = if self.lies { (across, v) } else { (v, across) };
        Area {
            x: x.0,
            y: y.0,
            w: x.1 - x.0,
            h: y.1 - y.0,
        }
    }

    /// The window in `n` strips: `place` says how deep the place `v` is,
    /// where its sides are and how solid it is there.
    fn strips(
        &self,
        n: usize,
        out: &mut Vec<Piece>,
        place: impl Fn(f32) -> (f32, (f32, f32), f32),
    ) {
        for strip in 0..n {
            let v = (strip as f32 / n as f32, (strip + 1) as f32 / n as f32);
            out.push(self.strip(v, &place));
        }
    }

    fn strip(&self, v: (f32, f32), place: impl Fn(f32) -> (f32, (f32, f32), f32)) -> Piece {
        let (_, sides, alpha) = place((v.0 + v.1) / 2.0);
        Piece {
            part: self.part(v, (0.0, 1.0)),
            at: self.area((place(v.0).0, place(v.1).0), sides),
            alpha,
        }
    }

    /// The same in [`STRIPS`] strips, cut close together where the sides run
    /// in or out, so that every step there is about as small, and far apart
    /// where they are straight or there is nothing to see.
    fn curved(&self, out: &mut Vec<Piece>, place: impl Fn(f32) -> (f32, (f32, f32), f32)) {
        let look = |n: usize| place(n as f32 / LOOKS as f32);
        // How much there is to show up to each place looked at.
        let mut upto = Vec::with_capacity(LOOKS + 1);
        let (mut sum, mut last) = (0.0, look(0));
        upto.push(sum);
        for n in 1..=LOOKS {
            let next = look(n);
            let deep = (next.0 - last.0).abs();
            if deep > 0.01 {
                let left = (next.1.0 - last.1.0).abs();
                let right = (next.1.1 - last.1.1).abs();
                sum += left.max(right) + deep * 0.25;
            }
            upto.push(sum);
            last = next;
        }
        if sum <= 0.0 {
            return self.strips(STRIPS, out, place);
        }
        let (mut from, mut n) = (0.0, 1);
        for strip in 1..=STRIPS {
            let goal = sum * strip as f32 / STRIPS as f32;
            while n < LOOKS && upto[n] < goal {
                n += 1;
            }
            let step = upto[n] - upto[n - 1];
            let into = if step > 0.0 {
                ((goal - upto[n - 1]) / step).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let to = if strip == STRIPS {
                1.0
            } else {
                ((n - 1) as f32 + into) / LOOKS as f32
            };
            out.push(self.strip((from, to), &place));
            from = to;
        }
    }

    /// The window in tiles. `place` has a tile's number and its middle, and
    /// says how far on it is, how far off its way, how large, how solid.
    fn tiles(
        &self,
        out: &mut Vec<Piece>,
        place: impl Fn(usize, f32, f32) -> (f32, (f32, f32), f32, f32),
    ) {
        let (columns, rows) = TILES;
        for n in 0..columns * rows {
            let cell = |n: usize, of: usize| (n as f32 / of as f32, (n + 1) as f32 / of as f32);
            let (across, v) = (cell(n % columns, columns), cell(n / columns, rows));
            let middle = |c: (f32, f32)| (c.0 + c.1) / 2.0;
            let (e, off, size, alpha) = place(n, middle(across), middle(v));
            let (from, to) = self.sides(e);
            let sides = (mix(from, to, across.0), mix(from, to, across.1));
            let depth = (self.depth(v.0, e), self.depth(v.1, e));
            out.push(Piece {
                part: self.part(v, across),
                at: self.area(
                    moved(scaled(depth, size), off.1 * (1.0 - e)),
                    moved(scaled(sides, size), off.0 * (1.0 - e)),
                ),
                alpha,
            });
        }
    }

    fn genie(&self, t: f32, out: &mut Vec<Piece>) {
        let (far, near) = self.window.0;
        // Its near side reaches the icon first, then all of it follows.
        let reach = ease(t / 0.45);
        let pour = ease((t - 0.2) / 0.8);
        let end = self.middle();
        let along = end - far;
        let depth = |v: f32| (far + v * mix(near - far, along, reach) + pour * along).min(end);
        let sides = |depth: f32| {
            let bend = ease((depth - far) / along) * reach;
            self.sides(bend)
        };
        self.curved(out, |v| {
            let depth = depth(v);
            (depth, sides(depth), fade(t))
        });
    }

    fn suck(&self, t: f32, out: &mut Vec<Piece>) {
        let middle = (self.icon.1.0 + self.icon.1.1) / 2.0;
        self.curved(out, |v| {
            let e = ease(late(t, 1.0 - v, 0.45));
            let depth = mix(self.depth(v, 0.0), self.middle(), e);
            let (from, to) = self.window.1;
            // It closes a little before it gets there.
            let closed = ease(late(t, 1.0 - v, 0.45) * 1.25);
            (
                depth,
                (mix(from, middle, closed), mix(to, middle, closed)),
                1.0,
            )
        });
    }

    fn blinds(&self, t: f32, out: &mut Vec<Piece>) {
        let shut = ease(t / 0.5);
        for slat in 0..SLATS {
            let v = (slat as f32 / SLATS as f32, (slat + 1) as f32 / SLATS as f32);
            let go = late((t - 0.3) / 0.7, 1.0 - v.1, 0.4);
            let e = ease(go);
            let depth = (self.depth(v.0, e), self.depth(v.1, e));
            out.push(Piece {
                part: self.part(v, (0.0, 1.0)),
                at: self.area(scaled(depth, 1.0 - 0.8 * shut), self.sides(e)),
                alpha: fade(go),
            });
        }
    }

    /// Makes `at` narrower across the way, around its middle.
    fn narrow(&self, at: &mut Area, by: f32) {
        let (from, long) = if self.lies {
            (&mut at.x, &mut at.w)
        } else {
            (&mut at.y, &mut at.h)
        };
        *from += *long * (1.0 - by) / 2.0;
        *long *= by;
    }
}

fn mix(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Slow, fast, slow; still outside 0 to 1.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `t` for what starts later the larger `after` (0 to 1) is, by up to `by`
/// of the whole; everything ends with it.
fn late(t: f32, after: f32, by: f32) -> f32 {
    ((t - after * by) / (1.0 - by)).clamp(0.0, 1.0)
}

/// Solid until it is nearly there: the icon is what is seen in the end.
fn fade(t: f32) -> f32 {
    1.0 - ease((t - 0.8) / 0.2)
}

fn moved((from, to): (f32, f32), by: f32) -> (f32, f32) {
    (from + by, to + by)
}

/// Made `by` as long around its middle.
fn scaled((from, to): (f32, f32), by: f32) -> (f32, f32) {
    let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0 * by);
    (middle - half, middle + half)
}

/// Any number from 0 to 1, the same for the same `n`.
fn noise(n: usize) -> f32 {
    ((n as f32 + 1.0) * 12.9898).sin().abs() * 43.7585 % 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [WindowEffect; 10] = [
        WindowEffect::Genie,
        WindowEffect::Suck,
        WindowEffect::Scale,
        WindowEffect::Wave,
        WindowEffect::Tornado,
        WindowEffect::Tiles,
        WindowEffect::Shatter,
        WindowEffect::Blinds,
        WindowEffect::Fold,
        WindowEffect::Beam,
    ];
    const WINDOW: Area = Area {
        x: 300.0,
        y: 200.0,
        w: 900.0,
        h: 600.0,
    };

    /// A dock's edge and an icon there.
    fn icons() -> [(Edge, Area); 4] {
        let icon = |x, y| Area {
            x,
            y,
            w: 48.0,
            h: 48.0,
        };
        [
            (Edge::Bottom, icon(900.0, 1020.0)),
            (Edge::Top, icon(900.0, 10.0)),
            (Edge::Left, icon(10.0, 500.0)),
            (Edge::Right, icon(1860.0, 500.0)),
        ]
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.1
    }

    #[test]
    fn every_effect_starts_as_the_whole_window() {
        for effect in ALL {
            for (edge, icon) in icons() {
                let moment = effect.at(0.0, WINDOW, icon, edge);
                assert_eq!(moment.line, None);
                let mut covered = 0.0;
                for piece in &moment.pieces {
                    let (part, at) = (piece.part, piece.at);
                    let place = format!("{effect:?} {edge:?} {piece:?}");
                    assert!(near(at.x, WINDOW.x + part.x * WINDOW.w), "{place}");
                    assert!(near(at.y, WINDOW.y + part.y * WINDOW.h), "{place}");
                    assert!(near(at.w, part.w * WINDOW.w), "{place}");
                    assert!(near(at.h, part.h * WINDOW.h), "{place}");
                    assert_eq!(piece.alpha, 1.0, "{place}");
                    covered += part.w * part.h;
                }
                assert!((covered - 1.0).abs() < 0.001, "{effect:?} {covered}");
            }
        }
    }

    #[test]
    fn every_effect_ends_in_the_icon() {
        for effect in ALL {
            for (edge, icon) in icons() {
                let moment = effect.at(1.0, WINDOW, icon, edge);
                assert_eq!(moment.line, None);
                for piece in moment.pieces {
                    let at = piece.at;
                    let inside = at.x >= icon.x - 0.1
                        && at.y >= icon.y - 0.1
                        && at.x + at.w <= icon.x + icon.w + 0.1
                        && at.y + at.h <= icon.y + icon.h + 0.1;
                    let seen = piece.alpha > 0.0 && at.w > 0.1 && at.h > 0.1;
                    assert!(inside || !seen, "{effect:?} {edge:?} {piece:?}");
                }
            }
        }
    }

    #[test]
    fn a_window_is_never_in_too_many_pieces_or_inside_out() {
        for effect in ALL {
            for (edge, icon) in icons() {
                for step in 0..=60 {
                    let moment = effect.at(step as f32 / 60.0, WINDOW, icon, edge);
                    assert!(moment.pieces.len() <= MOST_PIECES);
                    for piece in moment.pieces {
                        let at = piece.at;
                        let sound = [at.x, at.y, at.w, at.h].iter().all(|n| n.is_finite());
                        assert!(sound && at.w >= 0.0 && at.h >= 0.0, "{effect:?} {piece:?}");
                        assert!((0.0..=1.0).contains(&piece.alpha), "{effect:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_genie_leaves_no_gap_and_goes_near_side_first() {
        let (edge, icon) = icons()[0];
        let moment = WindowEffect::Genie.at(0.4, WINDOW, icon, edge);
        for two in moment.pieces.windows(2) {
            assert!(near(two[0].at.y + two[0].at.h, two[1].at.y));
        }
        let (far, last) = (moment.pieces[0].at, moment.pieces[STRIPS - 1].at);
        assert!(far.w > last.w * 4.0, "{far:?} {last:?}");
    }

    /// The largest step at the side of a window as large as a screen, on its
    /// way into a small icon.
    fn largest_step(effect: WindowEffect) -> f32 {
        let (edge, icon) = icons()[0];
        let screen = Area {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 984.0,
        };
        let mut largest: f32 = 0.0;
        for t in 1..40 {
            let mut pieces = effect.at(t as f32 / 40.0, screen, icon, edge).pieces;
            pieces.retain(|piece| piece.at.h >= 0.5);
            for two in pieces.windows(2) {
                largest = largest.max((two[1].at.x - two[0].at.x).abs());
            }
        }
        largest
    }

    #[test]
    fn a_curve_goes_in_small_steps() {
        for effect in [WindowEffect::Genie, WindowEffect::Suck] {
            let step = largest_step(effect);
            assert!(step < 8.0, "{effect:?} {step}");
        }
    }

    #[test]
    fn a_window_beside_its_icon_still_gets_there() {
        // As far down as the dock itself.
        let (edge, icon) = icons()[0];
        let low = Area {
            y: 1000.0,
            ..WINDOW
        };
        let moment = WindowEffect::Genie.at(0.5, low, icon, edge);
        assert_eq!(moment.pieces.len(), 1);
    }

    #[test]
    fn an_effect_is_read_by_its_name() {
        assert_eq!(WindowEffect::parse("genie"), Some(WindowEffect::default()));
        assert_eq!(WindowEffect::parse("none"), Some(WindowEffect::None));
        assert_eq!(WindowEffect::parse("Genie"), None);
    }
}
