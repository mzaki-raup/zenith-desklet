//! Debug builds only: `ZENITH_DEBUG_FAULT=panic:N`, `error:N` or `hang:N`
//! makes the time provider misbehave for its first N samples and then
//! recover, to see fault isolation (DESIGN §3) in the running app. A third
//! part names another provider: `error:5:cpu`.
//! `ZENITH_DEBUG_CRASH=clock#1` ends the process, as a hard crash does,
//! when that widget is put on the desktop, to see safe mode (DESIGN §11.3).

use std::time::{Duration, SystemTime};

use zenith_core::provider::{Provider, ProviderError, SampleCtx};
use zenith_core::value::{Key, Value};

/// Ends the process if `id` is the widget to crash at.
pub fn crash_at(id: &str) {
    if std::env::var("ZENITH_DEBUG_CRASH").is_ok_and(|asked| asked == id) {
        tracing::warn!(target: "activity", "debug: crashing at {id}");
        std::process::abort();
    }
}

struct Faulty {
    inner: Box<dyn Provider>,
    how: String,
    left: u32,
}

/// `provider`, or a faulty wrapper round it when the variable is set.
pub fn wrap(provider: Box<dyn Provider>) -> Box<dyn Provider> {
    let Ok(asked) = std::env::var("ZENITH_DEBUG_FAULT") else {
        return provider;
    };
    let mut parts = asked.split(':');
    let (Some(how), Some(Ok(n))) = (parts.next(), parts.next().map(str::parse)) else {
        return provider;
    };
    if parts.next().unwrap_or("time") != provider.kind() {
        return provider;
    }
    let how = how.to_string();
    tracing::warn!(
        target: "provider",
        "debug: the {} provider will {how} for {n} samples",
        provider.kind()
    );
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
    fn restore(&mut self, last_run: &dyn Fn(&str) -> Option<Value>) {
        self.inner.restore(last_run);
    }
    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        if self.left == 0 {
            return self.inner.sample(ctx);
        }
        self.left -= 1;
        match self.how.as_str() {
            "panic" => panic!("debug: a provider panicking on purpose"),
            "hang" => {
                std::thread::sleep(Duration::from_secs(4));
                self.inner.sample(ctx)
            }
            _ => Err(ProviderError("debug: a provider failing on purpose".into())),
        }
    }
    /// A hang must run on the pool, where it can be abandoned.
    fn is_blocking(&self) -> bool {
        self.how == "hang" || self.inner.is_blocking()
    }
    fn next_due(&self, now: SystemTime, interval: Duration) -> Option<Duration> {
        self.inner.next_due(now, interval)
    }
    fn event_driven(&self) -> bool {
        self.inner.event_driven()
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(2)
    }
}
