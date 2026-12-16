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

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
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

struct Sub {
    interval: Duration,
    active: bool,
}

struct Entry {
    /// `None` while it is being sampled.
    provider: Option<Box<dyn Provider>>,
    min_interval: Duration,
    subs: HashMap<WidgetId, Sub>,
    due: Option<Instant>,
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
}

/// The timing of every provider instance.
#[derive(Default)]
pub struct Schedule {
    entries: BTreeMap<ProviderKey, Entry>,
}

impl Schedule {
    /// `widget` wants `key` every `interval`. The first subscriber's
    /// `provider` becomes the instance; later ones are dropped. A new or
    /// changed subscription is due at once, so the widget isn't left empty.
    pub fn subscribe(
        &mut self,
        widget: WidgetId,
        key: ProviderKey,
        provider: Box<dyn Provider>,
        interval: Duration,
        now: Instant,
    ) {
        let entry = self.entries.entry(key).or_insert_with(|| Entry {
            min_interval: provider.min_interval(),
            provider: Some(provider),
            subs: HashMap::new(),
            due: None,
        });
        entry.subs.insert(
            widget,
            Sub {
                interval,
                active: true,
            },
        );
        entry.due = Some(now);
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
    /// provider nobody active wants is not sampled, but keeps its state.
    pub fn set_active(&mut self, widget: WidgetId, active: bool, now: Instant) {
        for entry in self.entries.values_mut() {
            if let Some(sub) = entry.subs.get_mut(&widget) {
                sub.active = active;
                entry.due = entry.interval().map(|_| now);
            }
        }
    }

    /// Everything wanted is due now: after a resume from sleep or a clock
    /// change.
    pub fn replan(&mut self, now: Instant) {
        for entry in self.entries.values_mut() {
            entry.due = entry.interval().map(|_| now);
        }
    }

    /// When the scheduler next has something to do.
    pub fn next_wake(&self) -> Option<Instant> {
        self.entries
            .values()
            .filter(|e| e.provider.is_some())
            .filter_map(|e| e.due)
            .min()
    }

    /// Takes out every provider that is due, for sampling.
    pub fn take_due(&mut self, now: Instant) -> Vec<(ProviderKey, Box<dyn Provider>)> {
        let mut due = Vec::new();
        for (key, entry) in &mut self.entries {
            if entry.due.is_some_and(|d| d <= now)
                && let Some(p) = entry.provider.take()
            {
                due.push((key.clone(), p));
            }
        }
        due
    }

    /// Puts a sampled provider back and sets its next due time: its own
    /// `next_due` if it has one, else its interval from `now`.
    pub fn finish(
        &mut self,
        key: &ProviderKey,
        provider: Box<dyn Provider>,
        now: Instant,
        wall: SystemTime,
    ) {
        let Some(entry) = self.entries.get_mut(key) else {
            return; // unsubscribed while it was out
        };
        entry.due = entry
            .interval()
            .map(|i| now + provider.next_due(wall, i).unwrap_or(i));
        entry.provider = Some(provider);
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
}

impl Scheduler {
    /// Starts the scheduler thread, publishing to `bus`.
    pub fn start(bus: Arc<Bus>) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let thread = std::thread::Builder::new()
            .name("scheduler".into())
            .spawn(move || run(&bus, &rx))?;
        Ok(Self {
            commands: Some(tx),
            thread: Some(thread),
        })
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
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.commands = None; // the thread sees the channel close
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Pool {
    jobs: Sender<(ProviderKey, Box<dyn Provider>, SampleCtx)>,
}

impl Pool {
    fn start(done: &Sender<Sampled>) -> std::io::Result<Self> {
        let (jobs, rx) =
            crossbeam_channel::unbounded::<(ProviderKey, Box<dyn Provider>, SampleCtx)>();
        for i in 0..WORKERS {
            let rx = rx.clone();
            let done = done.clone();
            std::thread::Builder::new()
                .name(format!("worker-{i}"))
                .spawn(move || {
                    for (key, mut p, mut ctx) in rx {
                        let result = p.sample(&mut ctx);
                        if done.send((key, p, result)).is_err() {
                            break;
                        }
                    }
                })?;
        }
        Ok(Self { jobs })
    }
}

fn run(bus: &Bus, commands: &Receiver<Command>) {
    let mut schedule = Schedule::default();
    let (done_tx, done_rx) = crossbeam_channel::unbounded::<Sampled>();
    let mut pool: Option<Pool> = None;
    loop {
        let now = Instant::now();
        for (key, mut provider) in schedule.take_due(now) {
            let mut ctx = SampleCtx {
                now: SystemTime::now(),
            };
            if provider.is_blocking() {
                if pool.is_none() {
                    match Pool::start(&done_tx) {
                        Ok(p) => pool = Some(p),
                        Err(e) => {
                            tracing::error!(target: "error", "the worker pool could not start: {e}");
                        }
                    }
                }
                match &pool {
                    Some(p) => {
                        if let Err(e) = p.jobs.send((key.clone(), provider, ctx)) {
                            let (k, p, _) = e.into_inner();
                            schedule.finish(&k, p, Instant::now(), SystemTime::now());
                        }
                    }
                    None => schedule.finish(&key, provider, Instant::now(), SystemTime::now()),
                }
            } else {
                let result = provider.sample(&mut ctx);
                deliver(bus, &mut schedule, (key, provider, result));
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
            for (value, epsilon) in values {
                bus.subscribe(widget, value, epsilon);
            }
            let fresh = schedule.instances();
            tracing::debug!(target: "provider", "{widget:?} subscribes to {key} every {interval:?}");
            schedule.subscribe(widget, key.clone(), provider, interval, now);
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
    }
}

fn deliver(bus: &Bus, schedule: &mut Schedule, (key, provider, result): Sampled) {
    match result {
        Ok(values) => bus.publish(values),
        // Fault isolation, backoff and the unavailable state are FEAT-0017.
        Err(e) => tracing::warn!(target: "provider", "{key} failed to sample: {e}"),
    }
    schedule.finish(&key, provider, Instant::now(), SystemTime::now());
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
    fn cycle(s: &mut Schedule, now: Instant) -> usize {
        let due = s.take_due(now);
        let n = due.len();
        for (k, p) in due {
            s.finish(&k, p, now, SystemTime::UNIX_EPOCH);
        }
        n
    }

    #[test]
    fn a_new_subscription_is_due_at_once_then_every_interval() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        s.subscribe(w(1), key(), Fake::boxed(S).0, 5 * S, t0);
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
        s.subscribe(w(1), key(), first, 10 * S, t0);
        s.subscribe(w(2), key(), second, S, t0);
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
        s.subscribe(w(1), key(), p, S, t0);
        s.subscribe(w(2), key(), Fake::boxed(S).0, 3 * S, t0);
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
        s.subscribe(w(1), key(), Fake::boxed(S).0, 60 * S, t0);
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
        s.subscribe(w(1), key(), p, S, t0);
        cycle(&mut s, t0);
        assert_eq!(s.next_wake(), Some(t0 + Duration::from_millis(7)));
    }

    #[test]
    fn a_provider_out_for_sampling_is_not_taken_twice_and_returns_after_an_unsubscribe_dropped() {
        let t0 = Instant::now();
        let mut s = Schedule::default();
        let (p, dropped) = Fake::boxed(S);
        s.subscribe(w(1), key(), p, S, t0);
        let mut out = s.take_due(t0);
        assert_eq!(out.len(), 1);
        assert!(s.take_due(t0 + 5 * S).is_empty());
        assert_eq!(s.next_wake(), None);
        s.unsubscribe(w(1));
        let (k, p) = out.remove(0);
        s.finish(&k, p, t0, SystemTime::UNIX_EPOCH);
        assert!(dropped.load(Ordering::SeqCst));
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
