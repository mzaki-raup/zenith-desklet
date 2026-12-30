//! The colours of a picture (DESIGN §4.4, FEAT-0073): the accent and the
//! secondary colour of widgets that follow the backdrop. Arithmetic only:
//! the platform layer reads the picture, small.

use crate::config::Rgb;

/// What a picture is drawn beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureColours {
    /// Its main colour, made strong and bright enough to read.
    pub accent: Rgb,
    /// Its second one, if another hue has a fair part of it.
    pub second: Option<Rgb>,
}

impl PictureColours {
    /// As the bus and the session keep them: `#00E5FF #B44CFF`.
    pub fn to_text(self) -> String {
        let second = self.second.map(|c| format!(" {}", c.hex()));
        self.accent.hex() + &second.unwrap_or_default()
    }

    /// Reads what [`Self::to_text`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        let mut colours = text.split(' ').map(Rgb::parse);
        let accent = colours.next()??;
        let second = match colours.next() {
            Some(second) => Some(second?),
            None => None,
        };
        Some(Self { accent, second })
    }
}

/// Hues are counted in this many parts of the circle.
const HUES: usize = 36;
/// Less colour than this (saturation × value) is a grey, a black or a
/// white to the eye.
const LEAST_COLOUR: f32 = 0.12;
/// A picture with less colour than this, on average, has no main one.
const LEAST_SHARE: f32 = 0.01;
/// The second hue is this many parts away at least (40°), and has this much
/// of what the first has.
const APART: usize = 4;
const SECOND_SHARE: f32 = 0.15;
/// How strong and bright a colour is at least, and its luminance: 4.5 to 1
/// over Zenith Nova's panel.
const LEAST_SATURATION: f32 = 0.55;
const LEAST_VALUE: f32 = 0.9;
const LEAST_LUMINANCE: f32 = 0.2;

/// The pixels of one part of the circle, each counted by its colour.
#[derive(Clone, Copy, Default)]
struct Part {
    weight: f32,
    /// Hue (in parts), saturation and value, each times the weight.
    sums: [f32; 3],
}

/// The main colours of `rgba`, four bytes a pixel, whose alpha is not
/// looked at. `None` for a picture of greys.
pub fn colours_of(rgba: &[u8]) -> Option<PictureColours> {
    let pixels = rgba.as_chunks::<4>().0;
    let mut parts = [Part::default(); HUES];
    for &[r, g, b, _] in pixels {
        let [h, s, v] = Rgb(r, g, b).to_hsv();
        let weight = s * v;
        if weight < LEAST_COLOUR {
            continue;
        }
        let h = h * HUES as f32;
        let part = &mut parts[h as usize % HUES];
        part.weight += weight;
        for (sum, of) in part.sums.iter_mut().zip([h, s, v]) {
            *sum += of * weight;
        }
    }
    let all: f32 = parts.iter().map(|part| part.weight).sum();
    if all < LEAST_SHARE * pixels.len().max(1) as f32 {
        return None;
    }
    // Each part with its neighbours: a colour seldom keeps to one.
    let around = |at: usize| {
        let mut sum = Part::default();
        for (n, turn) in [(HUES - 1, -1.0), (0, 0.0), (1, 1.0)] {
            let from = at + n;
            let part = parts[from % HUES];
            // Hues on the other side of red go on past it.
            let past = match (turn < 0.0, at) {
                (true, 0) => -(HUES as f32),
                (false, last) if last + n >= HUES => HUES as f32,
                _ => 0.0,
            };
            sum.weight += part.weight;
            sum.sums[0] += part.sums[0] + past * part.weight;
            sum.sums[1] += part.sums[1];
            sum.sums[2] += part.sums[2];
        }
        sum
    };
    let strongest = |far: &dyn Fn(usize) -> bool| {
        (0..HUES)
            .filter(|&at| far(at))
            .map(|at| (at, around(at)))
            .max_by(|(_, a), (_, b)| a.weight.total_cmp(&b.weight))
    };
    let (first, main) = strongest(&|_| true)?;
    let apart = |at: usize| {
        let between = at.abs_diff(first);
        between.min(HUES - between) >= APART
    };
    let second = strongest(&apart).map(|(_, part)| part);
    Some(PictureColours {
        accent: readable(main),
        second: second
            .filter(|second| second.weight >= SECOND_SHARE * main.weight)
            .map(readable),
    })
}

/// The colour of `part`, strong and bright enough on a dark panel. A deep
/// blue is dark however bright it is made, so it is made paler too.
fn readable(part: Part) -> Rgb {
    let [h, s, v] = part.sums.map(|sum| sum / part.weight);
    let mut s = s.max(LEAST_SATURATION);
    let v = v.max(LEAST_VALUE);
    let colour = |s: f32| Rgb::from_hsv([h / HUES as f32, s, v]);
    while luminance(colour(s)) < LEAST_LUMINANCE && s > 0.0 {
        s -= 0.02;
    }
    colour(s)
}

/// The relative luminance of WCAG, 0 to 1.
pub fn luminance(Rgb(r, g, b): Rgb) -> f32 {
    let line = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * line(r) + 0.7152 * line(g) + 0.0722 * line(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with so many pixels of each colour.
    fn picture(of: &[(Rgb, usize)]) -> Vec<u8> {
        of.iter()
            .flat_map(|&(Rgb(r, g, b), n)| [r, g, b, 255].repeat(n))
            .collect()
    }

    fn degrees(colour: Rgb) -> f32 {
        colour.to_hsv()[0] * 360.0
    }

    #[test]
    fn the_accent_is_the_main_hue_and_the_second_another() {
        let grey = Rgb(90, 90, 92);
        let (green, violet) = (Rgb(40, 160, 60), Rgb(120, 40, 160));
        let found = colours_of(&picture(&[(grey, 500), (violet, 90), (green, 300)])).unwrap();
        assert!((degrees(found.accent) - degrees(green)).abs() < 3.0);
        assert!((degrees(found.second.unwrap()) - degrees(violet)).abs() < 3.0);
    }

    #[test]
    fn one_hue_in_many_shades_has_no_second() {
        let shades = (1..=10u8).map(|n| (Rgb(25 * n, 14 * n, 2 * n), 10));
        let found = colours_of(&picture(&shades.collect::<Vec<_>>())).unwrap();
        assert_eq!(found.second, None);
        // A speck of another is not one either.
        let speck = [(Rgb(200, 120, 20), 1000), (Rgb(20, 60, 220), 20)];
        assert_eq!(colours_of(&picture(&speck)).unwrap().second, None);
    }

    #[test]
    fn a_grey_picture_has_none() {
        let greys = [
            (Rgb(0, 0, 0), 100),
            (Rgb(128, 130, 134), 100),
            (Rgb(255, 255, 255), 100),
        ];
        assert_eq!(colours_of(&picture(&greys)), None);
        assert_eq!(colours_of(&picture(&[(Rgb(8, 10, 24), 300)])), None);
        assert_eq!(colours_of(&[]), None);
    }

    #[test]
    fn reds_on_both_sides_of_the_circles_end_are_one_red() {
        let reds = [(Rgb(200, 20, 30), 100), (Rgb(200, 30, 20), 100)];
        let found = colours_of(&picture(&reds)).unwrap();
        let hue = degrees(found.accent);
        assert!(!(4.0..=356.0).contains(&hue), "{hue}");
        assert_eq!(found.second, None);
    }

    #[test]
    fn every_hue_dark_or_pale_reads_on_the_panel() {
        for hue in 0..36 {
            for (s, v) in [(1.0, 0.2), (0.3, 0.5), (1.0, 1.0)] {
                let of = Rgb::from_hsv([hue as f32 / 36.0, s, v]);
                let found = colours_of(&picture(&[(of, 10)])).unwrap().accent;
                assert!(luminance(found) >= 0.195, "{of:?} gives {found:?}");
                let off = (degrees(found) - degrees(of)).abs();
                assert!(off.min(360.0 - off) < 4.0, "{of:?} gives {found:?}");
            }
        }
    }

    #[test]
    fn they_are_kept_as_text() {
        let one = PictureColours {
            accent: Rgb(1, 2, 3),
            second: None,
        };
        let two = PictureColours {
            second: Some(Rgb(200, 10, 0)),
            ..one
        };
        for colours in [one, two] {
            assert_eq!(PictureColours::parse(&colours.to_text()), Some(colours));
        }
        for bad in ["", "red", "#010203 red"] {
            assert_eq!(PictureColours::parse(bad), None);
        }
    }
}
