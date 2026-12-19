//! The supervisor's decisions (DESIGN §11.3, ADR-011): when the host has
//! crashed or hung, how long to wait before starting it again, and when a
//! crash loop means stop. No Windows code: the host process and its
//! heartbeat are behind [`Host`], which `apps/zenith` supplies through
//! `zenith-platform-win`, and tests supply with a fake.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Waits between a crash and the next start, the last repeated.
pub const BACKOFF: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

/// The exit code a Rust panic ends a process with. The host's panic hook
/// has written the report already.
pub const PANIC_EXIT_CODE: u32 = 101;

/// How the supervisor reacts (`config.toml` `[recovery]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Starts the host again after a crash or hang; off, the supervisor
    /// ends with the host.
    pub auto_restart: bool,
    /// This many ends within `crash_window` is a crash loop: no more starts.
    pub max_restarts: u32,
    pub crash_window: Duration,
    /// No heartbeat for this long is a hang.
    pub hang_timeout: Duration,
    /// Waits before each restart, the last repeated; never empty.
    pub backoff: Vec<Duration>,
}

impl Policy {
    pub fn new(
        auto_restart: bool,
        max_restarts: u32,
        crash_window: Duration,
        hang_timeout: Duration,
    ) -> Self {
        Self {
            auto_restart,
            max_restarts: max_restarts.max(1),
            crash_window,
            hang_timeout,
            backoff: BACKOFF.to_vec(),
        }
    }
}

/// How one run of the host ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It said it was exiting (tray Exit, logoff), then exited.
    Clean,
    /// It exited without saying so, with this code.
    Crashed(u32),
    /// No heartbeat for `hang_timeout`; the supervisor ended it.
    Hung,
}

impl Ended {
    /// The host's panic hook wrote the report for this end itself.
    pub fn reported_by_host(self) -> bool {
        self == Self::Crashed(PANIC_EXIT_CODE)
    }
}

/// The host process as the supervisor sees it.
pub trait Host {
    /// Starts the host; `restart` is 0 for the first start. The heartbeat
    /// and the clean-exit flag start afresh.
    fn spawn(&mut self, restart: u32) -> Result<(), String>;
    /// Waits up to `timeout` for the host to exit: its exit code if it did.
    fn wait(&mut self, timeout: Duration) -> Option<u32>;
    /// When the host last showed it was alive: its last heartbeat, or its
    /// start.
    fn last_beat(&self) -> Instant;
    /// The host said it is exiting on purpose.
    fn said_clean_exit(&self) -> bool;
    /// Ends a hung host and waits for it to be gone.
    fn terminate(&mut self);
}

/// What the supervisor does, for its log and its reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The host was started; `restart` 0 is the first start.
    Started {
        restart: u32,
    },
    Ended(Ended),
    /// Waiting this long before the next start.
    Backoff(Duration),
}

/// Why the supervisor stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The host exited on purpose: the supervisor exits too.
    Clean,
    /// `auto_restart` is off and the host ended so.
    NotRestarted(Ended),
    /// `ends` crashes or hangs within the crash window: no more starts.
    CrashLoop { ends: u32 },
    /// The host could not be started.
    SpawnFailed(String),
}

/// The ends inside the crash window.
#[derive(Debug, Default)]
struct Recent(VecDeque<Instant>);

impl Recent {
    /// Records an end at `now` and says how many fall inside `window`.
    fn record(&mut self, now: Instant, window: Duration) -> u32 {
        self.0.push_back(now);
        while self
            .0
            .front()
            .is_some_and(|&t| now.duration_since(t) > window)
        {
            self.0.pop_front();
        }
        self.0.len() as u32
    }
}

/// Starts the host and watches it until it exits on purpose, a crash loop,
/// or (with `auto_restart` off) its first end. `sleep` waits out a backoff.
pub fn supervise(
    host: &mut dyn Host,
    policy: &Policy,
    sleep: &mut dyn FnMut(Duration),
    on: &mut dyn FnMut(Event),
) -> Outcome {
    let mut recent = Recent::default();
    let mut restart = 0;
    loop {
        if let Err(e) = host.spawn(restart) {
            return Outcome::SpawnFailed(e);
        }
        on(Event::Started { restart });
        let ended = watch(host, policy.hang_timeout);
        on(Event::Ended(ended));
        if ended == Ended::Clean {
            return Outcome::Clean;
        }
        if !policy.auto_restart {
            return Outcome::NotRestarted(ended);
        }
        let ends = recent.record(Instant::now(), policy.crash_window);
        if ends >= policy.max_restarts {
            return Outcome::CrashLoop { ends };
        }
        let wait = backoff(&policy.backoff, ends);
        on(Event::Backoff(wait));
        sleep(wait);
        restart += 1;
    }
}

/// Waits for one run of the host to end. Wakes only when the host exits
/// or its heartbeat is due to have come: no polling.
fn watch(host: &mut dyn Host, hang_timeout: Duration) -> Ended {
    loop {
        let deadline = host.last_beat() + hang_timeout;
        let timeout = deadline.saturating_duration_since(Instant::now());
        if let Some(code) = host.wait(timeout) {
            return if host.said_clean_exit() {
                Ended::Clean
            } else {
                Ended::Crashed(code)
            };
        }
        // A heartbeat that came while waiting moves the deadline on.
        if Instant::now() >= host.last_beat() + hang_timeout {
            host.terminate();
            return Ended::Hung;
        }
    }
}

/// The wait before the next start, after `ends` ends in the window.
fn backoff(steps: &[Duration], ends: u32) -> Duration {
    let i = (ends.max(1) as usize - 1).min(steps.len().saturating_sub(1));
    steps.get(i).copied().unwrap_or(Duration::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What one run of the fake host does.
    #[derive(Clone, Copy)]
    enum Run {
        Exit(u32),
        Clean,
        /// Never beats and never exits.
        Hang,
    }

    struct Fake {
        runs: Vec<Run>,
        now: Option<Run>,
        started: Instant,
        clean: bool,
        terminated: u32,
        spawns: u32,
    }

    impl Fake {
        fn new(runs: &[Run]) -> Self {
            Self {
                runs: runs.to_vec(),
                now: None,
                started: Instant::now(),
                clean: false,
                terminated: 0,
                spawns: 0,
            }
        }
    }

    impl Host for Fake {
        fn spawn(&mut self, restart: u32) -> Result<(), String> {
            assert_eq!(restart, self.spawns);
            let i = (self.spawns as usize).min(self.runs.len() - 1);
            self.now = Some(self.runs[i]);
            self.spawns += 1;
            self.started = Instant::now();
            self.clean = matches!(self.now, Some(Run::Clean));
            Ok(())
        }
        fn wait(&mut self, timeout: Duration) -> Option<u32> {
            match self.now {
                Some(Run::Exit(code)) => Some(code),
                Some(Run::Clean) => Some(0),
                _ => {
                    std::thread::sleep(timeout);
                    None
                }
            }
        }
        fn last_beat(&self) -> Instant {
            self.started
        }
        fn said_clean_exit(&self) -> bool {
            self.clean
        }
        fn terminate(&mut self) {
            self.terminated += 1;
            self.now = None;
        }
    }

    fn policy(max: u32) -> Policy {
        Policy {
            backoff: vec![
                Duration::from_millis(1),
                Duration::from_millis(2),
                Duration::from_millis(5),
            ],
            ..Policy::new(
                true,
                max,
                Duration::from_secs(120),
                Duration::from_millis(40),
            )
        }
    }

    fn run(host: &mut Fake, policy: &Policy) -> (Outcome, Vec<Event>, Vec<Duration>) {
        let (mut events, mut slept) = (Vec::new(), Vec::new());
        let outcome = supervise(host, policy, &mut |d| slept.push(d), &mut |e| {
            events.push(e)
        });
        (outcome, events, slept)
    }

    #[test]
    fn a_clean_exit_ends_the_supervisor_after_one_start() {
        let mut host = Fake::new(&[Run::Clean]);
        let (outcome, events, slept) = run(&mut host, &policy(3));
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(
            events,
            [Event::Started { restart: 0 }, Event::Ended(Ended::Clean)]
        );
        assert!(slept.is_empty());
    }

    #[test]
    fn a_crash_restarts_with_backoff_and_a_clean_exit_then_ends_it() {
        let mut host = Fake::new(&[Run::Exit(3), Run::Exit(0xC000_0005), Run::Clean]);
        let (outcome, events, slept) = run(&mut host, &policy(5));
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(host.spawns, 3);
        assert!(events.contains(&Event::Ended(Ended::Crashed(0xC000_0005))));
        assert_eq!(slept, [Duration::from_millis(1), Duration::from_millis(2)]);
    }

    #[test]
    fn exit_code_zero_without_the_message_is_a_crash() {
        let mut host = Fake::new(&[Run::Exit(0), Run::Clean]);
        let (_, events, _) = run(&mut host, &policy(3));
        assert!(events.contains(&Event::Ended(Ended::Crashed(0))));
    }

    #[test]
    fn the_crash_loop_stops_at_max_restarts_and_backoff_repeats_its_last_step() {
        let mut host = Fake::new(&[Run::Exit(3)]);
        let (outcome, _, slept) = run(&mut host, &policy(5));
        assert_eq!(outcome, Outcome::CrashLoop { ends: 5 });
        assert_eq!(host.spawns, 5);
        assert_eq!(
            slept,
            [1, 2, 5, 5].map(Duration::from_millis),
            "the last step repeats"
        );
    }

    #[test]
    fn a_hang_is_terminated_and_counts_toward_the_loop() {
        let mut host = Fake::new(&[Run::Hang, Run::Clean]);
        let started = Instant::now();
        let (outcome, events, _) = run(&mut host, &policy(3));
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(host.terminated, 1);
        assert!(events.contains(&Event::Ended(Ended::Hung)));
        assert!(started.elapsed() >= Duration::from_millis(40));
        let mut hangs = Fake::new(&[Run::Hang]);
        assert_eq!(
            run(&mut hangs, &policy(2)).0,
            Outcome::CrashLoop { ends: 2 }
        );
    }

    #[test]
    fn ends_outside_the_window_are_forgotten() {
        let mut recent = Recent::default();
        let t = Instant::now();
        let window = Duration::from_secs(120);
        assert_eq!(recent.record(t, window), 1);
        assert_eq!(recent.record(t + Duration::from_secs(60), window), 2);
        assert_eq!(recent.record(t + Duration::from_secs(181), window), 1);
    }

    #[test]
    fn without_auto_restart_the_first_end_is_the_last() {
        let mut host = Fake::new(&[Run::Exit(3)]);
        let p = Policy {
            auto_restart: false,
            ..policy(3)
        };
        assert_eq!(
            run(&mut host, &p).0,
            Outcome::NotRestarted(Ended::Crashed(3))
        );
        assert_eq!(host.spawns, 1);
    }

    #[test]
    fn a_failed_start_is_reported() {
        struct Broken;
        impl Host for Broken {
            fn spawn(&mut self, _: u32) -> Result<(), String> {
                Err("no exe".into())
            }
            fn wait(&mut self, _: Duration) -> Option<u32> {
                None
            }
            fn last_beat(&self) -> Instant {
                Instant::now()
            }
            fn said_clean_exit(&self) -> bool {
                false
            }
            fn terminate(&mut self) {}
        }
        let outcome = supervise(&mut Broken, &policy(3), &mut |_| {}, &mut |_| {});
        assert_eq!(outcome, Outcome::SpawnFailed("no exe".into()));
    }

    #[test]
    fn only_a_panic_was_reported_by_the_host() {
        assert!(Ended::Crashed(101).reported_by_host());
        assert!(!Ended::Crashed(3).reported_by_host());
        assert!(!Ended::Hung.reported_by_host());
    }
}
