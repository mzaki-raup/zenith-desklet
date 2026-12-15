//! What a clock shows and when it next has to look (DESIGN §7: ticks aligned
//! to the second boundary, nothing drawn in between).

use std::time::Duration;

/// How far past the second boundary the next tick is set, so a timer that
/// fires a little early still lands in the new second.
pub const TICK_SLACK: Duration = Duration::from_millis(5);

/// The wait from `millis` into the current second until just past the next
/// boundary.
pub fn next_tick_delay(millis: u32) -> Duration {
    Duration::from_millis(u64::from(1000 - millis.min(999))) + TICK_SLACK
}

/// A time pattern in Windows' notation (`h:mm:ss tt`, `HH:mm:ss`, text in
/// single quotes), with the locale's AM and PM designators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeFormat {
    pattern: String,
    am: String,
    pm: String,
}

impl TimeFormat {
    pub fn new(pattern: &str, am: &str, pm: &str) -> Self {
        Self {
            pattern: pattern.into(),
            am: am.into(),
            pm: pm.into(),
        }
    }

    /// 24-hour `HH:mm:ss`, for when Windows can't be asked.
    pub fn fallback() -> Self {
        Self::new("HH:mm:ss", "AM", "PM")
    }

    /// `hour` (0–23), `minute` and `second` in this format.
    pub fn format(&self, hour: u32, minute: u32, second: u32) -> String {
        let mut out = String::with_capacity(self.pattern.len() + 4);
        let chars: Vec<char> = self.pattern.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\'' {
                // Quoted text, copied as it is; '' is a quote.
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    out.push(chars[i]);
                    i += 1;
                }
                i += 1;
                continue;
            }
            let run = chars[i..].iter().take_while(|&&d| d == c).count();
            let two = run >= 2;
            let num = |v: u32| {
                if two {
                    format!("{v:02}")
                } else {
                    v.to_string()
                }
            };
            match c {
                'H' => out.push_str(&num(hour)),
                'h' => out.push_str(&num(match hour % 12 {
                    0 => 12,
                    h => h,
                })),
                'm' => out.push_str(&num(minute)),
                's' => out.push_str(&num(second)),
                't' => {
                    let d = if hour < 12 { &self.am } else { &self.pm };
                    if two {
                        out.push_str(d);
                    } else {
                        out.extend(d.chars().take(1));
                    }
                }
                _ => {
                    for _ in 0..run {
                        out.push(c);
                    }
                }
            }
            i += run;
        }
        out.trim().to_string()
    }

    /// The longest text this format can show: two-digit hours and the
    /// longer designator. The widget is sized for it.
    pub fn widest(&self) -> String {
        [10, 22]
            .iter()
            .map(|&h| self.format(h, 59, 59))
            .max_by_key(|s| s.chars().count())
            .unwrap_or_default()
    }
}

/// The text a clock shows, and whether a tick changed it.
#[derive(Debug)]
pub struct ClockFace {
    format: TimeFormat,
    shown: Option<String>,
}

impl ClockFace {
    pub fn new(format: TimeFormat) -> Self {
        Self {
            format,
            shown: None,
        }
    }

    pub fn format(&self) -> &TimeFormat {
        &self.format
    }

    /// The new text if the time shows differently from what is on screen,
    /// else `None`: then nothing is drawn.
    pub fn update(&mut self, hour: u32, minute: u32, second: u32) -> Option<&str> {
        let text = self.format.format(hour, minute, second);
        if self.shown.as_deref() == Some(text.as_str()) {
            return None;
        }
        self.shown = Some(text);
        self.shown.as_deref()
    }

    /// Forgets what is shown, so the next update draws (after a format,
    /// theme or DPI change).
    pub fn invalidate(&mut self) {
        self.shown = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_lands_just_past_the_next_second() {
        assert_eq!(next_tick_delay(0), Duration::from_millis(1005));
        assert_eq!(next_tick_delay(250), Duration::from_millis(755));
        assert_eq!(next_tick_delay(999), Duration::from_millis(6));
        // A millisecond count out of range never waits zero or wraps.
        assert_eq!(next_tick_delay(1200), Duration::from_millis(6));
    }

    #[test]
    fn twenty_four_hour_patterns() {
        let f = TimeFormat::new("HH:mm:ss", "AM", "PM");
        assert_eq!(f.format(0, 5, 9), "00:05:09");
        assert_eq!(f.format(23, 59, 59), "23:59:59");
        assert_eq!(
            TimeFormat::new("H:mm:ss", "", "").format(7, 0, 0),
            "7:00:00"
        );
    }

    #[test]
    fn twelve_hour_patterns_use_the_locale_designators() {
        let f = TimeFormat::new("h:mm:ss tt", "a.m.", "p.m.");
        assert_eq!(f.format(0, 0, 0), "12:00:00 a.m.");
        assert_eq!(f.format(12, 30, 1), "12:30:01 p.m.");
        assert_eq!(f.format(13, 4, 5), "1:04:05 p.m.");
        let before = TimeFormat::new("tt hh:mm:ss", "上午", "下午");
        assert_eq!(before.format(9, 8, 7), "上午 09:08:07");
        assert_eq!(
            TimeFormat::new("h:mm:ss t", "AM", "PM").format(15, 0, 0),
            "3:00:00 P"
        );
    }

    #[test]
    fn quoted_text_and_other_characters_are_copied() {
        let f = TimeFormat::new("HH'h'mm.ss", "", "");
        assert_eq!(f.format(8, 15, 30), "08h15.30");
    }

    #[test]
    fn an_empty_designator_leaves_no_trailing_space() {
        let f = TimeFormat::new("h:mm:ss tt", "", "");
        assert_eq!(f.format(9, 0, 0), "9:00:00");
    }

    #[test]
    fn the_widest_text_has_two_hour_digits_and_the_longer_designator() {
        assert_eq!(
            TimeFormat::new("h:mm:ss tt", "AM", "PM.").widest(),
            "10:59:59 PM."
        );
        assert_eq!(TimeFormat::fallback().widest(), "22:59:59");
    }

    #[test]
    fn nothing_redraws_until_the_text_changes() {
        let mut face = ClockFace::new(TimeFormat::fallback());
        assert_eq!(face.update(12, 0, 0), Some("12:00:00"));
        // A second wake inside the same second draws nothing.
        assert_eq!(face.update(12, 0, 0), None);
        assert_eq!(face.update(12, 0, 1), Some("12:00:01"));
        face.invalidate();
        assert_eq!(face.update(12, 0, 1), Some("12:00:01"));
    }

    #[test]
    fn a_minute_only_format_redraws_once_a_minute() {
        let mut face = ClockFace::new(TimeFormat::new("HH:mm", "", ""));
        assert!(face.update(9, 30, 0).is_some());
        assert!((1..60).all(|s| face.update(9, 30, s).is_none()));
        assert!(face.update(9, 31, 0).is_some());
    }
}
