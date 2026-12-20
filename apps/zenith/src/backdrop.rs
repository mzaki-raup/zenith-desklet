//! The `backdrop` thread (docs/specs/settings-app.md §4.3, ADR-021): it
//! makes each widget's acrylic, Mica or picture panel off the UI thread —
//! the wallpaper behind it or the user's picture, then blurred or covered
//! and tinted by `zenith-render` — and publishes it on the bus under
//! [`key`], where the widget reads it and redraws its static layer. Only
//! the newest job for a widget is done; a widget dragged three times while
//! one crop is made is cropped once more, where it ended.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

use zenith_core::bus::Bus;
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
    Wallpaper(Material),
    Picture(PathBuf),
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

/// The bus key a widget's panel picture is published under.
pub fn key(id: &str) -> Key {
    Key::from(format!("zenith.backdrop.{id}"))
}

/// What the user is told when a panel can't be made, beside the widget's
/// Background in Settings.
pub const WALLPAPER_NOTE: &str = "Wallpaper could not be read — showing a translucent panel";
pub const PICTURE_NOTE: &str = "The picture could not be used — showing a translucent panel";
pub const NO_PICTURE: &str = "No picture chosen yet — showing a translucent panel";

/// The thread's front: the UI thread hands it jobs and never waits.
pub struct Backdrops {
    jobs: Option<SyncSender<Job>>,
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

    /// Asks for `job`'s panel; a later job for the same widget replaces it.
    pub fn request(&self, job: Job) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        if let Err(TrySendError::Full(job)) = jobs.try_send(job) {
            tracing::warn!(target: "render", "backdrop for {} dropped: the thread is behind", job.id);
        }
    }
}

fn serve(jobs: &Receiver<Job>, bus: &Bus, notes_changed: &AtomicBool) {
    // Whether each widget's last panel failed, to tell Settings when that
    // changes.
    let mut failed: BTreeMap<String, bool> = BTreeMap::new();
    while let Ok(first) = jobs.recv() {
        let mut newest = BTreeMap::new();
        newest.insert(first.id.clone(), first);
        while let Ok(more) = jobs.try_recv() {
            newest.insert(more.id.clone(), more);
        }
        for (id, job) in newest {
            let started = std::time::Instant::now();
            let value = make(&job);
            let now_failed = matches!(value, Value::Unavailable(_));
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
    let (width, height) = (
        (job.rect.right - job.rect.left).max(0) as u32,
        (job.rect.bottom - job.rect.top).max(0) as u32,
    );
    let made = match &job.source {
        Source::Wallpaper(material) => match wallpaper::behind(job.rect) {
            Ok(mut crop) => {
                backdrop::material(
                    &mut crop.rgba,
                    crop.width,
                    crop.height,
                    job.scale,
                    job.panel,
                    *material,
                );
                Ok((crop.width, crop.height, crop.rgba))
            }
            Err(e) => Err((WALLPAPER_NOTE, e.to_string())),
        },
        Source::Picture(path) => image::decode(path)
            .map_err(|e| (PICTURE_NOTE, e.to_string()))
            .and_then(|decoded| {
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
