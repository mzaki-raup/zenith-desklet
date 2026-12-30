//! Hot reload (docs/specs/hot-reload.md): one thread waits on Windows'
//! change notifications for the data folder's skins and its
//! `config.toml`, reads what changed
//! once the saves have stopped, and wakes the UI thread to take it. It
//! never polls and uses no CPU while nothing changes.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use zenith_core::config;
use zenith_platform_win::watch::{Change, Seen, Stopper, Watch};
use zenith_platform_win::widget;

use crate::skins;

/// How long the folder must be still before it is read: an editor writes
/// a file in several steps.
const QUIET: Duration = Duration::from_millis(200);

/// The watcher thread. Dropping it stops the thread and waits for it.
pub struct Reload {
    stop: Stopper,
    thread: Option<JoinHandle<()>>,
    config: ConfigSlot,
    consoles: Arc<AtomicBool>,
}

/// `config.toml` as it was last read after a change made outside Zenith,
/// or why it could not be used, until the UI thread takes it.
type ConfigSlot = Arc<Mutex<Option<Result<config::Loaded, String>>>>;

impl Reload {
    /// What was read of `config.toml` since the last call, if anything.
    pub fn take_config(&self) -> Option<Result<config::Loaded, String>> {
        self.config.lock().ok()?.take()
    }

    /// Whether a file in `consoles/` changed since the last call.
    pub fn take_consoles(&self) -> bool {
        self.consoles.swap(false, Ordering::AcqRel)
    }
}

/// What tells a write of `config.toml` by Zenith from one by hand: the
/// hash of the file as Zenith's save thread last left it.
#[derive(Clone, Default)]
pub struct OwnSaves(Arc<AtomicU64>);

impl OwnSaves {
    /// FNV-1a: the same bytes give the same number in every run.
    fn hash(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    /// Zenith has just written `file`: what is in it now is its own.
    pub fn wrote(&self, file: &Path) {
        if let Ok(bytes) = std::fs::read(file) {
            self.0.store(Self::hash(&bytes), Ordering::Release);
        }
    }

    /// What is in the file now is not Zenith's own: a pack's `config.toml`
    /// is read like a hand edit.
    pub fn forget(&self) {
        self.0.store(0, Ordering::Release);
    }

    /// Whether `bytes` are what Zenith last wrote.
    pub fn are(&self, bytes: &[u8]) -> bool {
        self.0.load(Ordering::Acquire) == Self::hash(bytes)
    }
}

impl Drop for Reload {
    fn drop(&mut self) {
        self.stop.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What a burst of changes touched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// The built-in skin's reference copy.
    pub built_in: bool,
    /// Any other skin.
    pub others: bool,
    /// `config.toml`.
    pub config: bool,
    /// A Console Runner's collection of the user's.
    pub consoles: bool,
}

impl Touched {
    /// Notes the changes to `names` in the folder numbered `folder`: the
    /// skins (0), with everything under them, the data folder itself
    /// (1), where only `config.toml` counts, or `consoles/` (2).
    fn mark(&mut self, folder: usize, names: &[Change], all: bool) {
        if folder == 2 {
            self.consoles = true;
            return;
        }
        if folder == 1 {
            self.config |= all
                || names.iter().any(|name| {
                    name.path
                        .to_str()
                        .is_some_and(|name| name.eq_ignore_ascii_case(config::CONFIG_FILE))
                });
            return;
        }
        if all {
            self.built_in = true;
            self.others = true;
        }
        for Change {
            path: name,
            modified,
        } in names
        {
            // Zenith writes a skin's look and layout at every change;
            // they are read when the skin is made current.
            let written_by_zenith = name.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.starts_with(config::LOOK_FILE) || n.starts_with(zenith_core::layout::LAYOUT_FILE)
            });
            // Windows also names the folder a file was written in. That
            // says nothing by itself: what changed in it is named too. A
            // folder that came or went is named alone, as when an import
            // moves a finished skin into place.
            let written_in = *modified && name.components().count() == 1;
            if written_by_zenith || written_in {
                continue;
            }
            if name.starts_with(zenith_skin::BUILT_IN_ID) {
                self.built_in = true;
            } else {
                self.others = true;
            }
        }
    }

    fn any(self) -> bool {
        self.built_in || self.others || self.config || self.consoles
    }
}

/// Waits on `<data>/skins/` (all of it), `<data>/consoles/`, which is made if
/// it is not there, and on `data` itself until `stop`,
/// calling `changed` once for each burst of changes that touched
/// something reloaded, after it has been quiet for [`QUIET`].
fn watch(data: &Path, stop: &Stopper, mut changed: impl FnMut(Touched)) -> std::io::Result<()> {
    let skins = data.join(skins::SKINS_FOLDER);
    let consoles = data.join(crate::consoles::FOLDER);
    std::fs::create_dir_all(&consoles)?;
    let mut watch = Watch::open(&[(&skins, true), (data, false), (&consoles, false)], stop)?;
    loop {
        let mut touched = Touched::default();
        match watch.wait(None)? {
            Seen::Stopped => return Ok(()),
            Seen::Quiet => continue,
            Seen::Changed { folder, names, all } => touched.mark(folder, &names, all),
        }
        // Another file of the data folder (the layout, saved at every
        // drag): nothing to wait for.
        if !touched.any() {
            continue;
        }
        loop {
            match watch.wait(Some(QUIET))? {
                Seen::Stopped => return Ok(()),
                Seen::Quiet => break,
                Seen::Changed { folder, names, all } => touched.mark(folder, &names, all),
            }
        }
        changed(touched);
    }
}

/// Reads `config.toml` after a change, into `slot`, unless it is as
/// Zenith's own save left it. `true` if the UI thread has something to
/// take.
fn read_config(file: &Path, own: &OwnSaves, slot: &ConfigSlot) -> bool {
    match std::fs::read(file) {
        Ok(bytes) if own.are(&bytes) => return false,
        // Deleted, or still being written: the next change says more.
        Err(_) => return false,
        Ok(_) => {}
    }
    let read = config::load(file).map_err(|e| e.to_string());
    match slot.lock() {
        Ok(mut slot) => {
            *slot = Some(read);
            true
        }
        Err(_) => false,
    }
}

/// Starts watching `<data>/skins/` and `<data>/config.toml`, with `own`
/// telling Zenith's saves of that file from a hand edit. `None`, said once in the log, if the
/// thread or the notification cannot be set up: hot reload is then off
/// for this run, and nothing polls instead.
pub fn start(data: &Path, own: OwnSaves) -> Option<Reload> {
    let off = |e: &dyn std::fmt::Display| {
        tracing::warn!(target: "config", "hot reload is off for this run: {e}");
    };
    let stop = match Stopper::new() {
        Ok(stop) => stop,
        Err(e) => {
            off(&e);
            return None;
        }
    };
    let data = data.to_owned();
    let theirs = stop.clone();
    let config: ConfigSlot = Arc::default();
    let slot = Arc::clone(&config);
    let consoles: Arc<AtomicBool> = Arc::default();
    let changed = Arc::clone(&consoles);
    let spawned = std::thread::Builder::new()
        .name("watch".into())
        .spawn(move || {
            let config_file = data.join(config::CONFIG_FILE);
            let watched = watch(&data, &theirs, |touched| {
                if touched.built_in {
                    match skins::put_back(&data) {
                        Ok(0) => {}
                        Ok(written) => tracing::info!(
                            target: "skin",
                            "the built-in skin's folder was changed; {written} files put back"
                        ),
                        Err(e) => tracing::warn!(
                            target: "skin",
                            "the built-in skin's files could not be put back: {e}"
                        ),
                    }
                }
                let mut wake = false;
                if touched.others {
                    skins::reread(&data);
                    wake = true;
                }
                if touched.config {
                    wake |= read_config(&config_file, &own, &slot);
                }
                if touched.consoles {
                    changed.store(true, Ordering::Release);
                    wake = true;
                }
                if wake {
                    widget::notify_settings();
                }
            });
            if let Err(e) = watched {
                tracing::warn!(target: "config", "hot reload is off for this run: {e}");
            }
        });
    match spawned {
        Ok(thread) => Some(Reload {
            stop,
            thread: Some(thread),
            config,
            consoles,
        }),
        Err(e) => {
            off(&e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_burst_of_saves_is_one_reload_and_says_what_it_touched() {
        let data = std::env::temp_dir().join(format!("zenith-reload-{}", std::process::id()));
        let skins = data.join("skins");
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(skins.join("mine")).expect("made");
        std::fs::create_dir_all(skins.join("zenith-nova")).expect("made");
        let stop = Stopper::new().expect("an event");
        let (send, seen) = mpsc::channel();
        let (theirs, folder) = (stop.clone(), data.clone());
        let thread = std::thread::spawn(move || {
            watch(&folder, &theirs, |touched| {
                let _ = send.send(touched);
            })
        });
        // Give the thread time to open the folders: a change before that
        // is not one it was asked to see.
        std::thread::sleep(Duration::from_millis(300));
        for n in 0..5 {
            std::fs::write(skins.join("mine").join("a.widget.toml"), format!("{n}"))
                .expect("written");
            std::thread::sleep(Duration::from_millis(20));
        }
        let only = |built_in, others, config| Touched {
            built_in,
            others,
            config,
            consoles: false,
        };
        let first = seen.recv_timeout(Duration::from_secs(5)).expect("a reload");
        assert_eq!(first, only(false, true, false));
        // The five saves were one reload.
        assert!(seen.recv_timeout(Duration::from_millis(600)).is_err());
        // The reference copy alone is not another skin.
        std::fs::write(skins.join("zenith-nova").join("skin.toml"), "x").expect("written");
        let second = seen.recv_timeout(Duration::from_secs(5)).expect("a reload");
        assert_eq!(second, only(true, false, false));
        // Nor is a skin's look or layout, which Zenith writes itself.
        std::fs::write(skins.join("mine").join("layout.toml"), "x").expect("written");
        std::fs::write(skins.join("mine").join("look.toml.tmp"), "x").expect("written");
        assert!(seen.recv_timeout(Duration::from_millis(600)).is_err());
        // A skin moved in whole, as an import does it, is one, and so is
        // another moved into its place.
        for round in ["first", "second"] {
            let staged = data.join("staged");
            std::fs::create_dir_all(&staged).expect("made");
            std::fs::write(staged.join("skin.toml"), round).expect("written");
            let there = skins.join("moved-in");
            if there.exists() {
                std::fs::rename(&there, data.join("kept")).expect("moved out");
            }
            std::fs::rename(&staged, &there).expect("moved in");
            let moved = seen.recv_timeout(Duration::from_secs(5)).expect(round);
            assert_eq!(moved, only(false, true, false));
        }
        // The layout, which Zenith writes at every drag, is nothing.
        std::fs::write(data.join("layout.toml"), "x").expect("written");
        assert!(seen.recv_timeout(Duration::from_millis(600)).is_err());
        // config.toml is, however its name is cased, and so is its
        // being renamed into place as Zenith's own save does it.
        std::fs::write(data.join("Config.toml"), "x").expect("written");
        let third = seen.recv_timeout(Duration::from_secs(5)).expect("a reload");
        assert_eq!(third, only(false, false, true));
        std::fs::write(data.join("config.toml.tmp"), "y").expect("written");
        std::fs::rename(data.join("config.toml.tmp"), data.join("config.toml")).expect("renamed");
        let fourth = seen.recv_timeout(Duration::from_secs(5)).expect("a reload");
        assert_eq!(fourth, only(false, false, true));
        // A collection saved in place, as Notepad does it.
        std::fs::write(data.join("consoles").join("a.toml"), "x").expect("written");
        let fifth = seen.recv_timeout(Duration::from_secs(5)).expect("a reload");
        let consoles = Touched {
            consoles: true,
            ..Touched::default()
        };
        assert_eq!(fifth, consoles);
        stop.stop();
        thread.join().expect("joined").expect("watched");
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn zeniths_own_save_of_the_config_is_not_read_back_and_a_hand_edit_is() {
        let data = std::env::temp_dir().join(format!("zenith-own-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).expect("made");
        let file = data.join("config.toml");
        let (own, slot) = (OwnSaves::default(), ConfigSlot::default());
        // No file: nothing to take.
        assert!(!read_config(&file, &own, &slot));
        // Zenith writes it and says so: not read back.
        std::fs::write(&file, "[appearance]\nopacity = 80\n").expect("written");
        own.wrote(&file);
        assert!(!read_config(&file, &own, &slot));
        assert!(slot.lock().expect("unpoisoned").is_none());
        // Someone else changes it: read, with what it says.
        std::fs::write(&file, "[appearance]\nopacity = 60\n").expect("written");
        assert!(read_config(&file, &own, &slot));
        let read = slot.lock().expect("unpoisoned").take().expect("read");
        assert_eq!(read.expect("it is right").appearance.opacity, 60);
        // A broken edit is taken too, as what is wrong with it.
        std::fs::write(&file, "[appearance\n").expect("written");
        assert!(read_config(&file, &own, &slot));
        let read = slot.lock().expect("unpoisoned").take().expect("read");
        assert!(read.expect_err("it is wrong").contains("line 1"));
        let _ = std::fs::remove_dir_all(data);
    }
}
