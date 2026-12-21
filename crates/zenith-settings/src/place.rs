//! Where a widget lands when the Desktop page drags it: the same clamps the
//! host applies (docs/specs/settings-app.md §4.2), so the drawing doesn't
//! jump when the host's answer comes back. Physical pixels throughout.

use zenith_core::ipc::Monitor;
use zenith_core::snap::{self, Rect, SnapSettings};

/// Which edges a drag holds; none is a move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

impl Edges {
    pub fn is_move(self) -> bool {
        !(self.left || self.top || self.right || self.bottom)
    }
}

/// The monitor `r` is mostly on, else the nearest one.
pub fn monitor_of(r: Rect, monitors: &[Monitor]) -> Option<Monitor> {
    let overlap = |m: &Monitor| {
        let w = (r.right.min(m.work.right) - r.left.max(m.work.left)).max(0);
        let h = (r.bottom.min(m.work.bottom) - r.top.max(m.work.top)).max(0);
        i64::from(w) * i64::from(h)
    };
    let centre = |a: i32, b: i32| (i64::from(a) + i64::from(b)) / 2;
    let distance = |m: &Monitor| {
        let dx = centre(r.left, r.right) - centre(m.work.left, m.work.right);
        let dy = centre(r.top, r.bottom) - centre(m.work.top, m.work.bottom);
        dx * dx + dy * dy
    };
    match monitors.iter().max_by_key(|m| overlap(m)) {
        Some(m) if overlap(m) > 0 => Some(*m),
        _ => monitors.iter().min_by_key(|m| distance(m)).copied(),
    }
}

fn scale(m: Monitor) -> f32 {
    m.dpi as f32 / 96.0
}

/// `start` dragged by `(dx, dy)` holding `edges`, for a widget whose
/// minimum is `min` DIPs. A move keeps its size in DIPs, so it grows or
/// shrinks in pixels on a monitor of another scale; a resize stays on its
/// monitor and stops at the minimum and the work area's edge.
pub fn dragged(
    start: Rect,
    edges: Edges,
    (dx, dy): (i32, i32),
    min: (f32, f32),
    monitors: &[Monitor],
) -> Rect {
    let Some(from) = monitor_of(start, monitors) else {
        return start;
    };
    if edges.is_move() {
        let moved = Rect {
            left: start.left + dx,
            top: start.top + dy,
            right: start.right + dx,
            bottom: start.bottom + dy,
        };
        let to = monitor_of(moved, monitors).unwrap_or(from);
        let ratio = scale(to) / scale(from);
        let w = ((start.width() as f32 * ratio).round() as i32).max(px(min.0, to));
        let h = ((start.height() as f32 * ratio).round() as i32).max(px(min.1, to));
        let work = to.work;
        let w = w.min(work.width().max(1));
        let h = h.min(work.height().max(1));
        let left = moved.left.clamp(work.left, (work.right - w).max(work.left));
        let top = moved.top.clamp(work.top, (work.bottom - h).max(work.top));
        return Rect {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
    }
    let work = from.work;
    let (min_w, min_h) = (px(min.0, from), px(min.1, from));
    let mut r = start;
    if edges.left {
        r.left = (start.left + dx).min(r.right - min_w).max(work.left);
    }
    if edges.right {
        r.right = (start.right + dx).max(r.left + min_w).min(work.right);
    }
    if edges.top {
        r.top = (start.top + dy).min(r.bottom - min_h).max(work.top);
    }
    if edges.bottom {
        r.bottom = (start.bottom + dy).max(r.top + min_h).min(work.bottom);
    }
    r
}

/// Where a widget moved to `moving` lands with the `[snap]` rules, as a
/// drag on the desktop would leave it (DESIGN §5.3): the same function, on
/// the work area of the monitor it is mostly on, at that monitor's scale.
/// `others` are the other widgets shown.
pub fn snapped(
    moving: Rect,
    others: &[Rect],
    monitors: &[Monitor],
    settings: &SnapSettings,
) -> Rect {
    let Some(m) = monitor_of(moving, monitors) else {
        return moving;
    };
    snap::snap(moving, m.work, others, settings, f64::from(m.dpi) / 96.0)
}

/// `dips` at `m`'s scale, rounded up so the minimum is never undercut.
fn px(dips: f32, m: Monitor) -> i32 {
    (dips * scale(m)).ceil() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A 150 % monitor and a 100 % one to its left.
    fn monitors() -> Vec<Monitor> {
        vec![
            Monitor {
                work: rect(0, 0, 2560, 1400),
                dpi: 144,
            },
            Monitor {
                work: rect(-1920, 0, 0, 1040),
                dpi: 96,
            },
        ]
    }

    #[test]
    fn a_move_snaps_beside_another_widget_and_freeform_leaves_it() {
        let other = rect(600, 300, 900, 432);
        // 10 px short of the 12 px gap (8 DIPs at 150 %), inside the 15 px
        // threshold.
        let moving = rect(170, 300, 578, 432);
        let settings = SnapSettings::default();
        let r = snapped(moving, &[other], &monitors(), &settings);
        assert_eq!((r.right, r.width(), r.height()), (588, 408, 132));
        let free = SnapSettings {
            grid: false,
            edges: false,
            widgets: false,
            ..settings
        };
        assert_eq!(snapped(moving, &[other], &monitors(), &free), moving);
        // On no monitor at all, it stays where it is.
        assert_eq!(snapped(moving, &[other], &[], &settings), moving);
    }

    #[test]
    fn a_move_to_a_monitor_of_another_scale_keeps_the_size_in_dips() {
        // 272 × 88 DIPs at 150 %.
        let start = rect(100, 100, 508, 232);
        let r = dragged(
            start,
            Edges::default(),
            (-1000, 0),
            (170.0, 84.0),
            &monitors(),
        );
        assert_eq!(r, rect(-900, 100, -628, 188));
        // Back again: the same pixels as before.
        let back = dragged(r, Edges::default(), (1000, 0), (170.0, 84.0), &monitors());
        assert_eq!(back, start);
    }

    #[test]
    fn a_move_stops_at_the_work_area() {
        let start = rect(100, 100, 508, 232);
        let r = dragged(
            start,
            Edges::default(),
            (5000, 5000),
            (170.0, 84.0),
            &monitors(),
        );
        assert_eq!(r, rect(2152, 1268, 2560, 1400));
    }

    #[test]
    fn a_resize_moves_only_the_edges_held_and_stops_at_the_minimum_and_the_edge() {
        let start = rect(100, 100, 508, 232);
        let corner = Edges {
            right: true,
            bottom: true,
            ..Edges::default()
        };
        assert_eq!(
            dragged(start, corner, (40, -20), (170.0, 70.0), &monitors()),
            rect(100, 100, 548, 212)
        );
        // 84 DIPs is 126 pixels at 150 %: 122 stops there.
        assert_eq!(
            dragged(start, corner, (40, -10), (170.0, 84.0), &monitors()),
            rect(100, 100, 548, 226)
        );
        // Smaller than 170 × 84 DIPs is 255 × 126 pixels at 150 %.
        assert_eq!(
            dragged(start, corner, (-400, -400), (170.0, 84.0), &monitors()),
            rect(100, 100, 355, 226)
        );
        let left = Edges {
            left: true,
            ..Edges::default()
        };
        assert_eq!(
            dragged(start, left, (-500, 0), (170.0, 84.0), &monitors()),
            rect(0, 100, 508, 232)
        );
        assert_eq!(
            dragged(start, left, (300, 0), (170.0, 84.0), &monitors()),
            rect(253, 100, 508, 232)
        );
    }

    #[test]
    fn a_widget_off_every_monitor_belongs_to_the_nearest() {
        let m = monitor_of(rect(-3000, 10, -2900, 50), &monitors()).expect("a monitor");
        assert_eq!(m.dpi, 96);
        assert!(monitor_of(rect(0, 0, 1, 1), &[]).is_none());
    }
}
