//! Debug builds only: `ZENITH_DEBUG_FAULT=panic:N`, `error:N` or `hang:N`
//! makes the clock's time provider misbehave for its first N samples and
//! then recover, to see fault isolation (DESIGN §3) in the running app.

use std::time::{Duration, SystemTime};

use zenith_core::provider::{Provider, ProviderError, SampleCtx};
use zenith_core::value::{Key, Value};

struct Faulty {
    inner: Box<dyn Provider>,
    how: String,
    left: u32,
}

/// `provider`, or a faulty wrapper round it when the variable is set.
pub fn wrap(provider: Box<dyn Provider>) -> Box<dyn Provider> {
    let Some((how, n)) = std::env::var("ZENITH_DEBUG_FAULT")
        .ok()
        .and_then(|v| {
            v.split_once(':')
                .map(|(h, n)| (h.to_string(), n.parse().ok()))
        })
        .and_then(|(h, n)| Some((h, n?)))
    else {
        return provider;
    };
    tracing::warn!(target: "provider", "debug: the time provider will {how} for {n} samples");
    Box::new(Faulty {
        inner: provider,
        how,
        left: n,
    })
}

impl Provider for Faulty {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn min_interval(&self) -> Duration {
        self.inner.min_interval()
    }
    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        if self.left == 0 {
            return self.inner.sample(ctx);
        }
        self.left -= 1;
        match self.how.as_str() {
            "panic" => panic!("debug: the time provider panicking on purpose"),
            "hang" => {
                std::thread::sleep(Duration::from_secs(4));
                self.inner.sample(ctx)
            }
            _ => Err(ProviderError(
                "debug: the time provider failing on purpose".into(),
            )),
        }
    }
    /// A hang must run on the pool, where it can be abandoned.
    fn is_blocking(&self) -> bool {
        self.how == "hang" || self.inner.is_blocking()
    }
    fn next_due(&self, now: SystemTime, interval: Duration) -> Option<Duration> {
        self.inner.next_due(now, interval)
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(2)
    }
}
