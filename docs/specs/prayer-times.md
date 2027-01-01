# Prayer Times

**Status:** built, not yet tried in the running app (FEAT-0104) · **Milestone:** M4 · **Design:**
[DESIGN §7.4](../DESIGN.md#74-prayer-times-sources-and-fallback), ADR-016

## 1. What it is

A widget with today's prayer times for one place, the next one with how
long until it, and where the times came from. Inside Malaysia the times are
JAKIM's own for the place's zone; anywhere else, or when JAKIM's cannot be
had, they are worked out from the sun. No sound, ever. The Calendar shows
JAKIM's Hijri date when JAKIM is the source.

## 2. Decisions already made

The owner's, in DESIGN §7.4: the JAKIM method and Shafi'i Asr at first; no
audio; JAKIM e-Solat inside Malaysia with the fallback order; nothing of
JAKIM's times bundled (2026-12-31), so step 4 of the order finds nothing.

Made while building, for the owner to overrule:

- **The calculation is Zenith's own** (`prayer/calc.rs`), not a crate: the
  standard algorithm is some two hundred lines, DESIGN §7 has Sunrise,
  Sunset and Moon share it, and it is held to JAKIM's published tables by a
  test. OmniToaster uses the `adhan` crate; adding it here would be a new
  dependency for the same figures.
- **The zone list and its towns are OmniToaster's two files**, copied as
  they are: JAKIM's sixty zones as its e-Solat page lists them, and 208
  towns from GeoNames (CC BY 4.0, credited in the README). They are names
  and places, not times.
- **One request is the current month**: `period=month`, a plain GET. The
  dated form is a POST and is what fails across 31 December; the month
  form cannot cross it.

## 3. Places and zones

An instance shows the shared place of Data & Privacy, a town of its own
(as the Weather does, [weather.md](weather.md) §3), or a JAKIM zone picked
from the list. A place is in the zone of the nearest of the zones' towns,
if that is within 120 km; further, it is not in Malaysia. Near a border
the nearest town can be the neighbour's, so the widget always names its
zone, and the zone can be picked by hand. A picked zone needs no
coordinates for JAKIM's times; when they must be worked out, its first
town stands for it. One zone (SWK09) has no town that could be placed: it
can be picked, never detected, and has no worked-out times.

## 4. JAKIM e-Solat

`https://www.e-solat.gov.my/index.php?r=esolatApi/takwimsolat&period=month&zone=<code>`
through the fetcher ([network.md](network.md)), as the service `prayer`
with its own switch on Data & Privacy. It is not a documented service:

- The answer must be JSON whatever it calls itself, at most 256 KB, with
  `status` `OK!` and `prayerTime` a list. `NO_RECORD!` is "nothing for that
  zone", not a failure to try again soon.
- A day needs its `date` (`01-Nov-2026`, the month in Malay or English), its
  `hijri` (`1448-05-21`) and all eight times (`HH:MM:SS` or `HH:MM`), in
  rising order. A day that is not right is set aside whole; the others
  stay. An answer without today is a miss.
- The times are Malaysia's clock, wherever the PC is.
- The recorded answers under `prayer_fixtures/` are OmniToaster's captures
  of 2026-11-20, kept as sent.

## 5. Worked out from the sun

`calc::day(date, latitude, longitude, setup)` gives the eight times of a
day to the nearest minute, or nothing for one the sun does not make there.

| Method | Fajr | Isha |
|---|---|---|
| `jakim` (at first) | 18.0° | 18.0° |
| `mwl` | 18.0° | 17.0° |
| `isna` | 15.0° | 15.0° |
| `egypt` | 19.5° | 17.5° |
| `umm-al-qura` | 18.5° | 90 minutes after Maghrib |
| `karachi` | 18.0° | 18.0° |
| `kemenag`, `singapore` | 20.0° | 18.0° |

Asr is Shafi'i (a shadow as long as its thing, over its noon length) or
Hanafi (twice). Imsak is ten minutes before Fajr and Dhuha twenty-five
after sunrise. Where the night never gets dark enough, the rule picked
gives Fajr and Isha — Middle of the Night, One Seventh of the Night, or
by the Angle (a sixtieth of the night a degree) — and with None they are
missing. Where the sun does not rise or set, only what it still makes is
shown.

## 6. The order of sources

One function, the only place it lives, each step logged (DESIGN §7.4):
kept and fresh → asked now → kept but old → bundled (nothing) → worked out
→ the last known, marked. The widget always says which: "JAKIM e-Solat",
"JAKIM (fetched <date>)", "Calculated", "Calculated (fallback)" or "Last
known times". Under it stands the zone's code, and "approximate" beside it
for worked-out times inside Malaysia.

- Kept and fresh is a file of this zone and month under `cache/prayer/`
  (`<ZONE>-<year>-<month>.json`, JAKIM's answer as it was sent) written
  less than 30 days ago, with today in it.
- JAKIM is asked when that is missing, and after a miss not again for 15
  minutes. With the `prayer` service switched off nobody is asked and the
  order goes on.
- Worked out needs a spot: the picked zone's first town, else the place.
  With none (zone SWK09 and no place) the widget says its times are
  unavailable, and one `error` line a day says so.

## 7. Tests

- JAKIM's angles within three minutes of JAKIM's own published page for
  three zones and five days each (`jakim_reference.csv`).
- Every method at four places: the day in order, Hanafi Asr later.
- The high-latitude rules at Stockholm and Svalbard at midsummer.
- The recorded months read whole and as the portal showed them; each rule
  of the reader against a hand-made sample; what is no list of days.
- The sixty zones; a place to its zone, or not in Malaysia.

- The provider against a local server and the recorded month: asked once,
  kept where it should be and nowhere else, then read from there with the
  network gone; the next prayer and the one whose time has come through a
  day, and tomorrow's Fajr after Isha; a file kept forty days ago is said
  to be old; a broken service is worked out for and not asked again for a
  quarter of an hour; a place in Kuala Lumpur is its zone's; a place in
  London asks nobody.
- The Calendar with a kept month and without one; the Hijri calendar moved
  by a day stays whole.
- Golden images of the widget, with its values and without.

## 8. The provider, the widget and the Calendar

**Provider** `prayer`, one for each thing asked (zone, place to a hundredth
of a degree, method, Asr, high-latitude rule, source), shared by the widgets
that ask the same; sampled each second on the worker pool, for the
countdown. A day's times are found once and kept in memory: the file is
not read again, and nobody is asked again, until the day turns or a miss
may be tried again. Its values, each
after `prayer.` in a widget file:

| Key | Value |
|---|---|
| `imsak` `fajr` `syuruk` `dhuha` `dhuhr` `asr` `maghrib` `isha` | Today's times, on the PC's clock; unavailable for one there isn't |
| `next`, `next_at`, `next_in` | The next of the five prayers, its time, and "in 2 h 5 min"; after Isha tomorrow's Fajr, which on a month's last day is today's a day on |
| `countdown`, `progress` | The wait as a clock, `02:31:05`, and how far it has come since the prayer before, 0 to 1 |
| `up.fajr` … `up.isha` | 1 for the one that is next, 0 for the others |
| `areas.0` `areas.1` `areas.2` | Every place of the zone, as JAKIM lists them, on three lines of some forty letters |
| `now` | The prayer whose time has come (`dhuhr`), or nothing; Fajr's ends at sunrise |
| `on.fajr` … `on.isha` | 1 for that one, 0 for the others |
| `source`, `zone` | The two lines of §6 |
| `hijri` | The Hijri date in words: JAKIM's with JAKIM's times, else Umm al-Qura's |

**Widget** (280 × 424, on four cards, CR-0019; owner, 2026-12-31: a mosque, the next prayer
highlighted, a countdown, the date and the time, every place of the zone):
a mosque icon and the title; today's date in full (`31 December 2026`) and
the time now; the Hijri
date; the next prayer and its time; the countdown in LCD digits over a bar
of how far the wait has come; the five prayers, the next one with its mark
lit and its line in the `warn` colour; the zone's code, the source, and
the zone's places. It makes no sound.

| Setting | |
|---|---|
| Use My Location, Name, Coordinates | The place, as the Weather's ([weather.md](weather.md) §3) |
| JAKIM Zone | By the Place, or one of the sixty picked by hand, each with its state, its code and all its places; a picked zone wins over the place |
| Source | Automatic, JAKIM e-Solat, Calculated |
| Method, Asr, High Latitudes | For worked-out times: §5 |
| Date and Clock, Hijri Date | The lines under the heading |
| Countdown, LCD Countdown | The countdown and its bar; without it "in 2 h 5 min" |
| Imsak, Syuruk and Dhuha | The three other times in the list; off at first |
| Source and Zone, Places of the Zone | The lines at the foot |

With neither a zone nor a place the widget says "Set a place in Settings,
Data & Privacy" and nobody is asked.

**Calendar.** While a month of JAKIM's is kept under `cache/prayer/` (any
zone: the date is one for all Malaysia), the Calendar's `islamic` calendar
follows JAKIM's Hijri date for today: the Umm al-Qura calendar moved by the
day or two the sighting differs, so the grid, today's mark and the date
agree. A difference of more than two days is taken for a mistake and
ignored. The Calendar asks nobody itself; without a kept month it is Umm
al-Qura's, as before. It does not say which of the two it shows.
