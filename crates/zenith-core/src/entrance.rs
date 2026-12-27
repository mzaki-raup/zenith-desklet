//! How a widget comes onto the desktop and leaves it
//! (docs/specs/elements.md §4.24): what the user chose, for every widget
//! and for one.

/// How a widget comes in. It goes out the same way, backwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Entrance {
    /// It is there at once.
    None,
    SlideLeft,
    SlideRight,
    SlideTop,
    SlideBottom,
    Grow,
    /// It fades in.
    Appear,
    Checker,
    /// A line across the middle parts, up and down, as an old TV starts.
    #[default]
    TvHorizontal,
    /// The same with an upright line, parting sideways.
    TvVertical,
    Glitch,
    Hologram,
    /// Columns fall into place.
    Rain,
    Pixelate,
    /// A circle opens from the middle.
    Iris,
    Blinds,
    /// A lit edge crosses it.
    Wipe,
    /// Another one each time.
    Random,
}

impl Entrance {
    /// In the order the settings window lists them.
    pub const ALL: [Self; 18] = [
        Self::None,
        Self::SlideLeft,
        Self::SlideRight,
        Self::SlideTop,
        Self::SlideBottom,
        Self::Grow,
        Self::Appear,
        Self::Checker,
        Self::TvHorizontal,
        Self::TvVertical,
        Self::Glitch,
        Self::Hologram,
        Self::Rain,
        Self::Pixelate,
        Self::Iris,
        Self::Blinds,
        Self::Wipe,
        Self::Random,
    ];

    /// The value written to the files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::SlideLeft => "slide-left",
            Self::SlideRight => "slide-right",
            Self::SlideTop => "slide-top",
            Self::SlideBottom => "slide-bottom",
            Self::Grow => "grow",
            Self::Appear => "appear",
            Self::Checker => "checker",
            Self::TvHorizontal => "tv-horizontal",
            Self::TvVertical => "tv-vertical",
            Self::Glitch => "glitch",
            Self::Hologram => "hologram",
            Self::Rain => "rain",
            Self::Pixelate => "pixelate",
            Self::Iris => "iris",
            Self::Blinds => "blinds",
            Self::Wipe => "wipe",
            Self::Random => "random",
        }
    }

    /// Reads what [`Self::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.as_str() == text)
    }

    /// The one to play now: for `Random`, one of the others by `seed`.
    pub fn picked(self, seed: u32) -> Self {
        match self {
            // Neither None, the first, nor Random itself, the last.
            Self::Random => Self::ALL[1 + seed as usize % (Self::ALL.len() - 2)],
            other => other,
        }
    }
}

/// How an entrance moves through its time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    /// Starts and stops gently.
    Smooth,
    /// The same speed throughout.
    Steady,
    /// Fast at first, then slows to a stop.
    #[default]
    Braking,
    /// Slow at first, then faster.
    SpeedingUp,
    /// Swings past the end and back until it rests.
    Spring,
    /// Goes a little too far once, and comes back.
    Overshoot,
    /// Falls onto the end and bounces.
    Bounce,
    /// In eight jumps, like a machine.
    Ticking,
}

impl Easing {
    pub const ALL: [Self; 8] = [
        Self::Smooth,
        Self::Steady,
        Self::Braking,
        Self::SpeedingUp,
        Self::Spring,
        Self::Overshoot,
        Self::Bounce,
        Self::Ticking,
    ];

    /// The value written to the files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Steady => "steady",
            Self::Braking => "braking",
            Self::SpeedingUp => "speeding-up",
            Self::Spring => "spring",
            Self::Overshoot => "overshoot",
            Self::Bounce => "bounce",
            Self::Ticking => "ticking",
        }
    }

    /// Reads what [`Self::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.as_str() == text)
    }

    /// How far along it is at `t` of its time (0 to 1): 0 at the start and
    /// 1 at the end, and past 1 in between where it goes too far.
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let left = 1.0 - t;
        match self {
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Steady => t,
            Self::Braking => 1.0 - left.powi(3),
            Self::SpeedingUp => t.powi(3),
            Self::Spring => 1.0 - left * (-4.0 * t).exp() * (t * 4.5 * std::f32::consts::PI).cos(),
            Self::Overshoot => 1.0 - left * left * (left * 2.7 - 1.7),
            Self::Bounce => {
                // Four falls, each shorter and lower.
                let (n, d) = (7.5625, 2.75);
                let fall = |from: f32, floor: f32| n * (t - from / d).powi(2) + floor;
                if t < 1.0 / d {
                    fall(0.0, 0.0)
                } else if t < 2.0 / d {
                    fall(1.5, 0.75)
                } else if t < 2.5 / d {
                    fall(2.25, 0.9375)
                } else {
                    fall(2.625, 0.984_375)
                }
            }
            Self::Ticking => (t * 8.0).floor() / 8.0,
        }
    }

    /// How long an entrance with it takes: longer where it has to come to
    /// rest.
    pub fn length(self) -> std::time::Duration {
        std::time::Duration::from_millis(match self {
            Self::Spring | Self::Bounce => 1100,
            _ => 700,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_read_back_and_no_two_are_the_same() {
        for (n, e) in Entrance::ALL.into_iter().enumerate() {
            assert_eq!(Entrance::parse(e.as_str()), Some(e));
            assert_eq!(e as usize, n, "its number is its place in the list");
        }
        for (n, e) in Easing::ALL.into_iter().enumerate() {
            assert_eq!(Easing::parse(e.as_str()), Some(e));
            assert_eq!(e as usize, n);
        }
        assert_eq!(Entrance::parse("explode"), None);
    }

    #[test]
    fn random_is_always_one_that_plays() {
        for seed in 0..100 {
            let one = Entrance::Random.picked(seed);
            assert!(!matches!(one, Entrance::None | Entrance::Random));
            assert_eq!(Entrance::Grow.picked(seed), Entrance::Grow);
        }
    }

    #[test]
    fn every_easing_starts_at_nothing_and_ends_exactly_there() {
        for e in Easing::ALL {
            assert!(e.at(0.0).abs() < 1e-5, "{e:?}");
            assert!((e.at(1.0) - 1.0).abs() < 1e-5, "{e:?}");
            for n in 0..=100 {
                let k = e.at(n as f32 / 100.0);
                assert!((-0.01..1.5).contains(&k), "{e:?} is at {k}");
            }
        }
        let most = |e: Easing| (0..100).map(|n| e.at(n as f32 / 100.0)).fold(0.0, f32::max);
        assert!(most(Easing::Spring) > 1.05 && most(Easing::Overshoot) > 1.05);
        assert!(most(Easing::Bounce) <= 1.0 && most(Easing::Braking) <= 1.0);
    }
}
