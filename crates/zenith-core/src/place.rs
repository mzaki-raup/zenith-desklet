//! A place on the earth as a person writes it: a latitude and a longitude
//! (docs/specs/skin-format.md §4.5).

/// What a place may look like, for a message.
pub const EXAMPLE: &str = "2.9228° N, 101.6572° E";

/// The latitude and longitude `text` gives, in degrees: north and east are
/// more than 0. Read are `2.9228, 101.6572`, `2.9228° N, 101.6572° E`,
/// `N 2.9228 E 101.6572` and `2°55'22"N 101°39'26"E`; `None` for anything
/// else and for a place that is not on the earth.
pub fn parse(text: &str) -> Option<(f64, f64)> {
    let mut numbers: Vec<f64> = Vec::new();
    // Each letter, and how many numbers came before it.
    let mut letters: Vec<(char, usize)> = Vec::new();
    let mut commas = 0;
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' | '.' | '-' | '+' | '−' => {
                let mut number = String::from(if c == '−' { '-' } else { c });
                while let Some(c) = chars.next_if(|c| c.is_ascii_digit() || *c == '.') {
                    number.push(c);
                }
                numbers.push(number.parse().ok()?);
            }
            'N' | 'S' | 'E' | 'W' | 'n' | 's' | 'e' | 'w' => {
                letters.push((c.to_ascii_uppercase(), numbers.len()));
            }
            ',' | ';' => commas += 1,
            '°' | 'º' | '\'' | '′' | '’' | '"' | '″' | '”' => {}
            '(' | ')' => {}
            c if c.is_whitespace() => {}
            _ => return None,
        }
    }
    if commas > 1 {
        return None;
    }
    let (latitude, longitude) = match letters[..] {
        [] => {
            let [latitude, longitude] = numbers[..] else {
                return None;
            };
            (latitude, longitude)
        }
        [(first, before), (second, between)] => {
            // The letter is before its numbers or after them.
            let (one, other) = match (before, between) {
                (0, split) => numbers.split_at(split),
                (split, all) if all == numbers.len() => numbers.split_at(split),
                _ => return None,
            };
            let (one, other) = (degrees(one)?, degrees(other)?);
            let signed = |letter, n: f64| if matches!(letter, 'S' | 'W') { -n } else { n };
            let (one, other) = (signed(first, one), signed(second, other));
            match (first, second) {
                ('N' | 'S', 'E' | 'W') => (one, other),
                ('E' | 'W', 'N' | 'S') => (other, one),
                _ => return None,
            }
        }
        _ => return None,
    };
    (latitude.abs() <= 90.0 && longitude.abs() <= 180.0).then_some((latitude, longitude))
}

/// Degrees, and minutes and seconds if there are any. None is less than 0:
/// its letter says which way.
fn degrees(parts: &[f64]) -> Option<f64> {
    let fits = parts.iter().all(|n| n.is_sign_positive())
        && parts.iter().skip(1).all(|n| *n < 60.0)
        && (1..=3).contains(&parts.len());
    fits.then(|| {
        let part = |n: usize| parts.get(n).copied().unwrap_or(0.0);
        part(0) + part(1) / 60.0 + part(2) / 3600.0
    })
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_place_is_read_however_it_is_written() {
        for text in [
            super::EXAMPLE,
            "2.9228° N, 101.6572° E",
            "2.9228, 101.6572",
            "2.9228 101.6572",
            "(2.9228, 101.6572)",
            " 2.9228n;101.6572e ",
            "N 2.9228 E 101.6572",
            "101.6572° E, 2.9228° N",
            "2°55'22.08\"N 101°39'25.92\"E",
        ] {
            let (latitude, longitude) = parse(text).unwrap_or_else(|| panic!("{text}"));
            assert!((latitude - 2.9228).abs() < 1e-6, "{text}: {latitude}");
            assert!((longitude - 101.6572).abs() < 1e-6, "{text}: {longitude}");
        }
        assert_eq!(parse("33.8688° S, 151.2093° E"), Some((-33.8688, 151.2093)));
        assert_eq!(parse("-22.9, -43.2"), Some((-22.9, -43.2)));
        assert_eq!(parse("−22.9, −43.2"), Some((-22.9, -43.2)));
        assert_eq!(parse("90 N 180 W"), Some((90.0, -180.0)));
    }

    #[test]
    fn what_is_not_a_place_is_refused() {
        for text in [
            "",
            "Cyberjaya",
            "2.9228",
            "2.9228, 101.6572, 5",
            "2,9228, 101,6572",
            "91, 0",
            "0, 181",
            // The two the wrong way round.
            "101.6572, 2.9228",
            "2.9 N, 101.6 N",
            "2.9 N, 101.6",
            "-2.9 S, 101.6 E",
            "2°61' N, 101° E",
            "1 2 3 4 N, 5 E",
            "2.9.2, 101",
            "--2, 101",
            "N E",
            "1e3, 2",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
