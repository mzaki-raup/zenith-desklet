//! What survives a restart besides `config.toml` and `layout.toml`
//! (DESIGN §11.2): the last values the widgets showed (`values.bin`), the
//! copy of both files from a run that stayed up (`last-good/`), and when a
//! change is due on disk.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::value::{Key, Value};

/// The folder under the data folder all of this lives in.
pub const SESSION_FOLDER: &str = "session";
pub const VALUES_FILE: &str = "values.bin";
pub const LAST_GOOD_FOLDER: &str = "last-good";

/// `values.bin` starts with this; another version is another file to us.
const MAGIC: &[u8; 4] = b"ZDV1";
/// Magic, the body's length and its checksum.
const HEADER: usize = 4 + 4 + 8;
/// Nothing Zenith writes comes near these; a file past them is not ours.
const MAX_FILE: u64 = 1024 * 1024;
const MAX_KEY: usize = 256;
const MAX_TEXT: usize = 4096;
const MAX_SERIES: usize = 4096;

const NUMBER: u8 = 1;
const PERCENT: u8 = 2;
const TEXT: u8 = 3;
const SERIES: u8 = 4;

/// What `values.bin` held.
#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    /// When it was written, in milliseconds since 1970-01-01 UTC.
    pub saved_unix_ms: i64,
    pub values: Vec<(Key, Value)>,
}

/// `values` as the bytes of a `values.bin` (ADR-028). Numbers, percentages,
/// text and series are kept; a time is not (an old time is wrong, not
/// stale), nor a picture, a record or "unavailable".
pub fn encode(saved_unix_ms: i64, values: &[(Key, Value)]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4096);
    body.extend_from_slice(&saved_unix_ms.to_le_bytes());
    let count_at = body.len();
    body.extend_from_slice(&0u32.to_le_bytes());
    let mut count = 0u32;
    for (key, value) in values {
        if key.len() > MAX_KEY {
            continue;
        }
        let entry_at = body.len();
        body.extend_from_slice(&(key.len() as u16).to_le_bytes());
        body.extend_from_slice(key.as_bytes());
        match value {
            Value::Number(n) if n.is_finite() => {
                body.push(NUMBER);
                body.extend_from_slice(&n.to_le_bytes());
            }
            Value::Percent(p) if p.is_finite() => {
                body.push(PERCENT);
                body.extend_from_slice(&p.to_le_bytes());
            }
            Value::Text(text) if text.len() <= MAX_TEXT => {
                body.push(TEXT);
                body.extend_from_slice(&(text.len() as u32).to_le_bytes());
                body.extend_from_slice(text.as_bytes());
            }
            Value::Series(series)
                if series.len() <= MAX_SERIES && series.iter().all(|v| v.is_finite()) =>
            {
                body.push(SERIES);
                body.extend_from_slice(&(series.len() as u32).to_le_bytes());
                for v in series.iter() {
                    body.extend_from_slice(&v.to_le_bytes());
                }
            }
            _ => {
                body.truncate(entry_at);
                continue;
            }
        }
        count += 1;
    }
    body[count_at..count_at + 4].copy_from_slice(&count.to_le_bytes());
    let mut bytes = Vec::with_capacity(HEADER + body.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&checksum(&body).to_le_bytes());
    bytes.extend_from_slice(&body);
    bytes
}

/// What `bytes` holds, or why they are not a `values.bin` Zenith wrote
/// whole.
pub fn decode(bytes: &[u8]) -> Result<Values, &'static str> {
    let mut header = Cursor(bytes);
    if header.take(4) != Some(MAGIC) {
        return Err("it does not start as a values file does");
    }
    let length = header.u32().ok_or("it is cut short")? as usize;
    let sum = header.u64().ok_or("it is cut short")?;
    let body = header.0;
    if body.len() != length {
        return Err("it is not as long as it says");
    }
    if checksum(body) != sum {
        return Err("its checksum is wrong");
    }
    read_body(body).ok_or("what it holds can't be read")
}

fn read_body(body: &[u8]) -> Option<Values> {
    let mut at = Cursor(body);
    let saved_unix_ms = i64::from_le_bytes(at.take(8)?.try_into().ok()?);
    let count = at.u32()?;
    let mut values = Vec::new();
    for _ in 0..count {
        let key_len = usize::from(u16::from_le_bytes(at.take(2)?.try_into().ok()?));
        if key_len > MAX_KEY {
            return None;
        }
        let key = Key::from(std::str::from_utf8(at.take(key_len)?).ok()?);
        let value = match at.take(1)?[0] {
            NUMBER => Value::Number(finite(f64::from_le_bytes(at.take(8)?.try_into().ok()?))?),
            PERCENT => Value::Percent(at.f32()?),
            TEXT => {
                let len = at.u32()? as usize;
                if len > MAX_TEXT {
                    return None;
                }
                Value::Text(Arc::from(std::str::from_utf8(at.take(len)?).ok()?))
            }
            SERIES => {
                let len = at.u32()? as usize;
                if len > MAX_SERIES {
                    return None;
                }
                let mut series = Vec::with_capacity(len);
                for _ in 0..len {
                    series.push(at.f32()?);
                }
                Value::Series(series.into())
            }
            _ => return None,
        };
        values.push((key, value));
    }
    at.0.is_empty().then_some(Values {
        saved_unix_ms,
        values,
    })
}

fn finite(n: f64) -> Option<f64> {
    n.is_finite().then_some(n)
}

/// The rest of a file being read.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(taken)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn f32(&mut self) -> Option<f32> {
        let v = f32::from_le_bytes(self.take(4)?.try_into().ok()?);
        v.is_finite().then_some(v)
    }
}

/// FNV-1a, 64 bits: enough to tell a file cut short or scribbled on from
/// one written whole. Not a defence against anyone.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Writes `values` to `path` whole or not at all: a file beside it first,
/// then a rename over it.
pub fn save_values(path: &Path, saved_unix_ms: i64, values: &[(Key, Value)]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let tmp = path.with_extension("bin.tmp");
    std::fs::write(&tmp, encode(saved_unix_ms, values))?;
    std::fs::rename(&tmp, path)
}

/// The values in `path`; `None` if there is no such file. A file that is
/// damaged, too large or not ours is an error to log and carry on from:
/// the widgets start empty, as they would on a first run.
pub fn load_values(path: &Path) -> Result<Option<Values>, String> {
    let size = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if size > MAX_FILE {
        return Err(format!("it is {size} bytes, more than Zenith writes"));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    decode(&bytes).map(Some).map_err(str::to_owned)
}

/// Copies `file` into `folder` under its own name, whole or not at all.
/// A file that is not there is nothing to keep.
pub fn keep_last_good(file: &Path, folder: &Path) -> io::Result<()> {
    let Some(name) = file.file_name() else {
        return Ok(());
    };
    if !file.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(folder)?;
    let to = folder.join(name);
    let tmp = to.with_extension("toml.tmp");
    std::fs::copy(file, &tmp)?;
    std::fs::rename(&tmp, to)
}

/// `session/state.toml`: how the host last ended, and when the user was last
/// told it had been restarted (DESIGN §11.2, §11.3).
pub const STATE_FILE: &str = "state.toml";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The host last exited on purpose (tray Exit, logoff).
    pub clean_exit: bool,
    /// When the restart notice was last shown, ms since 1970 UTC.
    pub restart_notice_ms: Option<i64>,
}

/// The state in `path`. A missing or damaged file is the default: this is
/// Zenith's own bookkeeping, not settings.
pub fn load_state(path: &Path) -> State {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut state = State::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "clean_exit" => state.clean_exit = value.trim() == "true",
            "restart_notice" => state.restart_notice_ms = value.trim().parse().ok(),
            _ => {}
        }
    }
    state
}

/// Writes `state` to `path` whole or not at all.
pub fn save_state(path: &Path, state: &State) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut text = format!("clean_exit = {}\n", state.clean_exit);
    if let Some(ms) = state.restart_notice_ms {
        text.push_str(&format!("restart_notice = {ms}\n"));
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// When changes are due on disk: once they have stopped for `quiet`, and
/// no later than `longest` after the first, however long they keep coming.
#[derive(Debug)]
pub struct Debounce {
    quiet: Duration,
    longest: Duration,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Debounce {
    pub fn new(quiet: Duration, longest: Duration) -> Self {
        Self {
            quiet,
            longest,
            first: None,
            last: None,
        }
    }

    /// Something changed at `now`.
    pub fn changed(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// When the waiting changes are to be written, if there are any.
    pub fn due(&self) -> Option<Instant> {
        Some((self.last? + self.quiet).min(self.first? + self.longest))
    }

    /// Whether to write at `now`; saying yes forgets the changes.
    pub fn take(&mut self, now: Instant) -> bool {
        if self.due().is_some_and(|due| now >= due) {
            self.first = None;
            self.last = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zenith-session-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_state_round_trips_and_a_damaged_one_is_the_default() {
        let dir = folder("state");
        let file = dir.join(SESSION_FOLDER).join(STATE_FILE);
        assert_eq!(load_state(&file), State::default());
        let state = State {
            clean_exit: true,
            restart_notice_ms: Some(1_766_000_000_000),
        };
        save_state(&file, &state).unwrap();
        assert_eq!(load_state(&file), state);
        assert!(!file.with_extension("toml.tmp").exists());
        std::fs::write(&file, "clean_exit = maybe\nrestart_notice = soon\n").unwrap();
        assert_eq!(load_state(&file), State::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn sample() -> Vec<(Key, Value)> {
        vec![
            (Key::from("cpu.total"), Value::Percent(0.37)),
            (Key::from("network.down"), Value::Number(1_250_000.5)),
            (Key::from("disks.letters"), Value::Text(Arc::from("C D"))),
            (
                Key::from("cpu.history"),
                Value::Series(vec![0.1, 0.25, 0.9].into()),
            ),
        ]
    }

    #[test]
    fn values_are_read_back_as_they_were_saved_and_land_in_the_session_folder() {
        let dir = folder("round-trip");
        let path = dir.join(SESSION_FOLDER).join(VALUES_FILE);
        save_values(&path, 1_797_555_907_000, &sample()).unwrap();
        assert!(path.is_file());
        // Nothing beside it: the file written first was renamed over it.
        let names: Vec<_> = std::fs::read_dir(dir.join(SESSION_FOLDER))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [VALUES_FILE]);
        let read = load_values(&path).unwrap().unwrap();
        assert_eq!(read.saved_unix_ms, 1_797_555_907_000);
        assert_eq!(read.values, sample());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_time_an_unavailable_and_a_number_that_is_not_one_are_left_out() {
        let mut values = sample();
        values.push((
            Key::from("time.now"),
            Value::Time(crate::value::Time {
                unix_ms: 5,
                offset_minutes: 0,
            }),
        ));
        values.push((Key::from("gpu.load"), Value::Unavailable(Arc::from("none"))));
        values.push((Key::from("cpu.temp"), Value::Number(f64::NAN)));
        // Log lines are never written to disk (docs/specs/log-scroller.md §7).
        values.push((
            Key::from("log.log-scroller#1"),
            Value::Table(Arc::new(crate::value::Table::default())),
        ));
        assert_eq!(decode(&encode(7, &values)).unwrap().values, sample());
    }

    #[test]
    fn no_file_is_nothing_to_restore() {
        let dir = folder("none");
        assert_eq!(load_values(&dir.join(VALUES_FILE)), Ok(None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_file_is_an_error_and_never_a_panic() {
        let good = encode(7, &sample());
        assert!(decode(&good).is_ok());
        // Cut short anywhere.
        for len in 0..good.len() {
            assert!(decode(&good[..len]).is_err(), "cut to {len}");
        }
        // Any one byte changed.
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x40;
            assert!(decode(&bad).is_err(), "byte {at}");
        }
        assert_eq!(
            decode(b"not ours at all"),
            Err("it does not start as a values file does")
        );
        let dir = folder("damaged");
        let path = dir.join(VALUES_FILE);
        std::fs::write(&path, &good[..good.len() - 3]).unwrap();
        assert_eq!(
            load_values(&path),
            Err("it is not as long as it says".to_owned())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_body_that_lies_about_its_lengths_is_refused_with_a_right_checksum() {
        // One entry claiming a series longer than the file.
        let mut body = Vec::new();
        body.extend_from_slice(&7i64.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.push(b'k');
        body.push(SERIES);
        body.extend_from_slice(&u32::MAX.to_le_bytes());
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&checksum(&body).to_le_bytes());
        bytes.extend_from_slice(&body);
        assert_eq!(decode(&bytes), Err("what it holds can't be read"));
    }

    #[test]
    fn last_good_is_a_copy_under_the_same_name() {
        let dir = folder("last-good");
        let file = dir.join("layout.toml");
        std::fs::write(&file, "# mine\n").unwrap();
        let kept = dir.join(SESSION_FOLDER).join(LAST_GOOD_FOLDER);
        keep_last_good(&file, &kept).unwrap();
        assert_eq!(
            std::fs::read_to_string(kept.join("layout.toml")).unwrap(),
            "# mine\n"
        );
        // A second time replaces it; a file that isn't there is left out.
        std::fs::write(&file, "# newer\n").unwrap();
        keep_last_good(&file, &kept).unwrap();
        keep_last_good(&dir.join("config.toml"), &kept).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&kept)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["layout.toml"]);
        assert_eq!(
            std::fs::read_to_string(kept.join("layout.toml")).unwrap(),
            "# newer\n"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changes_are_written_once_they_stop_and_within_the_longest_wait() {
        let ms = Duration::from_millis;
        let start = Instant::now();
        let mut debounce = Debounce::new(ms(400), ms(900));
        assert_eq!(debounce.due(), None);
        assert!(!debounce.take(start));

        // One change: written after the quiet time, once.
        debounce.changed(start);
        assert_eq!(debounce.due(), Some(start + ms(400)));
        assert!(!debounce.take(start + ms(399)));
        assert!(debounce.take(start + ms(400)));
        assert!(!debounce.take(start + ms(2000)));

        // Changes that keep coming (a drag): each puts the write off, but
        // never past the longest wait from the first.
        for step in 0..9 {
            debounce.changed(start + ms(3000 + step * 100));
            assert!(!debounce.take(start + ms(3000 + step * 100)));
        }
        assert_eq!(debounce.due(), Some(start + ms(3900)));
        assert!(debounce.take(start + ms(3900)));
        assert_eq!(debounce.due(), None);
    }
}
