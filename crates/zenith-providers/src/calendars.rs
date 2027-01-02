//! Other calendars than the Gregorian one: the month a day is in, and the
//! day's whole date, in each of them (docs/specs/providers.md §4.10).

use icu_calendar::cal::hijri::{TabularAlgorithmEpoch, TabularAlgorithmLeapYears};
use icu_calendar::cal::{
    ChineseTraditional, Coptic, Ethiopian, Hebrew, Hijri, Indian, Julian, KoreanTraditional,
    Persian,
};
use icu_calendar::types::{RataDie, YearInfo};
use icu_calendar::{Calendar, Date};
use zenith_core::format::MONTHS;
use zenith_core::value::{civil_from_days, days_from_civil};

/// Every calendar there is, by the name its keys have.
pub const SYSTEMS: [&str; 17] = [
    "gregorian",
    "islamic",
    "islamic-civil",
    "chinese",
    "korean",
    "japanese",
    "buddhist",
    "minguo",
    "hebrew",
    "persian",
    "indian",
    "ethiopian",
    "coptic",
    "julian",
    "greek",
    "attic",
    "maya",
];

/// The month a day is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Month {
    /// The month and the year.
    pub title: String,
    /// The day, the month and the year.
    pub date: String,
    /// Its first day, in days since 1970-01-01, and what that is numbered.
    pub first: i64,
    pub from: i64,
    pub days: i64,
}

/// 1970-01-01 as the calendar library counts days.
const EPOCH: i64 = 719_163;

/// The Hijri months as JAKIM writes them (CR-0029).
const HIJRI: [&str; 12] = [
    "Muharam",
    "Safar",
    "Rabiulawal",
    "Rabiulakhir",
    "Jamadilawal",
    "Jamadilakhir",
    "Rejab",
    "Syaaban",
    "Ramadan",
    "Syawal",
    "Zulkaedah",
    "Zulhijah",
];
const HEBREW: [&str; 12] = [
    "Tishri", "Heshvan", "Kislev", "Tevet", "Shevat", "Adar", "Nisan", "Iyar", "Sivan", "Tammuz",
    "Av", "Elul",
];
const PERSIAN: [&str; 12] = [
    "Farvardin",
    "Ordibehesht",
    "Khordad",
    "Tir",
    "Mordad",
    "Shahrivar",
    "Mehr",
    "Aban",
    "Azar",
    "Dey",
    "Bahman",
    "Esfand",
];
const INDIAN: [&str; 12] = [
    "Chaitra",
    "Vaisakha",
    "Jyeshtha",
    "Ashadha",
    "Shravana",
    "Bhadrapada",
    "Ashvina",
    "Kartika",
    "Agrahayana",
    "Pausha",
    "Magha",
    "Phalguna",
];
const ETHIOPIAN: [&str; 13] = [
    "Meskerem", "Tikimt", "Hidar", "Tahsas", "Tir", "Yekatit", "Megabit", "Miyazya", "Ginbot",
    "Sene", "Hamle", "Nehase", "Pagume",
];
const COPTIC: [&str; 13] = [
    "Thout", "Paopi", "Hathor", "Koiak", "Tobi", "Meshir", "Paremhat", "Parmouti", "Pashons",
    "Paoni", "Epip", "Mesori", "Nasie",
];
/// The Julian months as Greek has them, in Latin letters.
const GREEK: [&str; 12] = [
    "Ianouarios",
    "Fevrouarios",
    "Martios",
    "Aprilios",
    "Maios",
    "Iounios",
    "Ioulios",
    "Avgoustos",
    "Septemvrios",
    "Oktovrios",
    "Noemvrios",
    "Dekemvrios",
];
const ATTIC: [&str; 12] = [
    "Hekatombaion",
    "Metageitnion",
    "Boedromion",
    "Pyanepsion",
    "Maimakterion",
    "Poseideon",
    "Gamelion",
    "Anthesterion",
    "Elaphebolion",
    "Mounichion",
    "Thargelion",
    "Skirophorion",
];
const HAAB: [&str; 19] = [
    "Pop", "Wo'", "Sip", "Sotz'", "Sek", "Xul", "Yaxk'in", "Mol", "Ch'en", "Yax", "Sak'", "Keh",
    "Mak", "K'ank'in", "Muwan", "Pax", "K'ayab", "Kumk'u", "Wayeb'",
];
const TZOLKIN: [&str; 20] = [
    "Imix", "Ik'", "Ak'bal", "K'an", "Chikchan", "Kimi", "Manik'", "Lamat", "Muluk", "Ok",
    "Chuwen", "Eb", "Ben", "Ix", "Men", "K'ib", "Kaban", "Etz'nab", "Kawak", "Ajaw",
];
const ELEMENTS: [&str; 5] = ["Wood", "Fire", "Earth", "Metal", "Water"];
const ANIMALS: [&str; 12] = [
    "Rat", "Ox", "Tiger", "Rabbit", "Dragon", "Snake", "Horse", "Goat", "Monkey", "Rooster", "Dog",
    "Pig",
];

/// A day as one of the library's calendars has it.
struct Seen {
    year: YearInfo,
    leap_year: bool,
    month: usize,
    /// This month is one put in to catch up with the sun.
    leap_month: bool,
    day: i64,
    days: i64,
}

fn seen<C: Calendar>(day: i64, calendar: C) -> Seen {
    let date = Date::from_rata_die(RataDie::new(day + EPOCH), calendar);
    let month = date.month();
    Seen {
        year: date.year(),
        leap_year: date.is_in_leap_year(),
        month: usize::from(month.number()),
        leap_month: month.to_input().is_leap(),
        day: i64::from(date.day_of_month().0),
        days: i64::from(date.days_in_month()),
    }
}

/// A month whose days count from 1, of which `seen` is one.
fn month(day: i64, seen: &Seen, name: &str, year: &str) -> Month {
    Month {
        title: format!("{name} {year}"),
        date: format!("{} {name} {year}", seen.day),
        first: day - (seen.day - 1),
        from: 1,
        days: seen.days,
    }
}

fn named(names: &[&'static str], month: usize) -> &'static str {
    names.get(month.wrapping_sub(1)).copied().unwrap_or("")
}

/// A Hijri date in words, as the Calendar writes one: "10 Rejab 1448 AH".
pub fn hijri_words(year: i64, month: u32, day: u32) -> String {
    format!("{day} {} {year} AH", named(&HIJRI, month as usize))
}

/// The Hijri date (year, month, day) of `day` (days since 1970-01-01) by
/// the Umm al-Qura calendar.
pub fn hijri_date(day: i64) -> (i64, u32, u32) {
    let seen = seen(day, Hijri::new_umm_al_qura());
    let year = i64::from(seen.year.era_year_or_related_iso());
    (year, seen.month as u32, seen.day as u32)
}

/// The Hijri date of `day` by the Umm al-Qura calendar, in words.
pub fn hijri_of(day: i64) -> String {
    let (year, month, of_month) = hijri_date(day);
    hijri_words(year, month, of_month)
}

/// How many days the Umm al-Qura calendar is to be moved for `day` to be
/// `date`, as an authority that looks for the moon has it; `None` for a
/// date more than two days away, which is no sighting but a mistake.
pub fn hijri_shift(day: i64, date: (i64, u32, u32)) -> Option<i64> {
    [0, -1, 1, -2, 2]
        .into_iter()
        .find(|shift| hijri_date(day + shift) == date)
}

/// `month_of`, with the `islamic` calendar moved by `hijri_shift` days.
pub fn month_with(system: &str, day: i64, hijri_shift: i64) -> Option<Month> {
    if system != "islamic" || hijri_shift == 0 {
        return month_of(system, day);
    }
    let mut month = month_of(system, day + hijri_shift)?;
    month.first -= hijri_shift;
    Some(month)
}

/// The month `day` (days since 1970-01-01) is in, in `system`; `None` for
/// one there isn't.
pub fn month_of(system: &str, day: i64) -> Option<Month> {
    let year = |seen: &Seen| seen.year.era_year_or_related_iso();
    let of = |seen: Seen, names: &[&'static str], era: &str| {
        let year = format!("{}{era}", year(&seen));
        month(day, &seen, named(names, seen.month), &year)
    };
    Some(match system {
        "gregorian" => gregorian(day, |year| year.to_string()),
        "japanese" => gregorian(day, japanese_year),
        "buddhist" => gregorian(day, |year| format!("{} BE", year + 543)),
        "minguo" => gregorian(day, |year| format!("Minguo {}", year - 1911)),
        "islamic" => of(seen(day, Hijri::new_umm_al_qura()), &HIJRI, " AH"),
        "islamic-civil" => {
            let civil = Hijri::new_tabular(
                TabularAlgorithmLeapYears::TypeII,
                TabularAlgorithmEpoch::Friday,
            );
            of(seen(day, civil), &HIJRI, " AH")
        }
        "chinese" => cyclic(day, &seen(day, ChineseTraditional::new())),
        "korean" => cyclic(day, &seen(day, KoreanTraditional::new())),
        "hebrew" => {
            let seen = seen(day, Hebrew);
            let name = match (seen.month, seen.leap_month, seen.leap_year) {
                (_, true, _) => "Adar I",
                (6, false, true) => "Adar II",
                (n, ..) => named(&HEBREW, n),
            };
            let year = year(&seen).to_string();
            month(day, &seen, name, &year)
        }
        "persian" => of(seen(day, Persian), &PERSIAN, " AP"),
        "indian" => of(seen(day, Indian), &INDIAN, " Saka"),
        "ethiopian" => of(seen(day, Ethiopian::new()), &ETHIOPIAN, " EC"),
        "coptic" => of(seen(day, Coptic), &COPTIC, " AM"),
        "julian" => of(seen(day, Julian), &MONTHS, " OS"),
        "greek" => of(seen(day, Julian), &GREEK, ""),
        "attic" => attic(day),
        "maya" => maya(day),
        _ => return None,
    })
}

/// The Gregorian month, with its year as `year` writes it.
fn gregorian(day: i64, written: impl Fn(i64) -> String) -> Month {
    let (year, month, number) = civil_from_days(day);
    let first = days_from_civil(year, month, 1);
    let name = named(&MONTHS, month as usize);
    let year_text = written(year);
    Month {
        title: format!("{name} {year_text}"),
        date: format!("{number} {name} {year_text}"),
        first,
        from: 1,
        // The 1st of next month, whichever year that is in.
        days: days_from_civil(year, month + 1, 1) - first,
    }
}

/// The year in its era: the clock is never before 1970.
fn japanese_year(year: i64) -> String {
    match year {
        2019.. => format!("Reiwa {}", year - 2018),
        1989.. => format!("Heisei {}", year - 1988),
        _ => format!("Showa {}", year - 1925),
    }
}

/// `Month 11, Fire Horse`: a month by its number and a year of the
/// cycle of sixty.
fn cyclic(day: i64, seen: &Seen) -> Month {
    let of_cycle = seen.year.cyclic().map_or(0, |c| usize::from(c.year) - 1);
    let year = format!("{} {}", ELEMENTS[of_cycle % 10 / 2], ANIMALS[of_cycle % 12]);
    let leap = if seen.leap_month { "Leap " } else { "" };
    let name = format!("{leap}Month {}", seen.month);
    Month {
        title: format!("{name}, {year}"),
        date: format!("Day {}, {name}, {year}", seen.day),
        first: day - (seen.day - 1),
        from: 1,
        days: seen.days,
    }
}

/// The calendar of ancient Athens as it is reconstructed: months from new
/// moon to new moon, the year from the first after the summer solstice.
/// The Chinese calendar has the same moons, and the solstice always in its
/// fifth month.
fn attic(day: i64) -> Month {
    let moon = |day: i64| seen(day, ChineseTraditional::new());
    let starts_year = |first: i64| {
        let before = moon(first - 1);
        before.month == 5 && !before.leap_month
    };
    let now = moon(day);
    let first = day - (now.day - 1);
    let (mut start, mut at) = (first, 0);
    while !starts_year(start) && at < 13 {
        start -= moon(start - 1).days;
        at += 1;
    }
    let (mut next, mut months) = (first + now.days, at + 1);
    while !starts_year(next) && months < 13 {
        next += moon(next).days;
        months += 1;
    }
    // The thirteenth month of a year that has one is a second Poseideon.
    let name = match (months, at) {
        (13, 6) => "Poseideon II",
        (13, 7..) => ATTIC[(at - 1) % 12],
        _ => ATTIC[at % 12],
    };
    // Years since the first Olympiad, of 776 BC.
    let since = civil_from_days(start).0 + 775;
    let year = format!("Ol. {}.{}", since / 4 + 1, since % 4 + 1);
    month(day, &now, name, &year)
}

/// The Haab' month, with the Long Count and the Tzolk'in day, by the
/// correlation most often used (584283).
fn maya(day: i64) -> Month {
    let count = day + 2_440_588 - 584_283;
    let long = [
        count / 144_000,
        count / 7_200 % 20,
        count / 360 % 20,
        count / 20 % 18,
        count % 20,
    ]
    .map(|n| n.to_string())
    .join(".");
    let haab = (count + 348) % 365;
    let (month, number) = ((haab / 20) as usize, haab % 20);
    let round = (count + 3) % 13 + 1;
    let named = TZOLKIN[((count + 19) % 20) as usize];
    Month {
        title: format!("{} {long}", HAAB[month]),
        date: format!("{long} {round} {named} {number} {}", HAAB[month]),
        first: day - number,
        // A month begins with the day it is seated.
        from: 0,
        days: if month == 18 { 5 } else { 20 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(system: &str, (y, m, d): (i64, u32, u32)) -> String {
        month_of(system, days_from_civil(y, m, d)).unwrap().date
    }

    /// Dates known from published tables and from holidays.
    #[test]
    fn the_hijri_calendar_moves_with_a_sighting_and_stays_whole() {
        let day = days_from_civil(2026, 11, 20);
        let (ours, theirs) = (hijri_date(day), hijri_date(day - 1));
        assert_eq!(hijri_shift(day, ours), Some(0));
        assert_eq!(hijri_shift(day, theirs), Some(-1));
        assert_eq!(hijri_shift(day, hijri_date(day + 2)), Some(2));
        assert_eq!(hijri_shift(day, hijri_date(day + 40)), None);
        // A day behind: today is yesterday's date, and the month began a
        // day later, so today's number in the grid is that date's.
        let plain = month_of("islamic", day - 1).unwrap();
        let moved = month_with("islamic", day, -1).unwrap();
        assert_eq!(moved.date, hijri_words(theirs.0, theirs.1, theirs.2));
        assert_eq!((moved.first, moved.days), (plain.first + 1, plain.days));
        assert_eq!(day - moved.first + moved.from, i64::from(theirs.2));
        // No other calendar moves, and none moves by nothing.
        assert_eq!(month_with("hebrew", day, -1), month_of("hebrew", day));
        assert_eq!(month_with("islamic", day, 0), month_of("islamic", day));
    }

    #[test]
    fn known_days_have_their_known_dates() {
        for (system, day, known) in [
            ("islamic", (2025, 3, 1), "1 Ramadan 1446 AH"),
            ("islamic", (2024, 7, 7), "1 Muharam 1446 AH"),
            ("chinese", (2025, 1, 29), "Day 1, Month 1, Wood Snake"),
            ("chinese", (2026, 2, 17), "Day 1, Month 1, Fire Horse"),
            ("chinese", (2025, 7, 25), "Day 1, Leap Month 6, Wood Snake"),
            ("korean", (2024, 9, 17), "Day 15, Month 8, Wood Dragon"),
            ("japanese", (2026, 12, 27), "27 December Reiwa 8"),
            ("buddhist", (2026, 4, 13), "13 April 2569 BE"),
            ("minguo", (2026, 10, 10), "10 October Minguo 115"),
            ("hebrew", (2024, 10, 3), "1 Tishri 5785"),
            ("hebrew", (2024, 3, 24), "14 Adar II 5784"),
            ("hebrew", (2025, 3, 14), "14 Adar 5785"),
            ("persian", (2025, 3, 21), "1 Farvardin 1404 AP"),
            ("indian", (2025, 3, 22), "1 Chaitra 1947 Saka"),
            ("ethiopian", (2025, 9, 11), "1 Meskerem 2018 EC"),
            ("coptic", (2025, 9, 11), "1 Thout 1742 AM"),
            ("julian", (2026, 1, 7), "25 December 2025 OS"),
            ("greek", (2026, 1, 14), "1 Ianouarios 2026"),
            ("maya", (2012, 12, 21), "13.0.0.0.0 4 Ajaw 3 K'ank'in"),
        ] {
            assert_eq!(date(system, day), known, "{system}");
        }
    }

    #[test]
    fn an_attic_year_begins_at_the_new_moon_after_the_solstice() {
        // New moon of 25 June 2025, the first after the solstice of the 21st.
        assert_eq!(date("attic", (2025, 6, 25)), "1 Hekatombaion Ol. 701.1");
        assert!(date("attic", (2025, 6, 24)).contains("Skirophorion Ol. 700.4"));
    }

    /// Four years, day by day: a month's days follow each other, and the
    /// next begins where it ends.
    #[test]
    fn months_have_no_gaps_and_no_overlaps_in_any_calendar() {
        let from = days_from_civil(2024, 1, 1);
        for system in SYSTEMS {
            let mut last = month_of(system, from).unwrap();
            for day in from + 1..from + 4 * 366 {
                let now = month_of(system, day).unwrap();
                assert!(!now.title.trim().is_empty() && !now.title.starts_with(' '));
                assert!((now.first..now.first + now.days).contains(&day), "{system}");
                assert!((5..=32).contains(&now.days), "{system}: {now:?}");
                if now.first == last.first {
                    assert_eq!(now.days, last.days, "{system}");
                    // The Maya title has the Long Count, which moves on.
                    assert!(now.title == last.title || system == "maya");
                } else {
                    assert_eq!(now.first, last.first + last.days, "{system}: {now:?}");
                }
                last = now;
            }
        }
        assert_eq!(month_of("klingon", from), None);
    }
}
