//! `audio`: the default output device's volume, whether it is muted, and
//! how loud what is playing is right now (DESIGN §7, Volume).

use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{all_unavailable, key};

pub const VOLUME: &str = "audio.volume";
/// 1 when muted, 0 when not.
pub const MUTED: &str = "audio.muted";
/// The peak level of what is playing, 0 in silence.
pub const PEAK: &str = "audio.peak";

const KEYS: [&str; 3] = [VOLUME, MUTED, PEAK];

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("audio")
}

/// Volume (0–1), muted, and peak (0–1).
pub type Level = (f32, bool, f32);

pub struct AudioProvider {
    /// `Ok(None)` when there is no output device.
    read: fn() -> Result<Option<Level>, String>,
}

impl AudioProvider {
    pub fn new(read: fn() -> Result<Option<Level>, String>) -> Self {
        Self { read }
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

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let Some((volume, muted, peak)) = (self.read)().map_err(ProviderError)? else {
            return Ok(all_unavailable(&KEYS, "no audio device"));
        };
        Ok(vec![
            (key(VOLUME), Value::Percent(volume.clamp(0.0, 1.0))),
            (key(MUTED), Value::Number(if muted { 1.0 } else { 0.0 })),
            (key(PEAK), Value::Percent(peak.clamp(0.0, 1.0))),
        ])
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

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
            ]
        );
    }

    #[test]
    fn no_output_device_is_unavailable_and_a_failed_call_is_a_fault() {
        let values = sample(|| Ok(None)).unwrap();
        assert_eq!(values.len(), 3);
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
