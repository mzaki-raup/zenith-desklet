//! Export Logs (DESIGN §12.4, docs/specs/settings-app.md §4.8): a zip of
//! `logs/` and `crash/` in `exports/`, for the user to attach to a bug
//! report themselves. Every line is redacted on its way in, whatever
//! `[logging] redact` says. Nothing is uploaded.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::crash::redact;

/// What to export and what to hide in it.
pub struct ExportFrom<'a> {
    /// The data folder: `logs/` and `crash/` are read from it, the zip is
    /// written to its `exports/`, and its path becomes `<data>`.
    pub data: &'a Path,
    /// The exe's folder, which becomes `<app>`.
    pub app: &'a Path,
    /// The user's profile folder, which becomes `<home>`.
    pub home: Option<&'a Path>,
    /// The date and time for the file's name: `2026-12-20-183737`.
    pub stamp: &'a str,
}

/// Writes `exports/logs-<stamp>.zip` and returns where it is. It is written
/// beside itself and renamed when whole, so a failure leaves no half-made
/// zip. Reads and compresses every log: call it off the UI thread.
pub fn export_logs(from: &ExportFrom<'_>) -> io::Result<PathBuf> {
    let exports = from.data.join("exports");
    fs::create_dir_all(&exports)?;
    let mut done = exports.join(format!("logs-{}.zip", from.stamp));
    let mut n = 2;
    while done.exists() {
        done = exports.join(format!("logs-{}-{n}.zip", from.stamp));
        n += 1;
    }
    let part = done.with_extension("zip.part");
    let written = write_zip(&part, from).and_then(|()| fs::rename(&part, &done));
    match written {
        Ok(()) => Ok(done),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn write_zip(part: &Path, from: &ExportFrom<'_>) -> io::Result<()> {
    let mut paths = vec![(from.data, "<data>"), (from.app, "<app>")];
    if let Some(home) = from.home {
        paths.push((home, "<home>"));
    }
    let mut zip = ZipWriter::new(File::create(part)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (folder, extension) in [("logs", "log"), ("crash", "txt")] {
        let dir = from.data.join(folder);
        let mut names: Vec<String> = match fs::read_dir(&dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|x| x == extension))
                .filter_map(|e| e.file_name().into_string().ok())
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        names.sort();
        for name in names {
            let bytes = fs::read(dir.join(&name))?;
            let text = redact_text(&String::from_utf8_lossy(&bytes), &paths);
            zip.start_file(format!("{folder}/{name}"), options)
                .map_err(io::Error::other)?;
            zip.write_all(text.as_bytes())?;
        }
    }
    zip.finish().map_err(io::Error::other)?;
    Ok(())
}

/// `text` with every line redacted ([`redact_line`]) and each of `paths`
/// replaced by its placeholder.
fn redact_text(text: &str, paths: &[(&Path, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        out.push_str(&redact_line(body));
        out.push_str(&line[body.len()..]);
    }
    redact(&out, paths)
}

/// One line with what DESIGN §12.4 masks: a public IP address becomes
/// `<ip>`, coordinates are rounded to one decimal, and a URL's query string
/// becomes `?<redacted>`. Private and loopback addresses stay: they say
/// nothing about where the user is.
pub fn redact_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for (n, word) in line.split(' ').enumerate() {
        if n > 0 {
            out.push(' ');
        }
        out.push_str(&coordinate(&addresses(query(word))));
    }
    pair_of_coordinates(&out)
}

/// `word` without its query string, if it has one: `?` followed by
/// something with an `=` in it.
fn query(word: &str) -> String {
    match word.split_once('?') {
        Some((before, after)) if !before.is_empty() && after.contains('=') => {
            // What closes the URL — a quote, a bracket, a comma — stays.
            let tail = after
                .rfind(|c: char| !matches!(c, '"' | '\'' | ')' | ']' | '>' | ',' | ';' | '.'))
                .map_or(after, |at| {
                    &after[at + after[at..].chars().next().map_or(1, char::len_utf8)..]
                });
            format!("{before}?<redacted>{tail}")
        }
        _ => word.to_string(),
    }
}

/// `word` with each public IPv4 or IPv6 address in it replaced by `<ip>`.
fn addresses(word: String) -> String {
    let mut out = String::with_capacity(word.len());
    let mut rest = word.as_str();
    while !rest.is_empty() {
        // The longest run that could be an address, and what is around it.
        let Some(start) = rest.find(|c: char| c.is_ascii_hexdigit() || c == ':') else {
            break;
        };
        let after = &rest[start..];
        let len = after
            .find(|c: char| !(c.is_ascii_hexdigit() || c == ':' || c == '.'))
            .unwrap_or(after.len());
        let run = after[..len].trim_end_matches(['.', ':']);
        // An IPv4 address with its port: the address alone.
        let run = match run.split_once(':') {
            Some((host, _)) if public_v4(host) => host,
            _ => run,
        };
        let boundary = !rest[..start].ends_with(|c: char| c.is_alphanumeric())
            && !after[run.len()..].starts_with(|c: char| c.is_alphanumeric());
        out.push_str(&rest[..start]);
        if boundary && (public_v4(run) || public_v6(run)) {
            out.push_str("<ip>");
        } else {
            out.push_str(run);
        }
        // An empty run (a lone `.` or `:`) still moves on by one.
        let taken = run.len().max(1).min(after.len());
        if run.is_empty() {
            out.push_str(&after[..taken]);
        }
        rest = &after[taken..];
    }
    out.push_str(rest);
    out
}

/// True for `a.b.c.d` that is routable on the internet.
fn public_v4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let mut n = [0u8; 4];
    for (part, into) in parts.iter().zip(&mut n) {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        match part.parse() {
            Ok(value) => *into = value,
            Err(_) => return false,
        }
    }
    !matches!(
        n,
        [0 | 10 | 127, ..] | [169, 254, ..] | [192, 168, ..] | [172, 16..=31, ..] | [224..=255, ..]
    )
}

/// True for an IPv6 address — eight groups, or fewer with `::` — that is
/// not loopback, link-local or a private one.
fn public_v6(text: &str) -> bool {
    if text.contains('.') || text.matches(':').count() < 2 {
        return false;
    }
    let groups: Vec<&str> = text.split(':').collect();
    let short = text.contains("::");
    if (!short && groups.len() != 8) || groups.len() > 8 || text.matches("::").count() > 1 {
        return false;
    }
    if !groups
        .iter()
        .all(|g| g.len() <= 4 && g.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return false;
    }
    let first = groups[0].to_ascii_lowercase();
    let filled = groups.iter().filter(|g| !g.is_empty()).count();
    // `::` and `::1`, fe80::/10, fc00::/7.
    !(filled <= 1 && first.is_empty()
        || first.starts_with("fe8")
        || first.starts_with("fc")
        || first.starts_with("fd"))
}

/// `word` with the number after `lat=`, `lon=` and the like rounded to one
/// decimal.
fn coordinate(word: &str) -> String {
    const KEYS: [&str; 6] = ["latitude", "longitude", "lat", "lon", "lng", "long"];
    let Some(at) = word.find(['=', ':']) else {
        return word.to_string();
    };
    let key = word[..at].trim_start_matches(['(', '[', '{', '"', '\'']);
    if !KEYS.iter().any(|k| key.eq_ignore_ascii_case(k)) {
        return word.to_string();
    }
    let value = &word[at + 1..];
    let len = decimal_len(value);
    match rounded(&value[..len]) {
        Some(short) => format!("{}{short}{}", &word[..=at], &value[len..]),
        None => word.to_string(),
    }
}

/// How much of the start of `text` is a number like `-101.6869`.
fn decimal_len(text: &str) -> usize {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let sign = usize::from(text.starts_with('-'));
    let whole = digits(&text[sign..]);
    if whole == 0 || !text[sign + whole..].starts_with('.') {
        return 0;
    }
    let fraction = digits(&text[sign + whole + 1..]);
    if fraction == 0 {
        return 0;
    }
    sign + whole + 1 + fraction
}

/// `number` to one decimal, if it has two or more and could be a latitude
/// or a longitude.
fn rounded(number: &str) -> Option<String> {
    let fraction = number.split_once('.')?.1;
    let value: f64 = number.parse().ok()?;
    (fraction.len() >= 2 && value.abs() <= 180.0).then(|| format!("{value:.1}"))
}

/// `line` with each `3.1390, 101.6869` — a latitude, a comma, a longitude,
/// both with two decimals or more — rounded to one decimal.
fn pair_of_coordinates(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit() || c == '-') {
        let before_ok = !rest[..start].ends_with(|c: char| c.is_alphanumeric() || c == '.');
        let from = &rest[start..];
        let first = decimal_len(from);
        let gap = from[first..]
            .strip_prefix(',')
            .map(|after| 1 + after.len() - after.trim_start_matches(' ').len());
        let second = gap.map_or(0, |gap| decimal_len(&from[first + gap..]));
        let pair = match gap {
            Some(gap) if before_ok && first > 0 && second > 0 => {
                let end = first + gap + second;
                let after_ok = !from[end..].starts_with(|c: char| c.is_alphanumeric() || c == '.');
                let latitude = from[..first].parse::<f64>().is_ok_and(|v| v.abs() <= 90.0);
                match (rounded(&from[..first]), rounded(&from[first + gap..end])) {
                    (Some(a), Some(b)) if after_ok && latitude => {
                        Some((format!("{a}{}{b}", &from[first..first + gap]), end))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        out.push_str(&rest[..start]);
        match pair {
            Some((short, end)) => {
                out.push_str(&short);
                rest = &from[end..];
            }
            None => {
                // Past this number, or this one character.
                let step = first.max(from.chars().next().map_or(1, char::len_utf8));
                out.push_str(&from[..step]);
                rest = &from[step..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::path::absolute(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/test-scratch"
        ))
        .unwrap()
        .join(format!("export-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_public_ip_is_masked_and_a_private_one_a_version_and_a_time_are_not() {
        assert_eq!(
            redact_line("public ip 203.0.113.7 from 8.8.8.8:443, was (1.2.3.4)"),
            "public ip <ip> from <ip>:443, was (<ip>)"
        );
        assert_eq!(
            redact_line("v6 2001:db8:85a3::8a2e:370:7334 and [2606:4700:4700::1111]:53"),
            "v6 <ip> and [<ip>]:53"
        );
        for kept in [
            "gateway 192.168.1.1, lan 10.0.0.5, 172.16.4.2, loopback 127.0.0.1 and ::1",
            "link-local fe80::1ff:fe23:4567:890a and fd12:3456:789a::1",
            "Windows 10.0.26300 egui 0.38.1 build 10.0.26300.1 at 2026-12-13T21:04:05.123+08:00",
            "mac aa:bb:cc:dd:ee:ff took 21:04:05",
            "feed: decode failed: bad face",
        ] {
            assert_eq!(redact_line(kept), kept);
        }
    }

    #[test]
    fn coordinates_are_rounded_to_one_decimal() {
        assert_eq!(
            redact_line("location 3.1390, 101.6869 (Kuala Lumpur)"),
            "location 3.1, 101.7 (Kuala Lumpur)"
        );
        assert_eq!(
            redact_line("at -33.86882,151.20929 lat=51.5074 lon=-0.1278 longitude:101.6869,"),
            "at -33.9,151.2 lat=51.5 lon=-0.1 longitude:101.7,"
        );
        // Sizes, percentages and one-decimal numbers are not coordinates.
        for kept in [
            "moved to (12.5%, 8.0%) size 300.25 x 160.75",
            "took 0.62 ms, 24 frames, load 42.25",
            "rect 120.50,900.25 scale 1.25",
        ] {
            assert_eq!(redact_line(kept), kept);
        }
    }

    #[test]
    fn a_query_string_is_cut_and_the_rest_of_the_url_kept() {
        assert_eq!(
            redact_line(
                "GET https://api.open-meteo.com/v1/forecast?latitude=3.139&longitude=101.6869 200"
            ),
            "GET https://api.open-meteo.com/v1/forecast?<redacted> 200"
        );
        assert_eq!(
            redact_line("opened \"https://example.com/feed?token=abc123\", then stopped"),
            "opened \"https://example.com/feed?<redacted>\", then stopped"
        );
        assert_eq!(
            redact_line("is this a question? yes=no"),
            "is this a question? yes=no"
        );
        assert_eq!(redact_line("what?"), "what?");
    }

    #[test]
    fn the_export_is_redacted_and_lands_in_exports() {
        let root = scratch("zip");
        let data = root.join("Zenith").join("ZenithDeskletData");
        let app = root.join("Zenith");
        let home = root.join("Users").join("Siti");
        fs::create_dir_all(data.join("logs")).unwrap();
        fs::create_dir_all(data.join("crash")).unwrap();
        fs::write(
            data.join("logs").join("activity.log"),
            format!(
                "2026-12-13T21:04:05.123+08:00 INFO  activity public ip 203.0.113.7 at 3.1390, 101.6869\r\n2026-12-13T21:04:06.000+08:00 INFO  fetch GET https://example.com/feed?token=abc123 200\r\n2026-12-13T21:04:07.000+08:00 INFO  config read {} from {} dock item {}\r\n",
                data.join("config.toml").display(),
                app.join("ZenithDesklet.exe").display(),
                home.join("Documents").join("notes.txt").display(),
            ),
        )
        .unwrap();
        fs::write(data.join("logs").join("notes.md"), "not a log").unwrap();
        fs::write(
            data.join("crash").join("2026-12-13-210400.txt"),
            "Zenith Desklet crash report\nPanic: could not reach 198.51.100.4\n",
        )
        .unwrap();
        let from = ExportFrom {
            data: &data,
            app: &app,
            home: Some(&home),
            stamp: "2026-12-13-210500",
        };
        let zip = export_logs(&from).unwrap();
        assert_eq!(zip, data.join("exports").join("logs-2026-12-13-210500.zip"));
        // A second one in the same second is another file.
        let second = export_logs(&from).unwrap();
        assert_eq!(
            second,
            data.join("exports").join("logs-2026-12-13-210500-2.zip")
        );
        let left: Vec<String> = fs::read_dir(data.join("exports"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left.len(), 2, "{left:?}");

        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let mut names: Vec<String> = archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["crash/2026-12-13-210400.txt", "logs/activity.log"]);
        let mut log = String::new();
        archive
            .by_name("logs/activity.log")
            .unwrap()
            .read_to_string(&mut log)
            .unwrap();
        assert_eq!(
            log,
            "2026-12-13T21:04:05.123+08:00 INFO  activity public ip <ip> at 3.1, 101.7\r\n2026-12-13T21:04:06.000+08:00 INFO  fetch GET https://example.com/feed?<redacted> 200\r\n2026-12-13T21:04:07.000+08:00 INFO  config read <data>\\config.toml from <app>\\ZenithDesklet.exe dock item <home>\\Documents\\notes.txt\r\n"
        );
        let mut crash = String::new();
        archive
            .by_name("crash/2026-12-13-210400.txt")
            .unwrap()
            .read_to_string(&mut crash)
            .unwrap();
        assert!(crash.contains("could not reach <ip>"), "{crash}");
    }

    #[test]
    fn a_failed_export_leaves_no_half_written_file() {
        let data = scratch("fail");
        fs::create_dir_all(data.join("logs")).unwrap();
        fs::write(data.join("logs").join("activity.log"), "a line\n").unwrap();
        // A folder where a log should be: it can't be read as a file.
        fs::create_dir_all(data.join("logs").join("broken.log")).unwrap();
        let from = ExportFrom {
            data: &data,
            app: Path::new("C:\\nowhere"),
            home: None,
            stamp: "2026-12-13-210500",
        };
        assert!(export_logs(&from).is_err());
        let left: Vec<_> = fs::read_dir(data.join("exports")).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
    }
}
