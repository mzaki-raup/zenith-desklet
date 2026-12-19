//! The scheduler (DESIGN §3): the only thing that decides when a provider
//! samples.
//!
//! [`Schedule`] is the timing, with the clock passed in so it tests without
//! sleeping. [`Scheduler`] runs it on a named thread: cheap providers are
//! sampled inline, blocking ones on a worker pool that starts with the first
//! blocking provider. Each provider instance is shared by every subscription
//! with the same [`ProviderKey`]; its interval is the shortest any active
//! subscriber asks for, never below its `min_interval()`. A paused
//! subscription keeps the instance (and its state) but stops asking; the
//! last unsubscribe drops it.
//!
//! Waits are bounded ([`MAX_WAIT`]) and the clock is read again on waking,
//! and [`Scheduler::replan`] samples everything now, for a resume from sleep
//! or a clock change.
//!
//! Faults (DESIGN §3): every sample runs inside `catch_unwind`. A sample
//! that panics, fails or overruns its timeout publishes "unavailable" to its
//! keys and is retried after [`BACKOFF`], never sooner than it would have
//! been sampled anyway; a good sample resets it. A blocking sample past its
//! timeout is abandoned (its worker is replaced); a local one can't be, so
//! it is only measured. Either way a slow sample's values are dropped: they
//! were stale before they arrived.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{Receiver, Sender, select};

use crate::bus::{Bus, WidgetId};
use crate::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use crate::value::{Key, Value};

/// The longest the scheduler waits without looking at the clock again.
pub const MAX_WAIT: Duration = Duration::from_secs(60);

/// Threads in the worker pool.
const WORKERS: usize = 2;

/// The retry delays after the 1st, 2nd, 3rd and 4th-or-later fault in a
/// row (DESIGN §3).
pub const BACKOFF: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
];

/// What a widget shows for a provider that faulted or overran.
pub const UNAVAILABLE: &str = "unavailable";
pub const TIMED_OUT: &str = "timed out";

thread_local! {
    static SAMPLING: Cell<bool> = const { Cell::new(false) };
}

/// True while this thread is inside a provider's `sample()`, whose panic
/// the scheduler catches: the crash hook writes no report for it.
pub fn sampling() -> bool {
    SAMPLING.with(Cell::get)
}

/// Samples `provider`, turning a panic into an error.
fn sample_caught(
    provider: &mut dyn Provider,
    ctx: &mut SampleCtx,
) -> Result<Vec<(Key, Value)>, ProviderError> {
    SAMPLING.with(|s| s.set(true));
    let result = catch_unwind(AssertUnwindSafe(|| provider.sample(ctx)));
    SAMPLING.with(|s| s.set(false));
    result.unwrap_or_else(|_| Err(ProviderError("panicked".into())))
}

struct Sub {
    interval: Duration,
    active: bool,
    keys: Vec<Key>,
}

struct Entry {
    /// `None` while it is being sampled.
    provider: Option<Box<dyn Provider>>,
    min_interval: Duration,
    timeout: Duration,
    subs: HashMap<WidgetId, Sub>,
    due: Option<Instant>,
    /// When the sample now out started; `None` once abandoned.
    out_since: Option<Instant>,
    /// Faults in a row, and when the next retry is.
    failures: u32,
    retry_at: Option<Instant>,
}

impl Entry {
    fn interval(&self) -> Option<Duration> {
        self.subs
            .values()
            .filter(|s| s.active)
            .map(|s| s.interval)
            .min()
            .map(|i| i.max(self.min_interval))
    }

    /// Due now, or at the pending retry while it is faulted; `None` when no
    /// active subscriber wants it.
    fn due_from(&self, now: Instant) -> Option<Instant> {
        self.interval()
            .map(|_| self.retry_at.map_or(now, |r| r.max(now)))
    }

    fn keys(&self) -> Vec<Key> {
        let keys: BTreeSet<&Key> = self.subs.values().flat_map(|s| &s.keys).collect();
        keys.into_iter().cloned().collect()
    }
}

/// How a sample went, as [`Schedule::finish`] saw it.
#[derive(Debug, PartialEq, Eq)]
pub enum Health {
    Fine,
    /// A good sample after `after` faults in a row.
    Recovered {
        after: u32,
    },
    /// The `failures`-th fault in a row; retried in `retry_in`.
    Faulted {
        failures: u32,
        retry_in: Duration,
    },
    /// Nobody wants it any more.
    Gone,
}

/// The timing of every provider instance.
#[derive(Default)]
pub struct Schedule {
    entries: BTreeMap<ProviderKey, Entry>,
}

impl Schedule {
    /// `widget` wants `key` every `interval`, for the values `keys`. The
    /// first subscriber's `provider` becomes the instance; later ones are
    /// dropped. A new or changed subscription is due at once, so the widget
    /// isn't left empty, unless the provider is waiting out a fault.
    pub fn subscribe(
        &mut self,
        widget: WidgetId,
        key: ProviderKey,
        provider: Box<dyn Provider>,
        interval: Duration,
        keys: Vec<Key>,
        now: Instant,
    ) {
        let entry = self.entries.entry(key).or_insert_with(|| Entry {
            min_interval: provider.min_interval(),
            timeout: provider.timeout(),
            provider: Some(provider),
            subs: HashMap::new(),
            due: None,
            out_since: None,
            failures: 0,
            retry_at: None,
        });
        entry.subs.insert(
            widget,
            Sub {
                interval,
                active: true,
                keys,
            },
        );
        entry.due = entry.due_from(now);
    }

    /// Drops every subscription of `widget`; instances left with none are
    /// dropped too (one being sampled is dropped when it comes back).
    pub fn unsubscribe(&mut self, widget: WidgetId) {
        for entry in self.entries.values_mut() {
            entry.subs.remove(&widget);
        }
        self.entries.retain(|_, e| !e.subs.is_empty());
    }

    /// Stops or restarts `widget`'s subscriptions (a hidden widget). A
    /// provider nobody active wants is not sampled, but keeps its state; a
    /// faulted one resumes at its retry, not at once.
    pub fn set_active(&mut self, widget: WidgetId, active: bool, now: Instant) {
        for entry in self.entries.values_mut() {
            if let Some(sub) = entry.subs.get_mut(&widget) {
                sub.active = active;
                entry.due = entry.due_from(now);
            }
        }
    }

    /// Everything wanted is due now, faulted or not: after a resume from
    /// sleep (when a network comes back) or a clock change.
    pub fn replan(&mut self, now: Instant) {
        for entry in self.entries.values_mut() {
            entry.retry_at = None;
            entry.due = entry.interval().map(|_| now);
        }
    }

    /// Every wanted provider of `kind` is due now: Windows said its source
    /// changed. One waiting out a fault keeps its retry time.
    pub fn poke(&mut self, kind: &str, now: Instant) {
        for (key, entry) in &mut self.entries {
            if &*key.kind == kind {
                entry.due = entry.due_from(now);
            }
        }
    }

    /// When the scheduler next has something to do: a provider due, or a
    /// sample out that will overrun its timeout.
    pub fn next_wake(&self) -> Option<Instant> {
        self.entries
            .values()
            .filter_map(|e| match (&e.provider, e.out_since) {
                (Some(_), _) => e.due,
                (None, Some(since)) => Some(since + e.timeout),
                (None, None) => None,
            })
            .min()
    }

    /// Takes out every provider that is due, for sampling.
    pub fn take_due(&mut self, now: Instant) -> Vec<(ProviderKey, Box<dyn Provider>)> {
        let mut due = Vec::new();
        for (key, entry) in &mut self.entries {
            if entry.due.is_some_and(|d| d <= now)
                && let Some(p) = entry.provider.take()
            {
                entry.out_since = Some(now);
                due.push((key.clone(), p));
            }
        }
        due
    }

    /// Abandons every sample out past its timeout, returning each one's key
    /// and the values to mark unavailable. It stays out until it comes back.
    pub fn take_overdue(&mut self, now: Instant) -> Vec<(ProviderKey, Vec<Key>)> {
        let mut late = Vec::new();
        for (key, entry) in &mut self.entries {
            if entry.out_since.is_some_and(|t| t + entry.timeout <= now) {
                entry.out_since = None;
                late.push((key.clone(), entry.keys()));
            }
        }
        late
    }

    /// The values `key` publishes to, to mark unavailable.
    pub fn keys(&self, key: &ProviderKey) -> Vec<Key> {
        self.entries.get(key).map(Entry::keys).unwrap_or_default()
    }

    /// Puts a sampled provider back and sets its next due time. A good
    /// sample (`ok`) is next due at its own `next_due` if it has one, else
    /// its interval from `now`; an event-driven one is not due again until
    /// it is poked. A fault waits [`BACKOFF`], or the normal
    /// time if that is later; a sample that took longer than its timeout is
    /// a fault whatever it returned.
    pub fn finish(
        &mut self,
        key: &ProviderKey,
        provider: Box<dyn Provider>,
        ok: bool,
        now: Instant,
        wall: SystemTime,
    ) -> Health {
        let Some(entry) = self.entries.get_mut(key) else {
            return Health::Gone; // unsubscribed while it was out
        };
        let slow = entry.out_since.is_none_or(|t| now >= t + entry.timeout);
        entry.out_since = None;
        let normal = entry
            .interval()
            .map(|i| provider.next_due(wall, i).unwrap_or(i));
        let waits_for_events = provider.event_driven();
        entry.provider = Some(provider);
        if ok && !slow {
            let after = std::mem::take(&mut entry.failures);
            entry.retry_at = None;
            entry.due = normal.filter(|_| !waits_for_events).map(|d| now + d);
            if after > 0 {
                Health::Recovered { after }
            } else {
                Health::Fine
            }
        } else {
            entry.failures += 1;
            let step = BACKOFF[(entry.failures as usize - 1).min(BACKOFF.len() - 1)];
            let retry_in = normal.map_or(step, |d| d.max(step));
            entry.retry_at = Some(now + retry_in);
            entry.due = normal.map(|_| now + retry_in);
            Health::Faulted {
                failures: entry.failures,
                retry_in,
            }
        }
    }

    /// How many provider instances exist (sampled or paused).
    pub fn instances(&self) -> usize {
        self.entries.len()
    }
}

enum Command {
    Subscribe {
        widget: WidgetId,
        key: ProviderKey,
        provider: Box<dyn Provider>,
        interval: Duration,
        values: Vec<(Key, f64)>,
    },
    Unsubscribe(WidgetId),
    SetActive(WidgetId, bool),
    Replan,
    Poke(Arc<str>),
}

type Sampled = (
    ProviderKey,
    Box<dyn Provider>,
    Result<Vec<(Key, Value)>, ProviderError>,
);

/// The scheduler thread. Dropping it stops the thread and its workers.
pub struct Scheduler {
    commands: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
    /// Worker threads running now, stuck ones included.
    workers: Arc<AtomicUsize>,
}

impl Scheduler {
    /// Starts the scheduler thread, publishing to `bus`.
    pub fn start(bus: Arc<Bus>) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let workers = Arc::new(AtomicUsize::new(0));
        let live = Arc::clone(&workers);
        let thread = std::thread::Builder::new()
            .name("scheduler".into())
            .spawn(move || run(&bus, &rx, &live))?;
        Ok(Self {
            commands: Some(tx),
            thread: Some(thread),
            workers,
        })
    }

    /// Worker threads running now, stuck ones included.
    pub fn workers(&self) -> usize {
        self.workers.load(Ordering::SeqCst)
    }

    fn send(&self, command: Command) {
        // Unbounded, so the UI thread never waits; it fails only once the
        // scheduler has stopped, when there is nothing left to tell it.
        if let Some(tx) = &self.commands {
            let _ = tx.send(command);
        }
    }

    /// `widget` shows `values` (each with its epsilon) from the provider
    /// `key`, wanted every `interval`. `provider` is used only if no
    /// instance with that key exists yet.
    pub fn subscribe(
        &self,
        widget: WidgetId,
        key: ProviderKey,
        provider: Box<dyn Provider>,
        interval: Duration,
        values: Vec<(Key, f64)>,
    ) {
        self.send(Command::Subscribe {
            widget,
            key,
            provider,
            interval,
            values,
        });
    }

    pub fn unsubscribe(&self, widget: WidgetId) {
        self.send(Command::Unsubscribe(widget));
    }

    /// Pauses (a hidden widget) or resumes `widget`'s subscriptions.
    pub fn set_active(&self, widget: WidgetId, active: bool) {
        self.send(Command::SetActive(widget, active));
    }

    /// Samples everything now: after a resume from sleep or a clock change.
    pub fn replan(&self) {
        self.send(Command::Replan);
    }

    /// Samples the providers of `kind` now: Windows said their source
    /// changed (the battery, the power source).
    pub fn poke(&self, kind: &str) {
        self.send(Command::Poke(Arc::from(kind)));
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.commands = None; // the thread sees the channel close
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A sample for the pool, with the flag set if it is abandoned.
type Job = (ProviderKey, Box<dyn Provider>, SampleCtx, Arc<AtomicBool>);

/// The worker threads. They are never joined: one stuck in an abandoned
/// sample would hold up the exit.
struct Pool {
    jobs: Sender<Job>,
    queue: Receiver<Job>,
    done: Sender<Sampled>,
    started: usize,
    live: Arc<AtomicUsize>,
}

impl Pool {
    fn start(done: &Sender<Sampled>, live: &Arc<AtomicUsize>) -> std::io::Result<Self> {
        let (jobs, queue) = crossbeam_channel::unbounded::<Job>();
        let mut pool = Self {
            jobs,
            queue,
            done: done.clone(),
            started: 0,
            live: Arc::clone(live),
        };
        for _ in 0..WORKERS {
            pool.add_worker()?;
        }
        Ok(pool)
    }

    /// One more worker: at the start, and in place of one stuck in an
    /// abandoned sample. The stuck one exits once its sample returns, so
    /// there are [`WORKERS`] plus the ones stuck right now.
    fn add_worker(&mut self) -> std::io::Result<()> {
        let rx = self.queue.clone();
        let done = self.done.clone();
        let live = Arc::clone(&self.live);
        live.fetch_add(1, Ordering::SeqCst);
        let spawned = std::thread::Builder::new()
            .name(format!("worker-{}", self.started))
            .spawn(move || {
                for (key, mut p, mut ctx, abandoned) in rx {
                    let result = sample_caught(p.as_mut(), &mut ctx);
                    if done.send((key, p, result)).is_err() || abandoned.load(Ordering::SeqCst) {
                        break; // replaced while it was stuck
                    }
                }
                live.fetch_sub(1, Ordering::SeqCst);
            });
        if let Err(e) = spawned {
            self.live.fetch_sub(1, Ordering::SeqCst);
            return Err(e);
        }
        self.started += 1;
        Ok(())
    }
}

fn run(bus: &Bus, commands: &Receiver<Command>, live: &Arc<AtomicUsize>) {
    let mut schedule = Schedule::default();
    let (done_tx, done_rx) = crossbeam_channel::unbounded::<Sampled>();
    let mut pool: Option<Pool> = None;
    // The abandoned flag of each sample out on the pool.
    let mut out: HashMap<ProviderKey, Arc<AtomicBool>> = HashMap::new();
    loop {
        let now = Instant::now();
        for (key, mut provider) in schedule.take_due(now) {
            let mut ctx = SampleCtx {
                now: SystemTime::now(),
            };
            if provider.is_blocking() {
                if pool.is_none() {
                    match Pool::start(&done_tx, live) {
                        Ok(p) => pool = Some(p),
                        Err(e) => {
                            tracing::error!(target: "error", "the worker pool could not start: {e}");
                        }
                    }
                }
                let flag = Arc::new(AtomicBool::new(false));
                out.insert(key.clone(), Arc::clone(&flag));
                let unsent = match &pool {
                    Some(p) => p
                        .jobs
                        .send((key, provider, ctx, flag))
                        .err()
                        .map(|e| e.into_inner()),
                    None => Some((key, provider, ctx, flag)),
                };
                if let Some((key, provider, _, _)) = unsent {
                    out.remove(&key);
                    let error = ProviderError("the worker pool is not running".into());
                    deliver(bus, &mut schedule, (key, provider, Err(error)));
                }
            } else {
                let result = sample_caught(provider.as_mut(), &mut ctx);
                deliver(bus, &mut schedule, (key, provider, result));
            }
        }
        for (key, keys) in schedule.take_overdue(Instant::now()) {
            tracing::warn!(target: "provider", "{key} is slow: abandoned after its timeout");
            unavailable(bus, keys, TIMED_OUT);
            if let Some(flag) = out.get(&key) {
                flag.store(true, Ordering::SeqCst);
            }
            if let Some(p) = &mut pool
                && let Err(e) = p.add_worker()
            {
                tracing::error!(target: "error", "no worker could replace a stuck one: {e}");
            }
        }
        let wait = schedule
            .next_wake()
            .map_or(MAX_WAIT, |t| t.saturating_duration_since(Instant::now()))
            .min(MAX_WAIT);
        select! {
            recv(commands) -> c => match c {
                Ok(c) => apply(bus, &mut schedule, c),
                Err(_) => break,
            },
            recv(done_rx) -> d => if let Ok(d) = d {
                out.remove(&d.0);
                deliver(bus, &mut schedule, d);
            },
            default(wait) => {}
        }
    }
}

fn apply(bus: &Bus, schedule: &mut Schedule, command: Command) {
    let now = Instant::now();
    match command {
        Command::Subscribe {
            widget,
            key,
            provider,
            interval,
            values,
        } => {
            let keys = values.iter().map(|(k, _)| k.clone()).collect();
            for (value, epsilon) in values {
                bus.subscribe(widget, value, epsilon);
            }
            // Used only if it becomes the instance; asking costs a lookup.
            let mut provider = provider;
            provider.restore(&|key| bus.last_run(key));
            let fresh = schedule.instances();
            tracing::debug!(target: "provider", "{widget:?} subscribes to {key} every {interval:?}");
            schedule.subscribe(widget, key.clone(), provider, interval, keys, now);
            if schedule.instances() > fresh {
                tracing::info!(target: "provider", "{key} started");
            }
        }
        Command::Unsubscribe(widget) => {
            bus.unsubscribe(widget);
            let before = schedule.instances();
            schedule.unsubscribe(widget);
            let stopped = before - schedule.instances();
            if stopped > 0 {
                tracing::info!(target: "provider", "{stopped} provider(s) stopped: no subscribers left");
            }
        }
        Command::SetActive(widget, active) => {
            schedule.set_active(widget, active, now);
            let what = if active { "resumed" } else { "paused" };
            tracing::info!(target: "provider", "{widget:?}'s subscriptions {what}");
        }
        Command::Replan => {
            schedule.replan(now);
            tracing::info!(target: "provider", "every provider sampled now (resume or clock change)");
        }
        Command::Poke(kind) => {
            schedule.poke(&kind, now);
            tracing::debug!(target: "provider", "{kind} sampled now: its source changed");
        }
    }
}

fn deliver(bus: &Bus, schedule: &mut Schedule, (key, provider, result): Sampled) {
    let health = schedule.finish(
        &key,
        provider,
        result.is_ok(),
        Instant::now(),
        SystemTime::now(),
    );
    match (health, result) {
        (Health::Fine, Ok(values)) => bus.publish(values),
        (Health::Recovered { after }, Ok(values)) => {
            tracing::info!(target: "provider", "{key} recovered after {after} fault(s)");
            bus.publish(values);
        }
        // A slow sample's values were stale before they arrived, and would
        // stand unchanging until the retry: show it timed out instead.
        (Health::Faulted { failures, retry_in }, result) => {
            let (why, reason) = match &result {
                Ok(_) => ("too slow".to_string(), TIMED_OUT),
                Err(e) => (e.to_string(), UNAVAILABLE),
            };
            tracing::warn!(
                target: "provider",
                "{key} faulted ({why}), {failures} in a row; retried in {retry_in:?}"
            );
            unavailable(bus, schedule.keys(&key), reason);
        }
        // Not faulted, but failed: impossible, `finish` saw the error.
        (Health::Fine | Health::Recovered { .. } | Health::Gone, _) => {}
    }
}

/// Marks `keys` unavailable, so their widgets say so instead of showing a
/// value that has stopped changing.
fn unavailable(bus: &Bus, keys: Vec<Key>, reason: &str) {
    let reason: Arc<str> = Arc::from(reason);
    bus.publish(
        keys.into_iter()
            .map(|k| (k, Value::Unavailable(Arc::clone(&reason))))
            .collect(),
    );
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    struct Fake {
        min: Duration,
        align: Option<Duration>,
        blocking: bool,
        dropped: Arc<AtomicBool>,
        samples: Arc<AtomicUsize>,
    }

    impl Fake {
        fn boxed(min: Duration) -> (Box<dyn Provider>, Arc<AtomicBool>) {
            let dropped = Arc::new(AtomicBool::new(false));
            let p = Fake {
                min,
                align: None,
                blocking: false,
                dropped: Arc::clone(&dropped),
                samples: Arc::default(),
            };
            (Box::new(p), dropped)
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    impl Provider for Fake {
        fn kind(&self) -> &'static str {
            "fake"
        }
        fn min_interval(&self) -> Duration {
            self.min
        }
        fn sample(&mut self, _: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
            let n = self.samples.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(vec![("fake.n".into(), Value::Number(n as f64))])
        }
        fn next_due(&self, _: SystemTime, _: Duration) -> Option<Duration> {
            self.align
        }
        fn is_blocking(&self) -> bool {
            self.blocking
        }
    }

    const S: Duration = Duration::from_secs(1);
    fn w(n: u64) -> WidgetId {
        WidgetId(n)
    }
    fn key() -> ProviderKey {
        ProviderKey::plain("fake")
    }
    fn keys() -> Vec<Key> {
        vec!["fake.n".into()]
    }
    fn cycle(s: &mut Schedule, now: Instant) -> usize {
        let due = s.take_due(now);
        let n = due.len();
        for (k, p) in due {
            s.finish(&k, p, true, now, SystemTime::UNIX_EPOCH);
        }
        n
    }

    /// A source Windows reports changes of, like the battery.
    struct OnEvent;

    impl Provider for OnEvent {
        fn kind(&self) -> &'static str {
            "battery"
        }
        fn min_interval(&self) -> Duration {
            S
        }
        fn sample(&mut self, _: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
            Ok(Vec::new())
        }
        fn event_driven(&self) -> bool {
            true
        }
    }

    #[test]
    fn an_event_driven_provider_is_sampled_when_poked_not_on_a_timer() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let battery = ProviderKey::plain("battery");
        s.subscribe(w(1), battery.clone(), Box::new(OnEvent), 5 * S, keys(), t0);
        s.subscribe(w(2), key(), Fake::boxed(S).0, 5 * S, keys(), t0);
        assert_eq!(cycle(&mut s, t0), 2, "both sample at once");
        // Only the timed one is due again, however long it waits.
        assert_eq!(s.next_wake(), Some(t0 + 5 * S));
        assert_eq!(cycle(&mut s, t0 + 5 * S), 1);
        assert_eq!(cycle(&mut s, t0 + 3600 * S), 1);
        // Windows says the battery changed: it alone is due now.
        s.poke("battery", t0 + 3601 * S);
        assert_eq!(s.next_wake(), Some(t0 + 3601 * S));
        assert_eq!(cycle(&mut s, t0 + 3601 * S), 1);
        assert_eq!(cycle(&mut s, t0 + 3602 * S), 0);
        // Hidden and shown again, and a resume from sleep, sample it too.
        s.set_active(w(1), false, t0 + 3603 * S);
        s.poke("battery", t0 + 3604 * S);
        assert_eq!(cycle(&mut s, t0 + 3604 * S), 0, "nobody is looking");
        s.set_active(w(1), true, t0 + 3604 * S);
        assert_eq!(cycle(&mut s, t0 + 3604 * S), 1);
        s.replan(t0 + 3606 * S);
        assert_eq!(cycle(&mut s, t0 + 3606 * S), 2);
    }

    #[test]
    fn an_event_driven_provider_that_faults_is_still_retried() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let battery = ProviderKey::plain("battery");
        s.subscribe(w(1), battery.clone(), Box::new(OnEvent), 5 * S, keys(), t0);
        let (k, p) = s.take_due(t0).pop().unwrap();
        let health = s.finish(&k, p, false, t0, SystemTime::UNIX_EPOCH);
        assert!(matches!(health, Health::Faulted { failures: 1, .. }));
        let retry = s.next_wake().expect("a retry is planned");
        assert!(retry > t0);
        assert_eq!(cycle(&mut s, retry), 1);
        assert_eq!(
            s.next_wake(),
            None,
            "good again: back to waiting for events"
        );
    }

    #[test]
    fn a_new_subscription_is_due_at_once_then_every_interval() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, 5 * S, keys(), t0);
        assert_eq!(s.next_wake(), Some(t0));
        assert_eq!(cycle(&mut s, t0), 1);
        assert_eq!(s.next_wake(), Some(t0 + 5 * S));
        assert_eq!(
            cycle(&mut s, t0 + 4 * S),
            0,
            "an early wake samples nothing"
        );
        assert_eq!(cycle(&mut s, t0 + 5 * S), 1);
    }

    #[test]
    fn subscribers_share_one_instance_at_the_shortest_interval_but_not_below_its_floor() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let (first, first_dropped) = Fake::boxed(2 * S);
        let (second, second_dropped) = Fake::boxed(2 * S);
        s.subscribe(w(1), key(), first, 10 * S, keys(), t0);
        s.subscribe(w(2), key(), second, S, keys(), t0);
        assert_eq!(s.instances(), 1);
        assert!(
            second_dropped.load(Ordering::SeqCst),
            "the second provider is not used"
        );
        assert!(!first_dropped.load(Ordering::SeqCst));
        cycle(&mut s, t0);
        assert_eq!(s.next_wake(), Some(t0 + 2 * S), "1 s asked, 2 s floor");
    }

    #[test]
    fn pausing_keeps_the_instance_and_the_last_unsubscribe_drops_it() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let (p, dropped) = Fake::boxed(S);
        s.subscribe(w(1), key(), p, S, keys(), t0);
        s.subscribe(w(2), key(), Fake::boxed(S).0, 3 * S, keys(), t0);
        cycle(&mut s, t0);
        s.set_active(w(1), false, t0);
        cycle(&mut s, t0);
        assert_eq!(
            s.next_wake(),
            Some(t0 + 3 * S),
            "only the 3 s subscriber is left"
        );
        s.set_active(w(2), false, t0);
        assert_eq!(s.next_wake(), None, "nobody active: not sampled");
        assert!(!dropped.load(Ordering::SeqCst), "paused, not dropped");
        s.set_active(w(1), true, t0 + 10 * S);
        assert_eq!(s.next_wake(), Some(t0 + 10 * S), "a resume samples at once");
        s.unsubscribe(w(1));
        assert!(!dropped.load(Ordering::SeqCst), "w2 still subscribed");
        s.unsubscribe(w(2));
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(s.instances(), 0);
    }

    #[test]
    fn replan_makes_everything_wanted_due_now() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, 60 * S, keys(), t0);
        cycle(&mut s, t0);
        s.replan(t0 + S);
        assert_eq!(s.next_wake(), Some(t0 + S));
    }

    #[test]
    fn a_wall_clock_alignment_overrides_the_interval_and_its_floor() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let p = Box::new(Fake {
            min: S,
            align: Some(Duration::from_millis(7)),
            blocking: false,
            dropped: Arc::default(),
            samples: Arc::default(),
        });
        s.subscribe(w(1), key(), p, S, keys(), t0);
        cycle(&mut s, t0);
        assert_eq!(s.next_wake(), Some(t0 + Duration::from_millis(7)));
    }

    #[test]
    fn a_provider_out_for_sampling_is_not_taken_twice_and_returns_after_an_unsubscribe_dropped() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let (p, dropped) = Fake::boxed(S);
        s.subscribe(w(1), key(), p, S, keys(), t0);
        let mut out = s.take_due(t0);
        assert_eq!(out.len(), 1);
        assert!(s.take_due(t0 + 5 * S).is_empty());
        assert_eq!(
            s.next_wake(),
            Some(t0 + 2 * S),
            "while it is out, only its timeout wakes the scheduler"
        );
        s.unsubscribe(w(1));
        let (k, p) = out.remove(0);
        s.finish(&k, p, true, t0, SystemTime::UNIX_EPOCH);
        assert!(dropped.load(Ordering::SeqCst));
    }

    fn fault(s: &mut Schedule, now: Instant) -> Health {
        let mut due = s.take_due(now);
        assert_eq!(due.len(), 1, "one provider due at {now:?}");
        let (k, p) = due.remove(0);
        s.finish(&k, p, false, now, SystemTime::UNIX_EPOCH)
    }

    #[test]
    fn faults_back_off_5_s_30_s_2_min_then_10_min_and_a_good_sample_resets() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, S, keys(), t0);
        let mut now = t0;
        for (n, secs) in [5, 30, 120, 600, 600].into_iter().enumerate() {
            let h = fault(&mut s, now);
            let retry_in = Duration::from_secs(secs);
            assert_eq!(
                h,
                Health::Faulted {
                    failures: n as u32 + 1,
                    retry_in
                }
            );
            assert_eq!(s.next_wake(), Some(now + retry_in));
            assert_eq!(cycle(&mut s, now + retry_in - S), 0, "not before its retry");
            now += retry_in;
        }
        let mut due = s.take_due(now);
        let (k, p) = due.remove(0);
        assert_eq!(
            s.finish(&k, p, true, now, SystemTime::UNIX_EPOCH),
            Health::Recovered { after: 5 }
        );
        assert_eq!(s.next_wake(), Some(now + S), "back on the normal schedule");
        assert_eq!(
            fault(&mut s, now + S),
            Health::Faulted {
                failures: 1,
                retry_in: 5 * S
            },
            "the count starts again"
        );
    }

    #[test]
    fn a_backoff_never_samples_sooner_than_the_normal_interval() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, 60 * S, keys(), t0);
        assert_eq!(
            fault(&mut s, t0),
            Health::Faulted {
                failures: 1,
                retry_in: 60 * S
            }
        );
    }

    #[test]
    fn a_resume_waits_out_a_fault_but_replan_retries_at_once_and_keeps_the_count() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, S, keys(), t0);
        fault(&mut s, t0);
        s.set_active(w(1), false, t0);
        s.set_active(w(1), true, t0 + S);
        assert_eq!(s.next_wake(), Some(t0 + 5 * S), "resumed at its retry");
        s.subscribe(w(2), key(), Fake::boxed(S).0, S, keys(), t0 + S);
        assert_eq!(
            s.next_wake(),
            Some(t0 + 5 * S),
            "a new subscriber waits too"
        );
        s.replan(t0 + 2 * S);
        assert_eq!(s.next_wake(), Some(t0 + 2 * S));
        assert_eq!(
            fault(&mut s, t0 + 2 * S),
            Health::Faulted {
                failures: 2,
                retry_in: 30 * S
            }
        );
    }

    #[test]
    fn a_sample_past_its_timeout_is_abandoned_and_a_late_return_is_a_fault() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, S, keys(), t0);
        let mut out = s.take_due(t0);
        let timeout = 2 * S; // a local provider's
        assert_eq!(s.next_wake(), Some(t0 + timeout), "it wakes to check");
        assert!(s.take_overdue(t0 + timeout - S).is_empty());
        assert_eq!(s.take_overdue(t0 + timeout), vec![(key(), keys())]);
        assert!(s.take_overdue(t0 + 9 * S).is_empty(), "abandoned once");
        assert_eq!(s.next_wake(), None, "nothing to wait for while it is out");
        let (k, p) = out.remove(0);
        assert_eq!(
            s.finish(&k, p, true, t0 + 9 * S, SystemTime::UNIX_EPOCH),
            Health::Faulted {
                failures: 1,
                retry_in: 5 * S
            },
            "values or not, it was too slow"
        );
        assert_eq!(s.next_wake(), Some(t0 + 14 * S));
    }

    /// Panics, fails or hangs on every sample.
    struct Bad {
        how: &'static str,
        sampled_while_flagged: Arc<AtomicBool>,
    }

    impl Provider for Bad {
        fn kind(&self) -> &'static str {
            "bad"
        }
        fn min_interval(&self) -> Duration {
            Duration::from_millis(10)
        }
        fn sample(&mut self, _: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
            self.sampled_while_flagged
                .store(sampling(), Ordering::SeqCst);
            match self.how {
                "panic" => panic!("a test provider panicking on purpose"),
                "hang" => {
                    std::thread::sleep(Duration::from_secs(3600));
                    Ok(Vec::new())
                }
                "slow" => {
                    std::thread::sleep(Duration::from_millis(100));
                    Ok(vec![("bad.slow".into(), Value::Number(1.0))])
                }
                _ => Err(ProviderError("a test provider failing".into())),
            }
        }
        fn is_blocking(&self) -> bool {
            self.how == "hang"
        }
        fn timeout(&self) -> Duration {
            Duration::from_millis(50)
        }
    }

    fn wait_for(bus: &Bus, key: &str, what: impl Fn(&Value) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !bus.get(key).is_some_and(|v| what(&v)) {
            assert!(
                Instant::now() < deadline,
                "{key} not as expected within 10 s"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_panicking_failing_or_hung_provider_shows_unavailable_and_the_others_keep_sampling() {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let scheduler = Scheduler::start(Arc::clone(&bus)).expect("a thread");
        let flagged = Arc::new(AtomicBool::new(false));
        for (n, how) in ["panic", "error", "hang"].into_iter().enumerate() {
            let key = ProviderKey::plain(how);
            let value: Key = format!("bad.{how}").into();
            let p = Box::new(Bad {
                how,
                sampled_while_flagged: Arc::clone(&flagged),
            });
            scheduler.subscribe(w(n as u64 + 1), key, p, S, vec![(value, 0.0)]);
        }
        let (good, _) = Fake::boxed(Duration::from_millis(10));
        scheduler.subscribe(
            w(9),
            key(),
            good,
            Duration::from_millis(10),
            vec![("fake.n".into(), 0.0)],
        );
        let unavailable = |reason: &'static str| move |v: &Value| matches!(v, Value::Unavailable(r) if &**r == reason);
        wait_for(&bus, "bad.panic", unavailable(UNAVAILABLE));
        wait_for(&bus, "bad.error", unavailable(UNAVAILABLE));
        wait_for(&bus, "bad.hang", unavailable(TIMED_OUT));
        assert!(
            flagged.load(Ordering::SeqCst),
            "sampling() is set inside sample()"
        );
        assert!(!sampling(), "and not outside it");
        let seen = match bus.get("fake.n") {
            Some(Value::Number(x)) => x,
            other => panic!("the good provider published {other:?}"),
        };
        wait_for(
            &bus,
            "fake.n",
            |v| matches!(v, Value::Number(x) if *x > seen + 2.0),
        );
        drop(scheduler); // must not wait for the hung worker
    }

    #[test]
    fn a_slow_sample_s_values_are_not_shown_they_were_stale_before_they_arrived() {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let scheduler = Scheduler::start(Arc::clone(&bus)).expect("a thread");
        let p = Box::new(Bad {
            how: "slow",
            sampled_while_flagged: Arc::default(),
        });
        scheduler.subscribe(
            w(1),
            ProviderKey::plain("slow"),
            p,
            S,
            vec![("bad.slow".into(), 0.0)],
        );
        wait_for(&bus, "bad.slow", |v| !matches!(v, Value::Number(_)));
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            matches!(bus.get("bad.slow"), Some(Value::Unavailable(r)) if &*r == TIMED_OUT),
            "got {:?}",
            bus.get("bad.slow")
        );
    }

    /// A blocking provider that overruns its 50 ms timeout by 50 ms.
    struct Late {
        returned: Arc<AtomicUsize>,
    }

    impl Provider for Late {
        fn kind(&self) -> &'static str {
            "late"
        }
        fn min_interval(&self) -> Duration {
            Duration::from_millis(10)
        }
        fn sample(&mut self, _: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
            std::thread::sleep(Duration::from_millis(100));
            self.returned.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        }
        fn is_blocking(&self) -> bool {
            true
        }
        fn timeout(&self) -> Duration {
            Duration::from_millis(50)
        }
    }

    #[test]
    fn a_worker_replaced_while_stuck_exits_when_its_sample_returns() {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let scheduler = Scheduler::start(Arc::clone(&bus)).expect("a thread");
        let returned = Arc::new(AtomicUsize::new(0));
        let p = Box::new(Late {
            returned: Arc::clone(&returned),
        });
        scheduler.subscribe(
            w(1),
            ProviderKey::plain("late"),
            p,
            S,
            vec![("late".into(), 0.0)],
        );
        let until = |what: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !what() {
                assert!(Instant::now() < deadline, "not within 10 s");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        for cycle in 1..=5 {
            until(&|| returned.load(Ordering::SeqCst) >= cycle);
            std::thread::sleep(Duration::from_millis(50)); // delivered
            assert!(
                scheduler.workers() <= WORKERS + 1,
                "cycle {cycle}: {} workers",
                scheduler.workers()
            );
            scheduler.replan(); // retry now instead of after the backoff
        }
        until(&|| scheduler.workers() == WORKERS);
    }

    #[test]
    fn the_thread_samples_publishes_and_stops() {
        let notified = Arc::new(AtomicUsize::new(0));
        let n = Arc::clone(&notified);
        let bus = Arc::new(Bus::new(Box::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
            true
        })));
        let scheduler = Scheduler::start(Arc::clone(&bus)).expect("a thread");
        let (p, dropped) = Fake::boxed(Duration::from_millis(10));
        scheduler.subscribe(
            w(1),
            key(),
            p,
            Duration::from_millis(10),
            vec![("fake.n".into(), 0.0)],
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(bus.get("fake.n"), Some(Value::Number(x)) if x >= 3.0) {
            assert!(Instant::now() < deadline, "no third sample within 10 s");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(notified.load(Ordering::SeqCst) >= 1);
        assert_eq!(bus.take_dirty(), vec![w(1)]);
        drop(scheduler);
        assert!(
            dropped.load(Ordering::SeqCst),
            "stopping the thread drops its providers"
        );
    }

    #[test]
    fn a_blocking_provider_is_sampled_on_the_worker_pool() {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let scheduler = Scheduler::start(Arc::clone(&bus)).expect("a thread");
        let p = Box::new(Fake {
            min: S,
            align: None,
            blocking: true,
            dropped: Arc::default(),
            samples: Arc::default(),
        });
        scheduler.subscribe(w(1), key(), p, S, vec![("fake.n".into(), 0.0)]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while bus.get("fake.n").is_none() {
            assert!(Instant::now() < deadline, "no sample within 10 s");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
