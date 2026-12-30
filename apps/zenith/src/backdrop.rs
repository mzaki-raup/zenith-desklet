//! The `backdrop` thread (docs/specs/settings-app.md §4.3, ADR-021): it
//! makes each widget's acrylic, Mica or picture panel off the UI thread —
//! the wallpaper behind it or the user's picture, then blurred or covered
//! and tinted by `zenith-render` — and publishes it on the bus under
//! [`key`], where the widget reads it and redraws its static layer. Only
//! the newest job for a widget is done; a widget dragged three times while
//! one crop is made is cropped once more, where it ended.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

use zenith_core::bus::Bus;
use zenith_core::config::{BackdropArea, WALLPAPERS};
use zenith_core::palette::{self, PictureColours};
use zenith_core::value::{ImageRef, Key, Value};
use zenith_platform_win::widget::PxRect;
use zenith_platform_win::{image, wallpaper, widget};
use zenith_render::backdrop::{self, Material};

/// Jobs waiting; more are coalesced on the thread, so this fills only if
/// the thread is stuck.
const QUEUE: usize = 64;

/// What one widget's panel is to be made of.
#[derive(Clone, Debug)]
pub enum Source {
    /// The wallpaper behind the widget: Windows' own, or the user's
    /// backdrop picture (FEAT-0038) when there is one.
    Wallpaper(Material, Option<(PathBuf, BackdropArea)>),
    Picture(PathBuf),
    /// No picture, only how bright that wallpaper is behind a Solid panel
    /// (CR-0014), published as a number.
    Brightness(Option<(PathBuf, BackdropArea)>),
}

#[derive(Clone, Debug)]
pub struct Job {
    /// The instance id (`clock#1`).
    pub id: String,
    pub source: Source,
    /// Where the widget is, in physical pixels: its size is the panel's.
    pub rect: PxRect,
    pub scale: f32,
    /// The `bg` token, the tint.
    pub panel: tiny_skia::Color,
}

/// What the thread is asked for.
enum Ask {
    Panel(Job),
    /// The colours of this picture, or of Windows' wallpaper.
    Colours(Option<PathBuf>),
}

/// The bus key the backdrop's colours are published under. The session keeps
/// it, so the next start begins in them.
const COLOURS: &str = "zenith.backdrop-colours";

/// The colours last found, by this run or the one before.
pub fn colours(bus: &Bus) -> Option<PictureColours> {
    match bus.get(COLOURS)? {
        Value::Text(text) => PictureColours::parse(&text),
        _ => None,
    }
}

/// Finds the colours of `picture`, or of Windows' wallpaper. One of greys
/// or one that can't be read leaves those there are.
fn find_colours(picture: Option<&Path>, bus: &Bus) {
    match wallpaper::sample(picture).map(|rgba| palette::colours_of(&rgba)) {
        Ok(Some(found)) => {
            bus.publish(vec![(COLOURS.into(), Value::Text(found.to_text().into()))]);
            widget::notify_settings();
        }
        Ok(None) => {
            tracing::info!(target: "render", "the backdrop has no strong colour; the accent stays");
        }
        Err(e) => {
            tracing::warn!(target: "render", "the backdrop's colours could not be read: {e}");
        }
    }
}

/// The bus key a widget's panel picture is published under.
pub fn key(id: &str) -> Key {
    Key::from(format!("zenith.backdrop.{id}"))
}

/// What the user is told when a panel can't be made, beside the widget's
/// Background in Settings.
pub const WALLPAPER_NOTE: &str = "Wallpaper could not be read — showing a translucent panel";
pub const PICTURE_NOTE: &str = "The picture could not be used — showing a translucent panel";
pub const NO_PICTURE: &str = "No picture chosen yet — showing a translucent panel";
pub const BACKDROP_NOTE: &str =
    "Your backdrop picture could not be read — showing a translucent panel";

/// The thread's front: the UI thread hands it jobs and never waits.
pub struct Backdrops {
    jobs: Option<SyncSender<Ask>>,
    /// Set when a note for Settings appeared or went; the host sends its
    /// state again.
    pub notes_changed: Arc<AtomicBool>,
}

impl Backdrops {
    /// Starts the thread, which publishes on `bus`. Without a thread every
    /// panel stays the solid one, logged.
    pub fn start(bus: Arc<Bus>) -> Self {
        let (tx, rx) = sync_channel(QUEUE);
        let notes_changed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&notes_changed);
        let jobs = std::thread::Builder::new()
            .name("backdrop".into())
            .spawn(move || serve(&rx, &bus, &flag))
            .map_err(|e| {
                tracing::error!(target: "render", "the backdrop thread could not start: {e}; panels stay solid");
            })
            .ok()
            .map(|_| tx);
        Self {
            jobs,
            notes_changed,
        }
    }

    /// Asks for the colours of `picture`, or of Windows' wallpaper;
    /// [`colours`] has them, and the host is told.
    pub fn request_colours(&self, picture: Option<PathBuf>) {
        if let Some(jobs) = &self.jobs
            && jobs.try_send(Ask::Colours(picture)).is_err()
        {
            tracing::warn!(target: "render", "the backdrop's colours stay: the thread is behind");
        }
    }

    /// Asks for `job`'s panel; a later job for the same widget replaces it.
    pub fn request(&self, job: Job) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        if let Err(TrySendError::Full(Ask::Panel(job))) = jobs.try_send(Ask::Panel(job)) {
            tracing::warn!(target: "render", "backdrop for {} dropped: the thread is behind", job.id);
        }
    }
}

fn serve(jobs: &Receiver<Ask>, bus: &Bus, notes_changed: &AtomicBool) {
    // Whether each widget's last panel failed, to tell Settings when that
    // changes.
    let mut failed: BTreeMap<String, bool> = BTreeMap::new();
    while let Ok(first) = jobs.recv() {
        let mut newest = BTreeMap::new();
        let mut colours = None;
        for ask in std::iter::once(first).chain(std::iter::from_fn(|| jobs.try_recv().ok())) {
            match ask {
                Ask::Panel(job) => drop(newest.insert(job.id.clone(), job)),
                Ask::Colours(picture) => colours = Some(picture),
            }
        }
        if let Some(picture) = colours {
            find_colours(picture.as_deref(), bus);
        }
        for (id, job) in newest {
            let started = std::time::Instant::now();
            let value = make(&job);
            let now_failed = matches!(&value, Value::Unavailable(note) if !note.is_empty());
            if failed.insert(id.clone(), now_failed).unwrap_or(false) != now_failed {
                notes_changed.store(true, Ordering::Release);
                widget::notify_settings();
            }
            tracing::debug!(
                target: "render",
                "backdrop for {id} made in {} ms", started.elapsed().as_millis()
            );
            bus.publish(vec![(key(&id), value)]);
        }
    }
}

/// The panel picture for `job`, or why there is none.
fn make(job: &Job) -> Value {
    if let Source::Brightness(picture) = &job.source {
        let picture = picture.as_ref().map(|(p, a)| (p.as_path(), *a));
        return match wallpaper::behind(job.rect, picture) {
            Ok(crop) => Value::Number(backdrop::light_parts(&crop.rgba).into()),
            Err(e) => {
                // The panel is as the theme has it, which is no failure.
                tracing::debug!(target: "render", "wallpaper behind {}: {e}", job.id);
                Value::Unavailable("".into())
            }
        };
    }
    let (width, height) = (
        (job.rect.right - job.rect.left).max(0) as u32,
        (job.rect.bottom - job.rect.top).max(0) as u32,
    );
    let made = match &job.source {
        Source::Wallpaper(material, picture) => {
            match wallpaper::behind(job.rect, picture.as_ref().map(|(p, a)| (p.as_path(), *a))) {
                Ok(mut crop) => {
                    backdrop::material(
                        &mut crop.rgba,
                        crop.width,
                        crop.height,
                        job.scale,
                        job.panel,
                        *material,
                        picture.is_some(),
                    );
                    Ok((crop.width, crop.height, crop.rgba))
                }
                Err(e) if picture.is_some() => Err((BACKDROP_NOTE, e.to_string())),
                Err(e) => Err((WALLPAPER_NOTE, e.to_string())),
            }
        }
        // Answered above.
        Source::Brightness(_) => return Value::Unavailable("".into()),
        Source::Picture(path) => image::read_chosen(path)
            .and_then(|bytes| image::decode_chosen(&bytes))
            .map_err(|e| (PICTURE_NOTE, e.to_string()))
            .and_then(|(decoded, _)| {
                let picture = ImageRef::new(decoded.width, decoded.height, Arc::from(decoded.rgba))
                    .ok_or((PICTURE_NOTE, "the picture has no pixels".to_string()))?;
                backdrop::cover(&picture, width, height, job.panel)
                    .map(|rgba| (width, height, rgba))
                    .ok_or((PICTURE_NOTE, "the widget has no size yet".to_string()))
            }),
    };
    match made.map(|(w, h, rgba)| ImageRef::new(w, h, Arc::from(rgba))) {
        Ok(Some(picture)) => Value::Image(Arc::new(picture)),
        Ok(None) => Value::Unavailable(Arc::from(WALLPAPER_NOTE)),
        Err((note, why)) => {
            // Logged here once per failure; the widget shows a translucent
            // panel and Settings shows the note.
            tracing::warn!(target: "render", "backdrop for {}: {why}", job.id);
            Value::Unavailable(Arc::from(note))
        }
    }
}

/// Checks the picture at `source` — its size, its first bytes (never its
/// name) and its pixels, by decoding it — and copies it into the data
/// folder's [`WALLPAPERS`] as the backdrop, removing the one before. One
/// that has to be shrunk, or whose file is larger than one in the data
/// folder may be, is kept as a smaller JPEG: it is read again for every
/// panel. The path to store, relative to `data`; or what to tell the user, with
/// nothing changed. Blocks: call it from a worker thread.
pub fn import(data: &Path, source: &Path) -> Result<String, String> {
    let refused = |why: String| format!("That picture can't be used: {why}");
    let mut bytes = image::read_chosen(source).map_err(|e| refused(e.to_string()))?;
    let (picture, shrunk) = image::decode_chosen(&bytes).map_err(|e| refused(e.to_string()))?;
    let mut called = source.to_owned();
    if shrunk || bytes.len() as u64 > image::MAX_FILE_BYTES {
        bytes = image::encode_jpeg(&picture).map_err(|e| refused(e.to_string()))?;
        called.set_extension("jpg");
        let (w, h) = (picture.width, picture.height);
        tracing::info!(target: "config", "a large backdrop picture is kept as a JPEG of {w} x {h}");
    }
    let name = called
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| zenith_core::config::is_backdrop_picture(&format!("{WALLPAPERS}/{name}")))
        .ok_or_else(|| refused("its name can't be used".into()))?;
    let folder = data.join(WALLPAPERS);
    let failed =
        |e: std::io::Error| format!("The picture could not be copied into {WALLPAPERS}: {e}");
    std::fs::create_dir_all(&folder).map_err(failed)?;
    // Written beside the old one first, so a failed copy leaves it as it was.
    let part = folder.join(".importing");
    std::fs::write(&part, &bytes).map_err(failed)?;
    for entry in std::fs::read_dir(&folder).map_err(failed)?.flatten() {
        let path = entry.path();
        if path != part && path.is_file() {
            std::fs::remove_file(&path).map_err(failed)?;
        }
    }
    std::fs::rename(&part, folder.join(&name)).map_err(failed)?;
    tracing::info!(target: "config", "backdrop picture copied in as {WALLPAPERS}/{name}");
    Ok(format!("{WALLPAPERS}/{name}"))
}

/// The desktop backdrop ([`desktop`]): where it goes on the screen and its
/// premultiplied RGBA pixels, or why it couldn't be made.
pub type DesktopPicture = Result<(PxRect, Vec<u8>), String>;

/// The backdrop `picture` across every monitor, filling `area` of each as
/// Windows' Fill does, as one picture covering them all; where none is —
/// between monitors, or for the work area under a taskbar that reserves
/// its space — it is clear. Blocks: call it from a worker thread.
pub fn desktop(picture: &Path, area: BackdropArea, monitors: &[widget::Monitor]) -> DesktopPicture {
    let mut pieces = Vec::with_capacity(monitors.len());
    for monitor in monitors {
        let rect = match area {
            BackdropArea::Work => monitor.work,
            BackdropArea::Screen => monitor.full,
        };
        let crop = wallpaper::behind(rect, Some((picture, area))).map_err(|e| e.to_string())?;
        pieces.push((rect, crop.rgba));
    }
    compose(&pieces).ok_or_else(|| "there is no monitor to show it on".to_string())
}

/// `pieces`, each the pixels of one rectangle, placed in one picture
/// covering them all, clear where none is. `None` with no pieces.
fn compose(pieces: &[(PxRect, Vec<u8>)]) -> Option<(PxRect, Vec<u8>)> {
    let all = PxRect {
        left: pieces.iter().map(|(r, _)| r.left).min()?,
        top: pieces.iter().map(|(r, _)| r.top).min()?,
        right: pieces.iter().map(|(r, _)| r.right).max()?,
        bottom: pieces.iter().map(|(r, _)| r.bottom).max()?,
    };
    let width = (all.right - all.left).max(0) as usize;
    let height = (all.bottom - all.top).max(0) as usize;
    let mut rgba = vec![0u8; width * height * 4];
    for (rect, pixels) in pieces {
        let w = (rect.right - rect.left).max(0) as usize;
        let h = (rect.bottom - rect.top).max(0) as usize;
        if pixels.len() != w * h * 4 {
            continue;
        }
        let (x, y) = (
            (rect.left - all.left) as usize,
            (rect.top - all.top) as usize,
        );
        for row in 0..h {
            let to = ((y + row) * width + x) * 4;
            rgba[to..to + w * 4].copy_from_slice(&pixels[row * w * 4..(row + 1) * w * 4]);
        }
    }
    Some((all, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zenith-backdrop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn icon(px: u32) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../assets/icon/png/zenithdesklet-{px}.png"))
    }

    #[test]
    fn two_monitors_make_one_picture_clear_where_neither_is() {
        let rect = |left, top, right, bottom| PxRect {
            left,
            top,
            right,
            bottom,
        };
        let fill = |r: PxRect, v: u8| {
            let n = ((r.right - r.left) * (r.bottom - r.top)) as usize;
            (r, [v, v, v, 255].repeat(n))
        };
        // A 4 × 2 monitor on the left, and a 2 × 3 one to its right, one
        // pixel higher.
        let left = rect(-4, 0, 0, 2);
        let right = rect(0, -1, 2, 2);
        let (all, rgba) = compose(&[fill(left, 10), fill(right, 20)]).unwrap();
        assert_eq!(all, rect(-4, -1, 2, 2));
        let at = |x: i32, y: i32| {
            let i = (((y - all.top) * 6 + (x - all.left)) * 4) as usize;
            &rgba[i..i + 4]
        };
        assert_eq!(at(-4, -1), [0, 0, 0, 0], "above the left monitor is clear");
        assert_eq!(at(-4, 0), [10, 10, 10, 255]);
        assert_eq!(at(-1, 1), [10, 10, 10, 255]);
        assert_eq!(at(0, -1), [20, 20, 20, 255]);
        assert_eq!(at(1, 1), [20, 20, 20, 255]);
        assert_eq!(rgba.len(), 6 * 3 * 4);
        assert!(compose(&[]).is_none());
    }
    #[test]
    fn a_picture_lands_in_wallpapers_and_replaces_the_last_one() {
        let dir = scratch("import");
        let data = dir.join("data");
        let first = dir.join("first.png");
        std::fs::copy(icon(16), &first).unwrap();
        assert_eq!(import(&data, &first).unwrap(), "wallpapers/first.png");
        assert!(data.join("wallpapers/first.png").is_file());
        // A second replaces the first; the folder holds one picture.
        let second = dir.join("dunes 砂丘.png");
        std::fs::copy(icon(32), &second).unwrap();
        assert_eq!(import(&data, &second).unwrap(), "wallpapers/dunes 砂丘.png");
        let left: Vec<_> = std::fs::read_dir(data.join("wallpapers"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["dunes 砂丘.png"]);
        assert_eq!(
            std::fs::read(data.join("wallpapers/dunes 砂丘.png")).unwrap(),
            std::fs::read(icon(32)).unwrap()
        );
        // Choosing the one already in use again keeps it.
        let again = data.join("wallpapers/dunes 砂丘.png");
        assert_eq!(import(&data, &again).unwrap(), "wallpapers/dunes 砂丘.png");
        assert!(again.is_file());
        // Nothing was written outside the data folder's wallpapers.
        let mut top: Vec<_> = std::fs::read_dir(&data)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        top.sort();
        assert_eq!(top, ["wallpapers"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_large_picture_is_kept_shrunk() {
        let dir = scratch("large");
        let data = dir.join("data");
        // 4400 x 4000, more than is decoded, and 1 bit a pixel, all white.
        let row = 4400 / 8 + 2;
        let mut bmp = b"BM".to_vec();
        bmp.extend((62u32 + row * 4000).to_le_bytes());
        bmp.extend([0; 4]);
        let white = 0x00FF_FFFF;
        for word in [
            62u32,
            40,
            4400,
            4000,
            1 | 1 << 16,
            0,
            0,
            0,
            0,
            2,
            0,
            white,
            white,
        ] {
            bmp.extend(word.to_le_bytes());
        }
        bmp.resize(bmp.len() + row as usize * 4000, 0);
        let large = dir.join("large.bmp");
        std::fs::write(&large, &bmp).unwrap();
        assert_eq!(import(&data, &large).unwrap(), "wallpapers/large.jpg");
        let kept = data.join("wallpapers/large.jpg");
        let (picture, shrunk) = image::decode_chosen(&std::fs::read(&kept).unwrap()).unwrap();
        assert!(!shrunk && picture.width < 4400 && picture.rgba[0] > 250);
        // The picture itself is as it was.
        assert_eq!(std::fs::read(&large).unwrap(), bmp);

        // 3000 x 2500 needs no shrinking, but its file is over 20 MB: once
        // refused for that.
        let mut bmp = b"BM".to_vec();
        bmp.extend((54u32 + 3000 * 2500 * 4).to_le_bytes());
        bmp.extend([0; 4]);
        for word in [54u32, 40, 3000, 2500, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            bmp.extend(word.to_le_bytes());
        }
        bmp.resize(bmp.len() + 3000 * 2500 * 4, 200);
        assert!(bmp.len() as u64 > image::MAX_FILE_BYTES);
        let heavy = dir.join("heavy.bmp");
        std::fs::write(&heavy, &bmp).unwrap();
        assert_eq!(import(&data, &heavy).unwrap(), "wallpapers/heavy.jpg");
        // Within the tighter limits of a file in the data folder.
        let picture = image::decode(&data.join("wallpapers/heavy.jpg")).unwrap();
        assert_eq!((picture.width, picture.height), (3000, 2500));
        assert!(picture.rgba[0].abs_diff(200) < 5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_mislabelled_or_oversized_file_is_refused_and_changes_nothing() {
        let dir = scratch("refuse");
        let data = dir.join("data");
        let good = dir.join("good.png");
        std::fs::copy(icon(16), &good).unwrap();
        import(&data, &good).unwrap();
        // Text named .png: its first bytes say it is no picture.
        let fake = dir.join("fake.png");
        std::fs::write(&fake, "not a picture at all").unwrap();
        let why = import(&data, &fake).unwrap_err();
        assert!(why.contains("not a PNG"), "{why}");
        // Over 256 MB, refused before a byte is read.
        let big = dir.join("big.png");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(image::MAX_CHOSEN_BYTES + 1)
            .unwrap();
        let why = import(&data, &big).unwrap_err();
        assert!(why.contains("the limit is 256 MB"), "{why}");
        let why = import(&data, &dir.join("missing.png")).unwrap_err();
        assert!(why.contains("could not be read"), "{why}");
        // The picture before is still the one there.
        let left: Vec<_> = std::fs::read_dir(data.join("wallpapers"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["good.png"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pictures_colours_reach_the_bus_and_a_grey_one_leaves_them() {
        let folder = scratch("colours");
        let picture = |name: &str, [r, g, b]: [u8; 3]| {
            let mut pixels = tiny_skia::Pixmap::new(300, 40).unwrap();
            pixels.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
            let file = folder.join(name);
            pixels.save_png(&file).unwrap();
            file
        };
        let bus = Bus::new(Box::new(|| true));
        assert_eq!(colours(&bus), None);
        find_colours(Some(&picture("green.png", [30, 170, 60])), &bus);
        let green = colours(&bus).expect("found");
        let [hue, ..] = green.accent.to_hsv();
        assert!((hue * 360.0 - 132.9).abs() < 2.0, "{green:?}");
        for kept in [picture("grey.png", [90; 3]), folder.join("none.png")] {
            find_colours(Some(&kept), &bus);
            assert_eq!(colours(&bus), Some(green));
        }
        find_colours(Some(&picture("red.png", [170, 30, 30])), &bus);
        assert_ne!(colours(&bus), Some(green));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
