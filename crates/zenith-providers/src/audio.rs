//! `audio`: the default output device's volume, whether it is muted, and
//! how loud what is playing is right now (DESIGN §7, Volume).

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{all_unavailable, key};

pub const VOLUME: &str = "audio.volume";
/// 1 when muted, 0 when not.
pub const MUTED: &str = "audio.muted";
/// The peak level of what is playing, 0 in silence.
pub const PEAK: &str = "audio.peak";

/// `muted` when muted, empty when not: what a widget writes.
pub const STATE: &str = "audio.state";

const KEYS: [&str; 4] = [VOLUME, MUTED, PEAK, STATE];

/// How often the level is read while nothing plays: often enough to see
/// sound start and a volume changed elsewhere.
const QUIET: Duration = Duration::from_millis(500);

/// How long the wheel has to rest before the new volume is sounded, so a
/// run of notches gives one sound.
const SETTLE: Duration = Duration::from_millis(250);

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("audio")
}

/// Volume (0–1), muted, and peak (0–1).
pub type Level = (f32, bool, f32);

/// What the user asked of the volume and has not been done yet. The UI
/// thread adds to it; the provider takes it at its next sample, on the
/// thread that holds the audio device. Wheel turns add up and two mute
/// clicks cancel, so it never grows. The last part: a turn that is to be
/// sounded once the wheel rests.
#[derive(Clone, Default)]
pub struct Control(Arc<Mutex<(i32, bool, bool)>>);

impl Control {
    /// The wheel turned by `delta`, 120 to a notch, up being louder.
    pub fn scroll(&self, delta: i32) {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        pending.0 = pending.0.saturating_add(delta);
        pending.2 = true;
    }

    /// [`Control::scroll`] from a widget whose beep is switched off: the
    /// new volume is not sounded.
    pub fn scroll_quietly(&self, delta: i32) {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        pending.0 = pending.0.saturating_add(delta);
    }

    pub fn toggle_mute(&self) {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        pending.1 = !pending.1;
    }

    fn take(&self) -> (i32, bool, bool) {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Turns the volume by a wheel delta and, with `true`, switches mute.
pub type Apply = fn(i32, bool) -> Result<(), String>;

/// Plays a short sound without waiting for it, so the user hears how loud
/// the new volume is, as Windows' own slider does.
pub type Sound = fn();

pub struct AudioProvider {
    /// `Ok(None)` when there is no output device.
    read: fn() -> Result<Option<Level>, String>,
    control: Option<(Control, Apply, Sound)>,
    /// Something was playing at the last sample.
    playing: bool,
    /// When the wheel last changed the volume, until that is sounded.
    turned: Option<SystemTime>,
}

impl AudioProvider {
    pub fn new(read: fn() -> Result<Option<Level>, String>) -> Self {
        Self {
            read,
            control: None,
            playing: false,
            turned: None,
        }
    }

    /// Also does what `control` is asked, through `apply`, before each
    /// read, and plays `sound` once the wheel has rested after a change.
    pub fn with_control(mut self, control: Control, apply: Apply, sound: Sound) -> Self {
        self.control = Some((control, apply, sound));
        self
    }
}

impl Provider for AudioProvider {
    fn kind(&self) -> &'static str {
        "audio"
    }

    /// Fast enough for a level meter; a widget showing only the volume
    /// asks for far less.
    fn min_interval(&self) -> Duration {
        Duration::from_millis(50)
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        if let Some((control, apply, sound)) = &self.control {
            let (delta, toggle_mute, sounded) = control.take();
            if delta != 0 || toggle_mute {
                apply(delta, toggle_mute).map_err(ProviderError)?;
            }
            if delta != 0 {
                // A quiet turn also drops a sound still waiting.
                self.turned = sounded.then_some(ctx.now);
            } else if let Some(turned) = self.turned {
                // A clock set back counts as rested.
                let rested = ctx.now.duration_since(turned).map_or(true, |d| d >= SETTLE);
                if rested {
                    self.turned = None;
                    sound();
                }
            }
        }
        let Some((volume, muted, peak)) = (self.read)().map_err(ProviderError)? else {
            self.playing = false;
            return Ok(all_unavailable(&KEYS, "no audio device"));
        };
        self.playing = peak > 0.0;
        Ok(vec![
            (key(VOLUME), Value::Percent(volume.clamp(0.0, 1.0))),
            (key(MUTED), Value::Number(if muted { 1.0 } else { 0.0 })),
            (key(PEAK), Value::Percent(peak.clamp(0.0, 1.0))),
            (
                key(STATE),
                Value::Text(if muted { "muted" } else { "" }.into()),
            ),
        ])
    }

    /// As often as asked while something plays, so a level meter moves;
    /// in silence no more often than [`QUIET`]. With a wheel change still
    /// to be sounded, no later than [`SETTLE`].
    fn next_due(&self, _now: SystemTime, interval: Duration) -> Option<Duration> {
        let due = if self.playing {
            interval
        } else {
            interval.max(QUIET)
        };
        Some(if self.turned.is_some() {
            due.min(SETTLE)
        } else {
            due
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unavailable;

    fn sample(
        read: fn() -> Result<Option<Level>, String>,
    ) -> Result<Vec<(Key, Value)>, ProviderError> {
        AudioProvider::new(read).sample(&mut SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        })
    }

    #[test]
    fn volume_mute_and_peak_are_published() {
        assert_eq!(
            sample(|| Ok(Some((0.4, true, 1.3)))).unwrap(),
            vec![
                (key(VOLUME), Value::Percent(0.4)),
                (key(MUTED), Value::Number(1.0)),
                (key(PEAK), Value::Percent(1.0)),
                (key(STATE), Value::Text("muted".into())),
            ]
        );
        let values = sample(|| Ok(Some((0.4, false, 0.0)))).unwrap();
        assert_eq!(values[3], (key(STATE), Value::Text("".into())));
    }

    #[test]
    fn the_level_is_read_fast_only_while_something_plays() {
        let ctx = &mut SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        };
        let asked = Duration::from_millis(66);
        let mut quiet = AudioProvider::new(|| Ok(Some((0.4, false, 0.0))));
        quiet.sample(ctx).unwrap();
        assert_eq!(quiet.next_due(ctx.now, asked), Some(QUIET));
        // A widget that asks for less gets less.
        let second = Duration::from_secs(1);
        assert_eq!(quiet.next_due(ctx.now, second), Some(second));
        let mut playing = AudioProvider::new(|| Ok(Some((0.4, false, 0.2))));
        playing.sample(ctx).unwrap();
        assert_eq!(playing.next_due(ctx.now, asked), Some(asked));
    }

    #[test]
    fn what_the_user_asked_is_done_once_before_the_level_is_read() {
        use std::sync::atomic::{AtomicI32, Ordering};
        static DELTA: AtomicI32 = AtomicI32::new(0);
        static MUTES: AtomicI32 = AtomicI32::new(0);
        fn apply(delta: i32, toggle_mute: bool) -> Result<(), String> {
            DELTA.fetch_add(delta, Ordering::SeqCst);
            MUTES.fetch_add(i32::from(toggle_mute), Ordering::SeqCst);
            Ok(())
        }
        let control = Control::default();
        let mut provider = AudioProvider::new(|| Ok(Some((0.4, false, 0.0)))).with_control(
            control.clone(),
            apply,
            || {},
        );
        let ctx = &mut SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        };
        provider.sample(ctx).unwrap();
        assert_eq!(DELTA.load(Ordering::SeqCst), 0, "nothing asked");
        // Three notches up and one down, and a click.
        control.scroll(360);
        control.scroll(-120);
        control.toggle_mute();
        provider.sample(ctx).unwrap();
        provider.sample(ctx).unwrap();
        assert_eq!(DELTA.load(Ordering::SeqCst), 240);
        assert_eq!(MUTES.load(Ordering::SeqCst), 1);
        // Two clicks before a sample are no change.
        control.toggle_mute();
        control.toggle_mute();
        provider.sample(ctx).unwrap();
        assert_eq!(MUTES.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_run_of_wheel_notches_is_sounded_once_when_the_wheel_rests() {
        use std::sync::atomic::{AtomicI32, Ordering};
        static SOUNDS: AtomicI32 = AtomicI32::new(0);
        let sounds = || SOUNDS.load(Ordering::SeqCst);
        let control = Control::default();
        let mut provider = AudioProvider::new(|| Ok(Some((0.4, false, 0.0)))).with_control(
            control.clone(),
            |_, _| Ok(()),
            || {
                SOUNDS.fetch_add(1, Ordering::SeqCst);
            },
        );
        let start = SystemTime::UNIX_EPOCH;
        let mut at = |ms: u64| {
            let now = start + Duration::from_millis(ms);
            provider.sample(&mut SampleCtx { now }).unwrap();
            provider.next_due(now, Duration::from_millis(66))
        };
        // A click alone makes no sound.
        control.toggle_mute();
        assert_eq!(at(0), Some(QUIET));
        assert_eq!(at(600), Some(QUIET));
        assert_eq!(sounds(), 0);
        // Two notches 100 ms apart: nothing yet, and a look due soon.
        control.scroll(120);
        assert_eq!(at(1000), Some(SETTLE));
        control.scroll(120);
        assert_eq!(at(1100), Some(SETTLE));
        // A sample 100 ms after the last notch is too soon.
        at(1200);
        assert_eq!(sounds(), 0);
        // Rested: one sound, and no more after it.
        assert_eq!(at(1350), Some(QUIET));
        assert_eq!(sounds(), 1);
        at(2000);
        assert_eq!(sounds(), 1);
    }

    #[test]
    fn a_wheel_turned_quietly_changes_the_volume_without_a_sound() {
        use std::sync::atomic::{AtomicI32, Ordering};
        static SOUNDS: AtomicI32 = AtomicI32::new(0);
        static TURNED: AtomicI32 = AtomicI32::new(0);
        let control = Control::default();
        let mut provider = AudioProvider::new(|| Ok(Some((0.4, false, 0.0)))).with_control(
            control.clone(),
            |delta, _| {
                TURNED.fetch_add(delta, Ordering::SeqCst);
                Ok(())
            },
            || {
                SOUNDS.fetch_add(1, Ordering::SeqCst);
            },
        );
        let start = SystemTime::UNIX_EPOCH;
        let mut at = |ms: u64| {
            let now = start + Duration::from_millis(ms);
            provider.sample(&mut SampleCtx { now }).unwrap();
        };
        // The beep switched off: the volume moves, and nothing sounds.
        control.scroll_quietly(120);
        at(0);
        at(1000);
        assert_eq!(TURNED.load(Ordering::SeqCst), 120);
        assert_eq!(SOUNDS.load(Ordering::SeqCst), 0);
        // Another widget with it on still sounds its own turn.
        control.scroll(120);
        at(2000);
        at(3000);
        assert_eq!(TURNED.load(Ordering::SeqCst), 240);
        assert_eq!(SOUNDS.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn no_output_device_is_unavailable_and_a_failed_call_is_a_fault() {
        let values = sample(|| Ok(None)).unwrap();
        assert_eq!(values.len(), 4);
        assert!(
            values
                .iter()
                .all(|(_, v)| *v == unavailable("no audio device"))
        );
        assert_eq!(
            sample(|| Err("access denied".into()))
                .unwrap_err()
                .to_string(),
            "access denied"
        );
    }
}
