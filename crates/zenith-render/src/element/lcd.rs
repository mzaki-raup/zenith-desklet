//! A text as the digits of a liquid-crystal display (docs/specs/elements.md
//! §4.2): each character seven bars, the lit ones in the text's colour and
//! the others faintly there, as on a real one.

use tiny_skia::{Color, FillRule, PathBuilder, Pixmap, Transform};

use super::{Align, Px, solid};

/// How much of the text's colour a bar that is not lit keeps.
const UNLIT: f32 = 0.1;
/// A digit's width, a bar's thickness, the room between two characters,
/// and a narrow character's width (a colon, a point, a space): parts of a
/// digit's height.
const WIDE: f32 = 0.54;
const THICK: f32 = 0.13;
const BETWEEN: f32 = 0.2;
const NARROW: f32 = 0.2;
/// How far the top leans to the right of the bottom, as part of the height.
const LEAN: f32 = 0.08;
/// Letters are this much of a digit's height, standing on the same line.
const LETTER: f32 = 0.56;

/// The bars of a character, from the top round the clock and the middle
/// last (a, b, c, d, e, f, g), a set bit lit.
fn bars(c: char) -> Option<u8> {
    Some(match c.to_ascii_uppercase() {
        '0' | 'O' | 'D' => 0b011_1111,
        '1' | 'I' => 0b000_0110,
        '2' | 'Z' => 0b101_1011,
        '3' => 0b100_1111,
        '4' => 0b110_0110,
        '5' | 'S' => 0b110_1101,
        '6' | 'G' => 0b111_1101,
        '7' => 0b000_0111,
        '8' | 'B' => 0b111_1111,
        '9' => 0b110_1111,
        'A' | 'R' => 0b111_0111,
        'C' => 0b011_1001,
        'E' => 0b111_1001,
        'F' => 0b111_0001,
        'H' | 'K' | 'X' => 0b111_0110,
        'J' => 0b001_1110,
        'L' => 0b011_1000,
        // Two posts under a bar: the nearest seven bars come to it.
        'M' | 'N' => 0b011_0111,
        'P' => 0b111_0011,
        'T' => 0b111_1000,
        'U'..='W' => 0b011_1110,
        'Y' => 0b110_1110,
        '-' => 0b100_0000,
        '_' => 0b000_1000,
        _ => return None,
    })
}

/// What a character takes of the line.
#[derive(Clone, Copy)]
enum Cell {
    /// Seven bars, this much of a digit's height.
    Bars(u8, f32),
    Colon,
    Point,
    Space,
}

fn cell(c: char) -> Cell {
    match c {
        ':' => Cell::Colon,
        '.' | ',' => Cell::Point,
        c if c.is_ascii_digit() || c == '-' => bars(c).map_or(Cell::Space, |b| Cell::Bars(b, 1.0)),
        c => bars(c).map_or(Cell::Space, |b| Cell::Bars(b, LETTER)),
    }
}

/// A cell's width, as part of a digit's height.
fn width(cell: Cell) -> f32 {
    match cell {
        Cell::Bars(_, tall) => WIDE * tall,
        _ => NARROW,
    }
}

/// How wide `words` are as digits `height` high.
pub(super) fn measure(words: &str, height: f32) -> f32 {
    let cells = words.chars().count() as f32;
    let all: f32 = words.chars().map(|c| width(cell(c))).sum();
    (all + BETWEEN * (cells - 1.0).max(0.0)) * height + LEAN * height
}

/// A bar from (`x0`, `y0`) to (`x1`, `y1`), `thick` across, its ends
/// pointed.
fn bar(path: &mut PathBuilder, (x0, y0): (f32, f32), (x1, y1): (f32, f32), thick: f32) {
    let half = thick / 2.0;
    if (y1 - y0).abs() < f32::EPSILON {
        path.move_to(x0, y0);
        path.line_to(x0 + half, y0 - half);
        path.line_to(x1 - half, y0 - half);
        path.line_to(x1, y0);
        path.line_to(x1 - half, y0 + half);
        path.line_to(x0 + half, y0 + half);
    } else {
        path.move_to(x0, y0);
        path.line_to(x0 + half, y0 + half);
        path.line_to(x0 + half, y1 - half);
        path.line_to(x0, y1);
        path.line_to(x0 - half, y1 - half);
        path.line_to(x0 - half, y0 + half);
    }
    path.close();
}

/// The seven bars of a character `w` wide and `h` high with its left top
/// at (`x`, `y`): those of `lit` into `on`, the others into `off`.
fn seven(
    (on, off): (&mut PathBuilder, &mut PathBuilder),
    lit: u8,
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    thick: f32,
) {
    let (half, gap) = (thick / 2.0, thick * 0.12);
    let (left, right) = (x + half, x + w - half);
    let (top, middle, bottom) = (y + half, y + h / 2.0, y + h - half);
    let across = |at: f32| ((left + gap, at), (right - gap, at));
    let down = |at: f32, from: f32, to: f32| ((at, from + gap), (at, to - gap));
    let all = [
        across(top),
        down(right, top, middle),
        down(right, middle, bottom),
        across(bottom),
        down(left, middle, bottom),
        down(left, top, middle),
        across(middle),
    ];
    for (n, (from, to)) in all.into_iter().enumerate() {
        let into = if lit & (1 << n) != 0 {
            &mut *on
        } else {
            &mut *off
        };
        bar(into, from, to, thick);
    }
}

fn dot(path: &mut PathBuilder, (cx, cy): (f32, f32), side: f32) {
    let half = side / 2.0;
    path.move_to(cx - half, cy - half);
    path.line_to(cx + half, cy - half);
    path.line_to(cx + half, cy + half);
    path.line_to(cx - half, cy + half);
    path.close();
}

/// Draws `words` in `rect` as digits `size` pixels high, smaller if they
/// would not fit, and returns how wide they came out.
pub(super) fn paint(
    words: &str,
    size: f32,
    align: Align,
    rect: Px,
    color: Color,
    pixmap: &mut Pixmap,
) -> f32 {
    let natural = measure(words, size);
    if natural <= 0.0 || rect.w <= 0.0 {
        return 0.0;
    }
    let height = (size * (rect.w / natural).min(1.0)).min(rect.h);
    let wide = measure(words, height);
    let left = rect.x
        + match align {
            Align::Start => 0.0,
            Align::Center => (rect.w - wide) / 2.0,
            Align::End => rect.w - wide,
        };
    let top = rect.y + (rect.h - height) / 2.0;
    let thick = (THICK * height).max(1.0);
    let (mut on, mut off) = (PathBuilder::new(), PathBuilder::new());
    let mut x = 0.0;
    for c in words.chars() {
        let cell = cell(c);
        let across = width(cell) * height;
        match cell {
            Cell::Bars(lit, tall) => {
                let h = height * tall;
                let thick = (thick * tall.sqrt()).max(1.0);
                seven(
                    (&mut on, &mut off),
                    lit,
                    (x, height - h),
                    (across, h),
                    thick,
                );
            }
            Cell::Colon => {
                for at in [0.32, 0.68] {
                    dot(&mut on, (x + across / 2.0, height * at), thick);
                }
            }
            Cell::Point => dot(&mut on, (x + across / 2.0, height - thick / 2.0), thick),
            Cell::Space => {}
        }
        x += across + BETWEEN * height;
    }
    // Leaning to the right, the bottom line where it was.
    let place = Transform::from_row(1.0, 0.0, -LEAN, 1.0, left + LEAN * height, top);
    let faint = Color::from_rgba(
        color.red(),
        color.green(),
        color.blue(),
        color.alpha() * UNLIT,
    );
    let paints = [(off, faint), (on, Some(color))];
    for (path, color) in paints {
        if let (Some(path), Some(color)) = (path.finish(), color) {
            pixmap.fill_path(&path, &solid(color), FillRule::Winding, place, None);
        }
    }
    wide
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(pixmap: &Pixmap) -> (usize, Option<(u32, u32, u32, u32)>) {
        let mut count = 0;
        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        for y in 0..pixmap.height() {
            for x in 0..pixmap.width() {
                if pixmap.pixel(x, y).is_some_and(|p| p.alpha() > 0) {
                    count += 1;
                    let (l, t, r, b) = bounds.unwrap_or((x, y, x, y));
                    bounds = Some((l.min(x), t.min(y), r.max(x), b.max(y)));
                }
            }
        }
        (count, bounds)
    }

    #[test]
    fn digits_have_their_bars_and_what_has_none_is_room() {
        assert_eq!(bars('8'), Some(0b111_1111));
        assert_eq!(bars('1').map(u8::count_ones), Some(2));
        assert_eq!(bars('p'), bars('P'));
        assert_eq!(bars('?'), None);
        // A time is as wide whatever its digits are: nothing moves each second.
        assert_eq!(measure("11:11:11", 20.0), measure("08:58:08", 20.0));
        assert!(measure("7:08 PM", 20.0) > measure("7:08", 20.0));
        assert_eq!(measure("", 20.0), 20.0 * LEAN);
    }

    #[test]
    fn a_time_is_drawn_inside_its_room_and_made_smaller_to_fit() {
        let white = Color::WHITE;
        let room = Px {
            x: 10.0,
            y: 10.0,
            w: 180.0,
            h: 40.0,
        };
        let mut pixmap = Pixmap::new(200, 60).expect("a size");
        let wide = paint("14:05:09", 24.0, Align::Center, room, white, &mut pixmap);
        assert!((wide - measure("14:05:09", 24.0)).abs() < 0.01);
        let (count, bounds) = lit(&pixmap);
        let (l, t, r, b) = bounds.expect("something drawn");
        assert!(count > 300, "{count}");
        assert!(l >= 10 && r < 190 && t >= 10 && b < 50, "{bounds:?}");
        // In the middle, to a pixel or two.
        assert!(((l + r) as f32 / 2.0 - 100.0).abs() < 3.0, "{bounds:?}");
        // Too wide for its room: smaller, and still inside.
        let narrow = Px { w: 60.0, ..room };
        let mut pixmap = Pixmap::new(200, 60).expect("a size");
        let wide = paint("14:05:09", 24.0, Align::Start, narrow, white, &mut pixmap);
        assert!(wide <= 60.01, "{wide}");
        let (_, bounds) = lit(&pixmap);
        let (l, _, r, _) = bounds.expect("something drawn");
        assert!(l >= 10 && r <= 70, "{bounds:?}");
        // An eight lights every bar; a one leaves five faintly there.
        let alphas = |words: &str| {
            let mut pixmap = Pixmap::new(200, 60).expect("a size");
            paint(words, 24.0, Align::Start, room, white, &mut pixmap);
            let bright = pixmap.pixels().iter().filter(|p| p.alpha() > 200).count();
            let faint = pixmap
                .pixels()
                .iter()
                .filter(|p| (1..=60).contains(&p.alpha()));
            (bright, faint.count())
        };
        let (eight, one) = (alphas("8"), alphas("1"));
        assert!(eight.0 > one.0 * 2, "{eight:?} {one:?}");
        assert!(one.1 > eight.1, "{eight:?} {one:?}");
    }
}
