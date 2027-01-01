//! `battery`: charge, state and time left (DESIGN §7, Battery). Windows
//! says when any of them changes, so it is sampled then and not on a timer.

use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{key, unavailable};

pub const PERCENT: &str = "battery.percent";
/// `charging`, `plugged in` or `on battery`.
pub const STATE: &str = "battery.state";
/// Seconds of battery left; unavailable while plugged in or while Windows
/// is still estimating.
pub const SECONDS: &str = "battery.seconds";

/// The provider's kind, to poke when Windows reports a power change.
pub const KIND: &str = "battery";

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain(KIND)
}

/// The power status as Windows reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Power {
    /// `false` on a desktop PC.
    pub has_battery: bool,
    /// 0–100; `None` when Windows doesn't know.
    pub percent: Option<u8>,
    pub plugged_in: bool,
    pub charging: bool,
    pub seconds_left: Option<u32>,
}

pub struct BatteryProvider {
    /// `None` when Windows doesn't answer.
    read: fn() -> Option<Power>,
}

impl BatteryProvider {
    pub fn new(read: fn() -> Option<Power>) -> Self {
        Self { read }
    }
}

impl Provider for BatteryProvider {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn event_driven(&self) -> bool {
        true
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let power =
            (self.read)().ok_or_else(|| ProviderError("Windows gave no power status".into()))?;
        if !power.has_battery {
            // A PC that runs from the wall is as full as can be (CR-0022).
            return Ok(vec![
                (key(PERCENT), crate::percent(100.0)),
                (key(STATE), Value::Text("On AC".into())),
                (key(SECONDS), unavailable("no battery")),
            ]);
        }
        let state = if power.charging {
            "Charging"
        } else if power.plugged_in {
            "Plugged in"
        } else {
            "On battery"
        };
        Ok(vec![
            (
                key(PERCENT),
                match power.percent {
                    Some(percent) => crate::percent(f64::from(percent)),
                    None => unavailable("unknown"),
                },
            ),
            (key(STATE), Value::Text(state.into())),
            (
                key(SECONDS),
                match power.seconds_left {
                    Some(seconds) if !power.plugged_in => Value::Number(f64::from(seconds)),
                    Some(_) => unavailable("plugged in"),
                    None if power.plugged_in => unavailable("plugged in"),
                    None => unavailable("estimating"),
                },
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    fn sample(read: fn() -> Option<Power>) -> Result<Vec<(Key, Value)>, ProviderError> {
        BatteryProvider::new(read).sample(&mut SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        })
    }

    const LAPTOP: Power = Power {
        has_battery: true,
        percent: Some(64),
        plugged_in: false,
        charging: false,
        seconds_left: Some(7_200),
    };

    #[test]
    fn a_laptop_reports_its_charge_state_and_time_left() {
        assert_eq!(
            sample(|| Some(LAPTOP)).unwrap(),
            vec![
                (key(PERCENT), Value::Percent(0.64)),
                (key(STATE), Value::Text("On battery".into())),
                (key(SECONDS), Value::Number(7_200.0)),
            ]
        );
        let charging = sample(|| {
            Some(Power {
                plugged_in: true,
                charging: true,
                seconds_left: None,
                ..LAPTOP
            })
        })
        .unwrap();
        assert_eq!(charging[1].1, Value::Text("Charging".into()));
        assert_eq!(charging[2].1, unavailable("plugged in"));
        let full = sample(|| {
            Some(Power {
                plugged_in: true,
                percent: Some(100),
                ..LAPTOP
            })
        })
        .unwrap();
        assert_eq!(full[1].1, Value::Text("Plugged in".into()));
        let estimating = sample(|| {
            Some(Power {
                seconds_left: None,
                percent: None,
                ..LAPTOP
            })
        })
        .unwrap();
        assert_eq!(estimating[0].1, unavailable("unknown"));
        assert_eq!(estimating[2].1, unavailable("estimating"));
    }

    #[test]
    fn a_desktop_has_no_battery_and_that_is_not_a_fault() {
        let values = sample(|| {
            Some(Power {
                has_battery: false,
                percent: None,
                plugged_in: true,
                charging: false,
                seconds_left: None,
            })
        })
        .unwrap();
        // Full, and said so; how long it lasts is not a thing it has.
        assert_eq!(
            values,
            [
                (key(PERCENT), crate::percent(100.0)),
                (key(STATE), Value::Text("On AC".into())),
                (key(SECONDS), unavailable("no battery")),
            ]
        );
        assert!(sample(|| None).is_err());
        assert!(BatteryProvider::new(|| None).event_driven());
    }
}
