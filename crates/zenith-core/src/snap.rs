//! Where a dragged widget lands: the grid, the edges of the monitor's work
//! area and other widgets' edges, each on or off, with gaps (DESIGN §5.3).
//!
//! Rectangles are in physical pixels, as Windows hands them over during a
//! drag; the settings are in DIPs and scaled by the monitor's DPI.

/// A rectangle in physical pixels; `right` and `bottom` are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// The same size, with its top-left corner at (`left`, `top`).
    pub fn moved_to(&self, left: i32, top: i32) -> Rect {
        Rect {
            left,
            top,
            right: left + self.width(),
            bottom: top + self.height(),
        }
    }
}

/// The `[snap]` settings (DESIGN §8.3). Sizes are DIPs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapSettings {
    pub grid: bool,
    pub grid_size: u32,
    pub edges: bool,
    pub edge_gap: u32,
    pub widgets: bool,
    pub widget_gap: u32,
    pub threshold: u32,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            grid: true,
            grid_size: 8,
            edges: true,
            edge_gap: 8,
            widgets: true,
            widget_gap: 8,
            threshold: 10,
        }
    }
}

impl SnapSettings {
    /// Everything off: the widget goes exactly where it is dragged.
    pub fn freeform(&self) -> bool {
        !self.grid && !self.edges && !self.widgets
    }
}

/// Where `moving` lands when dropped at its current place on a monitor whose
/// work area is `work_area`, next to the other widgets `others`, at `scale`
/// (DPI / 96). Edge and widget snaps apply within the threshold and win over
/// the grid; each axis takes its nearest snap on its own.
pub fn snap(
    moving: Rect,
    work_area: Rect,
    others: &[Rect],
    settings: &SnapSettings,
    scale: f64,
) -> Rect {
    if settings.freeform() {
        return moving;
    }
    let px = |dip: u32| (f64::from(dip) * scale).round() as i32;
    let threshold = px(settings.threshold);
    let edge_gap = px(settings.edge_gap);
    let widget_gap = px(settings.widget_gap);
    let (w, h) = (moving.width(), moving.height());

    let mut xs = Vec::with_capacity(2 + 4 * others.len());
    let mut ys = Vec::with_capacity(2 + 4 * others.len());
    if settings.edges {
        xs.extend([work_area.left + edge_gap, work_area.right - edge_gap - w]);
        ys.extend([work_area.top + edge_gap, work_area.bottom - edge_gap - h]);
    }
    if settings.widgets {
        let reach = widget_gap + threshold;
        for o in others {
            // Close enough on the other axis to be neighbours on this one.
            if moving.top < o.bottom + reach && moving.bottom > o.top - reach {
                xs.extend([
                    o.right + widget_gap,
                    o.left - widget_gap - w,
                    o.left,
                    o.right - w,
                ]);
            }
            if moving.left < o.right + reach && moving.right > o.left - reach {
                ys.extend([
                    o.bottom + widget_gap,
                    o.top - widget_gap - h,
                    o.top,
                    o.bottom - h,
                ]);
            }
        }
    }

    let grid = settings.grid.then(|| px(settings.grid_size).max(1));
    let left = axis(moving.left, &xs, threshold, grid, work_area.left);
    let top = axis(moving.top, &ys, threshold, grid, work_area.top);
    moving.moved_to(left, top)
}

/// The nearest candidate within `threshold`, else the nearest grid line
/// counted from `origin`, else `start` unchanged.
fn axis(start: i32, candidates: &[i32], threshold: i32, grid: Option<i32>, origin: i32) -> i32 {
    let nearest = candidates
        .iter()
        .copied()
        .filter(|c| (c - start).abs() <= threshold)
        .min_by_key(|c| (c - start).abs());
    match (nearest, grid) {
        (Some(c), _) => c,
        (None, Some(g)) => origin + ((start - origin) as f64 / f64::from(g)).round() as i32 * g,
        (None, None) => start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };

    fn at(left: i32, top: i32) -> Rect {
        Rect {
            left,
            top,
            right: left + 180,
            bottom: top + 180,
        }
    }

    fn only(f: impl FnOnce(&mut SnapSettings)) -> SnapSettings {
        let mut s = SnapSettings {
            grid: false,
            edges: false,
            widgets: false,
            ..SnapSettings::default()
        };
        f(&mut s);
        s
    }

    #[test]
    fn freeform_leaves_the_widget_where_it_was_dropped() {
        let s = only(|_| {});
        assert!(s.freeform());
        assert_eq!(snap(at(13, 7), WORK, &[at(200, 7)], &s, 1.0), at(13, 7));
    }

    #[test]
    fn the_grid_rounds_to_the_nearest_line_from_the_work_area_origin() {
        let s = only(|s| s.grid = true);
        assert_eq!(snap(at(13, 21), WORK, &[], &s, 1.0), at(16, 24));
        let shifted = Rect {
            left: 5,
            top: 3,
            ..WORK
        };
        assert_eq!(snap(at(13, 21), shifted, &[], &s, 1.0), at(13, 19));
    }

    #[test]
    fn the_grid_scales_with_dpi() {
        let s = only(|s| s.grid = true);
        // 8 DIP at 150 % is 12 px.
        assert_eq!(snap(at(17, 31), WORK, &[], &s, 1.5), at(12, 36));
    }

    #[test]
    fn screen_edges_keep_the_edge_gap() {
        let s = only(|s| s.edges = true);
        assert_eq!(snap(at(12, 3), WORK, &[], &s, 1.0), at(8, 8));
        // Right and bottom: 1920 - 8 - 180, 1032 - 8 - 180.
        assert_eq!(snap(at(1735, 840), WORK, &[], &s, 1.0), at(1732, 844));
    }

    #[test]
    fn an_edge_gap_of_zero_is_flush() {
        let s = only(|s| {
            s.edges = true;
            s.edge_gap = 0;
        });
        assert_eq!(snap(at(6, 1032 - 180 - 4), WORK, &[], &s, 1.0), at(0, 852));
    }

    #[test]
    fn beyond_the_threshold_an_edge_does_not_pull() {
        let s = only(|s| s.edges = true);
        // 8 + 10 = 18 is the furthest that still snaps.
        assert_eq!(snap(at(18, 500), WORK, &[], &s, 1.0), at(8, 500));
        assert_eq!(snap(at(19, 500), WORK, &[], &s, 1.0), at(19, 500));
    }

    #[test]
    fn widgets_sit_side_by_side_with_the_widget_gap() {
        let s = only(|s| s.widgets = true);
        let other = at(400, 300);
        // To its right: 580 + 8. To its left: 400 - 8 - 180.
        assert_eq!(snap(at(592, 300), WORK, &[other], &s, 1.0), at(588, 300));
        assert_eq!(snap(at(215, 300), WORK, &[other], &s, 1.0), at(212, 300));
        // Below and above.
        assert_eq!(snap(at(400, 491), WORK, &[other], &s, 1.0), at(400, 488));
        assert_eq!(snap(at(400, 110), WORK, &[other], &s, 1.0), at(400, 112));
    }

    #[test]
    fn a_widget_gap_of_zero_is_flush() {
        let s = only(|s| {
            s.widgets = true;
            s.widget_gap = 0;
        });
        assert_eq!(
            snap(at(585, 300), WORK, &[at(400, 300)], &s, 1.0),
            at(580, 300)
        );
    }

    #[test]
    fn a_neighbour_above_or_below_lines_up_its_edges() {
        let s = only(|s| s.widgets = true);
        let other = at(400, 300);
        // Dropped below it and a little to the right: lines up on the left.
        assert_eq!(snap(at(406, 489), WORK, &[other], &s, 1.0), at(400, 488));
    }

    #[test]
    fn a_widget_far_away_on_the_other_axis_does_not_pull() {
        let s = only(|s| s.widgets = true);
        // Its right edge is 4 px from our left, but it is 500 px lower.
        assert_eq!(snap(at(584, 0), WORK, &[at(400, 500)], &s, 1.0), at(584, 0));
    }

    #[test]
    fn edges_and_widgets_win_over_the_grid() {
        let s = SnapSettings::default();
        // The grid alone would put it at 16; the edge at 8 is within reach.
        assert_eq!(snap(at(14, 500), WORK, &[], &s, 1.0).left, 8);
        // The widget gap leaves 588, off the grid.
        assert_eq!(
            snap(at(590, 300), WORK, &[at(400, 300)], &s, 1.0),
            at(588, 300)
        );
    }

    #[test]
    fn the_nearest_snap_wins_on_each_axis_on_its_own() {
        let s = only(|s| {
            s.edges = true;
            s.widgets = true;
        });
        // A neighbour's edge at 20 and the work area's edge at 8: 17 is nearer 20.
        let other = Rect {
            left: 20,
            top: 200,
            right: 200,
            bottom: 380,
        };
        assert_eq!(snap(at(17, 389), WORK, &[other], &s, 1.0), at(20, 388));
    }

    #[test]
    fn gaps_and_threshold_scale_with_dpi() {
        let s = only(|s| s.edges = true);
        // At 150 %: gap 12 px, threshold 15 px, so 27 snaps and 28 doesn't.
        assert_eq!(snap(at(27, 500), WORK, &[], &s, 1.5).left, 12);
        assert_eq!(snap(at(28, 500), WORK, &[], &s, 1.5).left, 28);
    }
}
