//! The other ways an `arc` shows its value (docs/specs/elements.md §4.4,
//! FEAT-0116): stacked bars, a bullet chart, a needle over a half circle, a
//! tank that fills, and a waffle of fifty cells. What does not change with
//! the value (the unlit cells, the bands, the marks, the tank) is drawn
//! once with the static layer; what is lit is drawn over it.

use tiny_skia::{Color, FillRule, LineCap, PathBuilder, Pixmap, Stroke, Transform};

use super::{ArcMeter, Px, push_arc, rounded_rect, solid};
use crate::theme::{Theme, Token, own_colour};

/// How an `arc` shows its value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gauge {
    /// The ring.
    #[default]
    Ring,
    /// Ten bars one over the other, lit from the bottom.
    Bars,
    /// A bar along bands of normal, warn and crit.
    Bullet,
    /// A needle over a half circle.
    Needle,
    /// A tank that fills from the bottom.
    Tank,
    /// Fifty cells, two percent each.
    Waffle,
}

const BARS: usize = 10;
/// Columns and rows.
const WAFFLE: (usize, usize) = (10, 5);

/// `color`, `part` as strong.
fn faint(mut color: Color, part: f32) -> Color {
    color.set_alpha(color.alpha() * part);
    color
}

/// The colour of `level` of the range: the meter's own, or warn's or crit's
/// past their thresholds.
fn tone(arc: &ArcMeter, theme: &Theme, level: f32) -> Color {
    of(arc, theme, arc.thresholds.token(level, arc.color))
}

/// `token`'s colour, the user's own in place of the meter's.
fn of(arc: &ArcMeter, theme: &Theme, token: Token) -> Color {
    match arc.own {
        Some(own) if token == arc.color => own_colour(own),
        _ => theme.color(token),
    }
}

fn fill(pixmap: &mut Pixmap, color: Color, (x, y, w, h): (f32, f32, f32, f32), radius: f32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(path) = rounded_rect(x, y, w, h, radius) {
        let paint = solid(color);
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn line(pixmap: &mut Pixmap, color: Color, width: f32, from: (f32, f32), to: (f32, f32)) {
    let mut path = PathBuilder::new();
    path.move_to(from.0, from.1);
    path.line_to(to.0, to.1);
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    if let Some(path) = path.finish() {
        pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
    }
}

/// The bars from the bottom up: each one's place and the level it stands for.
fn bars(rect: Px, scale: f32) -> impl Iterator<Item = ((f32, f32, f32, f32), f32)> {
    let gap = (2.0 * scale).min(rect.h / 30.0);
    let high = (rect.h - gap * (BARS - 1) as f32) / BARS as f32;
    let wide = (rect.w * 0.62).min(56.0 * scale);
    let x = rect.x + (rect.w - wide) / 2.0;
    (0..BARS).map(move |i| {
        let y = rect.y + rect.h - high - (high + gap) * i as f32;
        ((x, y, wide, high), (i as f32 + 0.5) / BARS as f32)
    })
}

/// The cells from the bottom left, a row at a time.
fn cells(rect: Px, scale: f32) -> impl Iterator<Item = ((f32, f32, f32, f32), f32)> {
    let (columns, rows) = WAFFLE;
    let gap = 2.0 * scale;
    let side = ((rect.w - gap * (columns - 1) as f32) / columns as f32)
        .min((rect.h - gap * (rows - 1) as f32) / rows as f32)
        .max(1.0);
    let (wide, high) = (
        side * columns as f32 + gap * (columns - 1) as f32,
        side * rows as f32 + gap * (rows - 1) as f32,
    );
    let (left, bottom) = (
        rect.x + (rect.w - wide) / 2.0,
        rect.y + (rect.h + high) / 2.0,
    );
    let all = columns * rows;
    (0..all).map(move |i| {
        let (column, row) = (i % columns, i / columns);
        let x = left + (side + gap) * column as f32;
        let y = bottom - side - (side + gap) * row as f32;
        ((x, y, side, side), (i as f32 + 0.5) / all as f32)
    })
}

/// The bullet's band: x, y, width, height.
fn band(rect: Px, scale: f32) -> (f32, f32, f32, f32) {
    let high = (rect.h * 0.5).min(16.0 * scale);
    (rect.x, rect.y + (rect.h - high) / 2.0, rect.w, high)
}

/// The needle's pivot and the radius of its half circle.
fn half_circle(arc: &ArcMeter, rect: Px, scale: f32) -> ((f32, f32), f32) {
    let marks = if arc.marks { 7.0 * scale } else { 0.0 };
    let thick = arc.thickness * scale;
    let hub = 4.0 * scale;
    let r = (rect.w / 2.0 - marks - thick / 2.0).min(rect.h - hub - marks - thick / 2.0);
    let cy = rect.y + (rect.h + r + marks + thick / 2.0 - hub) / 2.0;
    ((rect.x + rect.w / 2.0, cy), r.max(1.0))
}

/// The tank: x, y, width, height.
fn tank(rect: Px, scale: f32) -> (f32, f32, f32, f32) {
    let wide = (rect.w * 0.5).min(48.0 * scale);
    (rect.x + (rect.w - wide) / 2.0, rect.y, wide, rect.h)
}

/// The parts of the range between the thresholds, each with a level in it.
fn ranges(arc: &ArcMeter) -> Vec<(f32, f32)> {
    let mut stops = vec![0.0];
    let at = [arc.thresholds.warn_at, arc.thresholds.crit_at];
    let mut at: Vec<f32> = at.into_iter().flatten().collect();
    at.sort_by(f32::total_cmp);
    stops.extend(at.into_iter().filter(|at| *at > 0.0 && *at < 1.0));
    stops.push(1.0);
    stops.windows(2).map(|two| (two[0], two[1])).collect()
}

/// What stays whatever the value is.
pub(super) fn track(arc: &ArcMeter, rect: Px, theme: &Theme, scale: f32, pixmap: &mut Pixmap) {
    let unlit = theme.color(Token::PanelLine);
    let mark = theme.color(Token::TextDim);
    match arc.style {
        Gauge::Ring => {}
        Gauge::Bars => {
            for (place, _) in bars(rect, scale) {
                fill(pixmap, unlit, place, 1.5 * scale);
            }
        }
        Gauge::Waffle => {
            for (place, _) in cells(rect, scale) {
                fill(pixmap, unlit, place, 1.5 * scale);
            }
        }
        Gauge::Bullet => {
            let (x, y, w, h) = band(rect, scale);
            for (from, to) in ranges(arc) {
                let color = faint(tone(arc, theme, (from + to) / 2.0), 0.22);
                fill(pixmap, color, (x + w * from, y, w * (to - from), h), 0.0);
            }
            if arc.marks {
                for i in 0..=4 {
                    let at = x + w * i as f32 / 4.0;
                    let at = at.clamp(x + scale / 2.0, x + w - scale / 2.0);
                    let long = if i % 2 == 0 { 5.0 } else { 3.0 } * scale;
                    let top = y + h + 2.0 * scale;
                    line(pixmap, mark, scale, (at, top), (at, top + long));
                }
            }
        }
        Gauge::Needle => {
            let ((cx, cy), r) = half_circle(arc, rect, scale);
            let stroke = Stroke {
                width: arc.thickness * scale,
                line_cap: LineCap::Butt,
                ..Stroke::default()
            };
            for (from, to) in ranges(arc) {
                let mut path = PathBuilder::new();
                push_arc(
                    &mut path,
                    cx,
                    cy,
                    r,
                    180.0 + 180.0 * from,
                    180.0 + 180.0 * to,
                );
                let color = faint(tone(arc, theme, (from + to) / 2.0), 0.45);
                if let Some(path) = path.finish() {
                    pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
                }
            }
            if arc.marks {
                let inner = r + arc.thickness * scale / 2.0 + 2.0 * scale;
                for i in 0..=10 {
                    let angle = (180.0 + 18.0 * i as f32).to_radians();
                    let long = if i % 5 == 0 { 5.0 } else { 2.5 } * scale;
                    let (dx, dy) = (angle.cos(), angle.sin());
                    let from = (cx + dx * inner, cy + dy * inner);
                    let to = (cx + dx * (inner + long), cy + dy * (inner + long));
                    line(pixmap, mark, scale, from, to);
                }
            }
        }
        Gauge::Tank => {
            let (x, y, w, h) = tank(rect, scale);
            fill(pixmap, faint(unlit, 0.6), (x, y, w, h), 6.0 * scale);
            // Marks at each quarter, inside its left edge.
            for i in 1..4 {
                let at = y + h * i as f32 / 4.0;
                line(
                    pixmap,
                    mark,
                    scale,
                    (x + 3.0 * scale, at),
                    (x + 8.0 * scale, at),
                );
            }
        }
    }
}

/// What is lit at `part` of the range, in `token`'s colour.
pub(super) fn lit(
    arc: &ArcMeter,
    (part, token): (f32, Token),
    rect: Px,
    theme: &Theme,
    scale: f32,
    pixmap: &mut Pixmap,
) {
    let part = part.clamp(0.0, 1.0);
    let color = of(arc, theme, token);
    match arc.style {
        Gauge::Ring => {}
        Gauge::Bars => {
            let on = (part * BARS as f32).round() as usize;
            for (place, level) in bars(rect, scale).take(on) {
                fill(pixmap, tone(arc, theme, level), place, 1.5 * scale);
            }
        }
        Gauge::Waffle => {
            let on = (part * (WAFFLE.0 * WAFFLE.1) as f32).round() as usize;
            for (place, level) in cells(rect, scale).take(on) {
                fill(pixmap, tone(arc, theme, level), place, 1.5 * scale);
            }
        }
        Gauge::Bullet => {
            let (x, y, w, h) = band(rect, scale);
            let high = (h * 0.42).max(2.0 * scale);
            fill(
                pixmap,
                color,
                (x, y + (h - high) / 2.0, w * part, high),
                0.0,
            );
            // Where it has got to, across the whole band.
            let at = (x + w * part).clamp(x + scale, x + w - scale);
            let text = theme.color(Token::Text);
            line(
                pixmap,
                text,
                2.0 * scale,
                (at, y + scale),
                (at, y + h - scale),
            );
        }
        Gauge::Needle => {
            let ((cx, cy), r) = half_circle(arc, rect, scale);
            let angle = (180.0 + 180.0 * part).to_radians();
            let reach = r + arc.thickness * scale / 2.0;
            let to = (cx + angle.cos() * reach, cy + angle.sin() * reach);
            line(pixmap, color, 2.5 * scale, (cx, cy), to);
            let hub = 3.5 * scale;
            let text = theme.color(Token::Text);
            fill(
                pixmap,
                text,
                (cx - hub, cy - hub, hub * 2.0, hub * 2.0),
                hub,
            );
        }
        Gauge::Tank => {
            let (x, y, w, h) = tank(rect, scale);
            let inset = 2.0 * scale;
            let (x, w, bottom) = (x + inset, w - inset * 2.0, y + h - inset);
            let high = (h - inset * 2.0) * part;
            fill(
                pixmap,
                faint(color, 0.8),
                (x, bottom - high, w, high),
                4.0 * scale,
            );
            if high > 2.0 * scale {
                // The surface, brighter.
                let top = bottom - high + scale;
                line(
                    pixmap,
                    color,
                    2.0 * scale,
                    (x + 3.0 * scale, top),
                    (x + w - 3.0 * scale, top),
                );
            }
        }
    }
}
