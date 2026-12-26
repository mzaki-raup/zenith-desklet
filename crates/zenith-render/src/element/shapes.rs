//! The elements drawn as shapes of their own: `chart` and `anim`
//! (docs/specs/elements.md §4.16, §4.17).

use tiny_skia::{FillRule, LineCap, Mask, PathBuilder, Pixmap, Rect, Stroke, Transform};
use zenith_core::value::{Key, Value};

use super::{Direction, Ease, Frame, Px, push_arc, rounded_rect, solid};
use crate::theme::Token;

/// What a chart's parts are drawn as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChartStyle {
    Pie,
    #[default]
    Donut,
    /// One bar, stacked.
    Bar,
}

/// One part of a [`Chart`]: the key whose value is its amount.
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub bind: Key,
    pub color: Token,
}

/// Parts of a whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub slices: Vec<Slice>,
    pub style: ChartStyle,
    /// A donut's ring in DIPs.
    pub thickness: f32,
    /// Where a pie or donut starts: degrees, clockwise from three o'clock.
    pub start_angle: f32,
    /// The way a bar is stacked.
    pub direction: Direction,
    /// A bar's corner radius in DIPs; `None` is a pill.
    pub radius: Option<f32>,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            slices: Vec::new(),
            style: ChartStyle::Donut,
            thickness: 10.0,
            start_angle: -90.0,
            direction: Direction::Right,
            radius: None,
        }
    }
}

/// What a share is counted in: a chart is drawn again when one moves by
/// this much.
pub(super) const SHARE_STEPS: f32 = 1000.0;

impl Chart {
    /// Each slice's share of the whole, in thousandths; `None` when every
    /// slice counts as nothing.
    pub(super) fn shares(&self, frame: &Frame<'_>) -> Option<Vec<u16>> {
        let amounts: Vec<f64> = self
            .slices
            .iter()
            .map(|slice| match (frame.values)(&slice.bind) {
                Some(Value::Number(n)) if n.is_finite() && n > 0.0 => n,
                Some(Value::Percent(p)) if p.is_finite() && p > 0.0 => f64::from(p),
                _ => 0.0,
            })
            .collect();
        let sum: f64 = amounts.iter().sum();
        (sum > 0.0 && sum.is_finite()).then(|| {
            amounts
                .iter()
                .map(|amount| (amount / sum * f64::from(SHARE_STEPS)).round() as u16)
                .collect()
        })
    }

    /// The circle a pie or donut is drawn in: its centre and radius.
    fn circle(rect: Px) -> (f32, f32, f32) {
        (
            rect.x + rect.w / 2.0,
            rect.y + rect.h / 2.0,
            rect.w.min(rect.h) / 2.0,
        )
    }

    /// The part of the shape from `from` to `to` of the whole (0–1), in
    /// `color`. The whole shape is the track.
    fn paint_part(
        &self,
        (from, to): (f32, f32),
        rect: Px,
        scale: f32,
        color: tiny_skia::Color,
        pixmap: &mut Pixmap,
    ) {
        if to <= from {
            return;
        }
        let (cx, cy, r) = Self::circle(rect);
        let angle = |part: f32| self.start_angle + 360.0 * part;
        match self.style {
            ChartStyle::Pie => {
                let path = if to - from >= 1.0 {
                    PathBuilder::from_circle(cx, cy, r)
                } else {
                    let mut wedge = PathBuilder::new();
                    push_arc(&mut wedge, cx, cy, r, angle(from), angle(to));
                    wedge.line_to(cx, cy);
                    wedge.close();
                    wedge.finish()
                };
                if let Some(path) = path.filter(|_| r > 0.0) {
                    pixmap.fill_path(
                        &path,
                        &solid(color),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
            ChartStyle::Donut => {
                let thickness = (self.thickness * scale).min(r);
                let middle = r - thickness / 2.0;
                if middle <= 0.0 || thickness <= 0.0 {
                    return;
                }
                let mut ring = PathBuilder::new();
                push_arc(&mut ring, cx, cy, middle, angle(from), angle(to));
                let stroke = Stroke {
                    width: thickness,
                    line_cap: LineCap::Butt,
                    ..Stroke::default()
                };
                if let Some(path) = ring.finish() {
                    pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
                }
            }
            ChartStyle::Bar => {
                let part = match self.direction {
                    Direction::Right => Rect::from_xywh(
                        rect.x + rect.w * from,
                        rect.y,
                        rect.w * (to - from),
                        rect.h,
                    ),
                    Direction::Left => Rect::from_xywh(
                        rect.x + rect.w * (1.0 - to),
                        rect.y,
                        rect.w * (to - from),
                        rect.h,
                    ),
                    Direction::Down => Rect::from_xywh(
                        rect.x,
                        rect.y + rect.h * from,
                        rect.w,
                        rect.h * (to - from),
                    ),
                    Direction::Up => Rect::from_xywh(
                        rect.x,
                        rect.y + rect.h * (1.0 - to),
                        rect.w,
                        rect.h * (to - from),
                    ),
                };
                // Every part is cut to the bar's own rounded shape.
                let radius = self
                    .radius
                    .map_or(f32::MAX, |r| r * scale)
                    .min(rect.w / 2.0)
                    .min(rect.h / 2.0);
                let shape = rounded_rect(rect.x, rect.y, rect.w, rect.h, radius);
                let mask = shape.and_then(|shape| {
                    let mut mask = Mask::new(pixmap.width(), pixmap.height())?;
                    mask.fill_path(&shape, FillRule::Winding, true, Transform::identity());
                    Some(mask)
                });
                if let (Some(part), Some(mask)) = (part, mask) {
                    pixmap.fill_rect(part, &solid(color), Transform::identity(), Some(&mask));
                }
            }
        }
    }

    /// The whole shape in `color`: the static layer's part.
    pub(super) fn paint_track(
        &self,
        rect: Px,
        scale: f32,
        color: tiny_skia::Color,
        pixmap: &mut Pixmap,
    ) {
        self.paint_part((0.0, 1.0), rect, scale, color, pixmap);
    }

    /// The slices, one after another, each as wide as its share.
    pub(super) fn paint_slices(
        &self,
        shares: &[u16],
        rect: Px,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let mut from = 0.0;
        for (slice, share) in self.slices.iter().zip(shares) {
            // The last ends where the whole does, whatever the rounding.
            let to = (from + f32::from(*share) / SHARE_STEPS).min(1.0);
            let color = frame.theme.color(slice.color);
            self.paint_part((from, to), rect, frame.scale, color, pixmap);
            from = to;
        }
    }
}

/// What an [`Anim`] draws while it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// A ring growing from the centre and fading.
    Pulse,
    /// A band crossing from left to right.
    Sweep,
    /// A line crossing from top to bottom.
    Scanline,
    /// A quarter arc making one turn.
    Rotate,
}

/// A short effect that plays once and stops.
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    /// The key whose change plays it.
    pub bind: Option<Key>,
    pub effect: Effect,
    /// Also play once when the widget first draws.
    pub appear: bool,
    pub ms: u32,
    pub ease: Ease,
    /// The line's or ring's thickness in DIPs.
    pub thickness: f32,
    pub color: Token,
}

impl Anim {
    /// The shortest and the longest an effect may play, in milliseconds.
    pub const MS: std::ops::RangeInclusive<u32> = 50..=5000;

    pub fn new(effect: Effect) -> Self {
        Self {
            bind: None,
            effect,
            appear: false,
            ms: 600,
            ease: Ease::OutCubic,
            thickness: 2.0,
            color: Token::Accent,
        }
    }

    /// The effect `t` of the way through (0–1).
    pub(super) fn paint(&self, t: f32, rect: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        let along = self.ease.at(t);
        let thickness = (self.thickness * frame.scale).max(1.0);
        let mut color = frame.theme.color(self.color);
        // In at the start and out at the end; a pulse only fades out.
        let fade = match self.effect {
            Effect::Pulse => 1.0 - t,
            _ => (4.0 * t * (1.0 - t)).min(1.0),
        };
        color.set_alpha(color.alpha() * fade.clamp(0.0, 1.0));
        let paint = solid(color);
        let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let reach = rect.w.min(rect.h) / 2.0 - thickness / 2.0;
        let stroke = Stroke {
            width: thickness,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        // Only what lies inside the element is touched.
        let inside = |x: f32, y: f32, w: f32, h: f32| {
            let (left, top) = (x.max(rect.x), y.max(rect.y));
            let (right, bottom) = ((x + w).min(rect.x + rect.w), (y + h).min(rect.y + rect.h));
            Rect::from_ltrb(left, top, right, bottom)
        };
        match self.effect {
            Effect::Pulse => {
                let path = PathBuilder::from_circle(cx, cy, reach * along);
                if let Some(path) = path.filter(|_| reach * along > 0.0) {
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
            Effect::Rotate => {
                if reach <= 0.0 {
                    return;
                }
                let from = -90.0 + 360.0 * along;
                let mut arc = PathBuilder::new();
                push_arc(&mut arc, cx, cy, reach, from, from + 90.0);
                let stroke = Stroke {
                    line_cap: LineCap::Butt,
                    ..stroke
                };
                if let Some(path) = arc.finish() {
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
            Effect::Sweep => {
                let band = rect.w * 0.2;
                let x = rect.x - band + (rect.w + band) * along;
                let mut soft = color;
                soft.set_alpha(color.alpha() * 0.35);
                if let Some(band) = inside(x, rect.y, band, rect.h) {
                    pixmap.fill_rect(band, &solid(soft), Transform::identity(), None);
                }
            }
            Effect::Scanline => {
                let y = rect.y + (rect.h - thickness) * along;
                if let Some(line) = inside(rect.x, y, rect.w, thickness) {
                    pixmap.fill_rect(line, &paint, Transform::identity(), None);
                }
            }
        }
    }
}

/// Four corner marks around the element's area.
#[derive(Clone, Debug, PartialEq)]
pub struct Brackets {
    /// Each arm's length in DIPs.
    pub length: f32,
    /// The line's thickness in DIPs.
    pub thickness: f32,
    /// DIPs from the area's edge.
    pub inset: f32,
    pub color: Token,
}

impl Default for Brackets {
    fn default() -> Self {
        Self {
            length: 10.0,
            thickness: 1.5,
            inset: 6.0,
            color: Token::Accent,
        }
    }
}

impl Brackets {
    /// The marks with their arms `grown` of the way out (0–1).
    pub(super) fn paint(&self, grown: f32, rect: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        let inset = (self.inset * frame.scale).round();
        let (w, h) = (rect.w - 2.0 * inset, rect.h - 2.0 * inset);
        let thick = (self.thickness * frame.scale).round().max(1.0);
        let arm = ((self.length * frame.scale).min(w / 2.0).min(h / 2.0) * grown).round();
        if arm < thick || w <= 0.0 || h <= 0.0 {
            return;
        }
        let (left, top) = ((rect.x + inset).round(), (rect.y + inset).round());
        let (right, bottom) = (left + w.round(), top + h.round());
        let paint = solid(frame.theme.color(self.color));
        // At each corner, one arm along the top or bottom edge and one
        // along the side.
        for (x, across) in [(left, 1.0), (right, -1.0)] {
            for (y, down) in [(top, 1.0), (bottom, -1.0)] {
                let (x0, y0) = (x.min(x + across * arm), y.min(y + down * arm));
                let flat = Rect::from_xywh(x0, y.min(y + down * thick), arm, thick);
                let tall = Rect::from_xywh(x.min(x + across * thick), y0, thick, arm);
                for part in [flat, tall].into_iter().flatten() {
                    pixmap.fill_rect(part, &paint, Transform::identity(), None);
                }
            }
        }
    }
}
