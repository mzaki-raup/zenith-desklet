//! The supervisor's decisions (DESIGN §11.3, ADR-011): when the host has
//! crashed or hung, how long to wait before starting it again, and when a
//! crash loop means safe mode, or stop. No Windows code: the host process and its
//! heartbeat are behind [`Host`], which `apps/zenith` supplies through
//! `zenith-platform-win`, and tests supply with a fake.

pub mod update;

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
    /// This many ends within `crash_window` is a crash loop: safe mode, and
    /// in safe mode no more starts.
    pub max_restarts: u32,
    pub crash_window: Duration,
    /// No heartbeat for this long is a hang.
    pub hang_timeout: Duration,
    /// Waits before each restart, the last repeated; never empty.
    pub backoff: Vec<Duration>,
    /// After an update: how long the host must run, with a heartbeat, before
    /// the new exe is kept. Until then a hang or a crash loop takes the
    /// update back (docs/specs/updater.md §5, §6).
    pub trial: Option<Duration>,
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
            trial: None,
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
    /// It asked to be started again as usual: the user chose what to do in
    /// safe mode.
    Again,
    /// It exited for the supervisor to put the downloaded update in place.
    Update,
}

impl Ended {
    /// The host's panic hook wrote the report for this end itself.
    pub fn reported_by_host(self) -> bool {
        self == Self::Crashed(PANIC_EXIT_CODE)
    }
}

/// The host process as the supervisor sees it.
pub trait Host {
    /// Starts the host. The heartbeat and what it said start afresh.
    fn spawn(&mut self, start: &Start) -> Result<(), String>;
    /// Waits up to `timeout` for the host to exit: its exit code if it did.
    fn wait(&mut self, timeout: Duration) -> Option<u32>;
    /// When the host last showed it was alive: its last heartbeat, or its
    /// start.
    fn last_beat(&self) -> Instant;
    /// The host said it is exiting on purpose.
    fn said_clean_exit(&self) -> bool;
    /// The host said it is exiting to be started again as usual.
    fn said_again(&self) -> bool;
    /// The host said it is exiting for its update to be put in place.
    fn said_update(&self) -> bool;
    /// What the host that ended was working on, if it had said.
    fn doing(&self) -> Option<String>;
    /// Ends a hung host and waits for it to be gone.
    fn terminate(&mut self);
}

/// One start of the host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// How many restarts came before it; 0 for the first start, and for
    /// one the user asked for.
    pub restart: u32,
    pub safe_mode: Option<SafeMode>,
}

/// Why the host is started in safe mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SafeMode {
    /// What the host was working on in more than half of the crashes.
    pub suspect: Option<String>,
}

/// What the supervisor does, for its log and its reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The host was started.
    Started(Start),
    /// It ended, working on this.
    Ended(Ended, Option<String>),
    /// `ends` crashes or hangs within the crash window: safe mode next.
    Loop { ends: u32, suspect: Option<String> },
    /// Waiting this long before the next start.
    Backoff(Duration),
    /// The host of an update ran its trial: the new exe is kept.
    Proven,
}

/// Why the supervisor stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The host exited on purpose: the supervisor exits too.
    Clean,
    /// `auto_restart` is off and the host ended so.
    NotRestarted(Ended),
    /// `ends` crashes or hangs within the crash window in safe mode too: no
    /// more starts.
    CrashLoop { ends: u32 },
    /// The host could not be started.
    SpawnFailed(String),
    /// The host exited for its update to be put in place.
    Update,
    /// The host of an update on trial hung or crash-looped: the update is
    /// to be taken back.
    RollBack(Ended),
}

/// The ends inside the crash window, and what the host was working on.
#[derive(Debug, Default)]
struct Recent(VecDeque<(Instant, Option<String>)>);

impl Recent {
    /// Records an end at `now` and says how many fall inside `window`.
    fn record(&mut self, now: Instant, window: Duration, doing: Option<String>) -> u32 {
        self.0.push_back((now, doing));
        while self
            .0
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > window)
        {
            self.0.pop_front();
        }
        self.0.len() as u32
    }

    /// What the host was working on in more than half of these ends.
    fn suspect(&self) -> Option<String> {
        let doing = || self.0.iter().filter_map(|(_, doing)| doing.as_ref());
        doing()
            .find(|what| doing().filter(|other| other == what).count() * 2 > self.0.len())
            .cloned()
    }
}

/// Starts the host and watches it until it exits on purpose, a crash loop in
/// safe mode, which the first one starts,
/// or (with `auto_restart` off) its first end. `sleep` waits out a backoff.
pub fn supervise(
    host: &mut dyn Host,
    policy: &Policy,
    sleep: &mut dyn FnMut(Duration),
    on: &mut dyn FnMut(Event),
) -> Outcome {
    let mut recent = Recent::default();
    let mut start = Start::default();
    let mut trial = policy.trial;
    loop {
        if let Err(e) = host.spawn(&start) {
            return Outcome::SpawnFailed(e);
        }
        on(Event::Started(start.clone()));
        let ended = watch(host, policy.hang_timeout, &mut trial, on);
        let doing = host.doing();
        on(Event::Ended(ended, doing.clone()));
        match ended {
            Ended::Clean => return Outcome::Clean,
            Ended::Update => return Outcome::Update,
            Ended::Hung if trial.is_some() => return Outcome::RollBack(ended),
            Ended::Again => {
                recent = Recent::default();
                start = Start::default();
                continue;
            }
            Ended::Crashed(_) | Ended::Hung => {}
        }
        if !policy.auto_restart {
            return Outcome::NotRestarted(ended);
        }
        let ends = recent.record(Instant::now(), policy.crash_window, doing);
        start.restart += 1;
        if ends >= policy.max_restarts {
            if trial.is_some() {
                return Outcome::RollBack(ended);
            }
            if start.safe_mode.is_some() {
                return Outcome::CrashLoop { ends };
            }
            let suspect = recent.suspect();
            on(Event::Loop {
                ends,
                suspect: suspect.clone(),
            });
            recent = Recent::default();
            start.safe_mode = Some(SafeMode { suspect });
            continue;
        }
        let wait = backoff(&policy.backoff, ends);
        on(Event::Backoff(wait));
        sleep(wait);
    }
}

/// Waits for one run of the host to end. Wakes only when the host exits,
/// its heartbeat is due to have come, or its `trial` is over: no polling.
/// A trial ends, and is `None` from then on, once the host has run that
/// long and sent a heartbeat.
fn watch(
    host: &mut dyn Host,
    hang_timeout: Duration,
    trial: &mut Option<Duration>,
    on: &mut dyn FnMut(Event),
) -> Ended {
    let started = Instant::now();
    loop {
        let deadline = host.last_beat() + hang_timeout;
        let mut timeout = deadline.saturating_duration_since(Instant::now());
        if let Some(long) = *trial {
            if started.elapsed() >= long && host.last_beat() > started {
                *trial = None;
                on(Event::Proven);
            } else if started.elapsed() < long {
                timeout = timeout.min(long - started.elapsed());
            }
        }
        if let Some(code) = host.wait(timeout) {
            return if host.said_clean_exit() {
                Ended::Clean
            } else if host.said_again() {
                Ended::Again
            } else if host.said_update() {
                Ended::Update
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
        /// Asks to be started again as usual.
        Again,
        /// Crashes while working on this.
        On(&'static str),
        /// Never beats and never exits.
        Hang,
        /// Asks for its update to be put in place.
        Update,
        /// Beats, and exits on purpose after this many milliseconds.
        Runs(u64),
    }

    struct Fake {
        runs: Vec<Run>,
        now: Option<Run>,
        started: Instant,
        clean: bool,
        terminated: u32,
        spawns: u32,
        starts: Vec<Start>,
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
                starts: Vec::new(),
            }
        }
    }

    impl Host for Fake {
        fn spawn(&mut self, start: &Start) -> Result<(), String> {
            self.starts.push(start.clone());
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
                Some(Run::Clean | Run::Again | Run::Update) => Some(0),
                Some(Run::Runs(long)) => {
                    let left = Duration::from_millis(long).saturating_sub(self.started.elapsed());
                    std::thread::sleep(left.min(timeout));
                    (self.started.elapsed() >= Duration::from_millis(long)).then_some(0)
                }
                Some(Run::On(_)) => Some(3),
                _ => {
                    std::thread::sleep(timeout);
                    None
                }
            }
        }
        fn last_beat(&self) -> Instant {
            match self.now {
                Some(Run::Runs(_)) => Instant::now(),
                _ => self.started,
            }
        }
        fn said_clean_exit(&self) -> bool {
            self.clean || matches!(self.now, Some(Run::Runs(_)))
        }
        fn said_update(&self) -> bool {
            matches!(self.now, Some(Run::Update))
        }
        fn said_again(&self) -> bool {
            matches!(self.now, Some(Run::Again))
        }
        fn doing(&self) -> Option<String> {
            match self.now {
                Some(Run::On(what)) => Some(what.into()),
                _ => None,
            }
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
            [
                Event::Started(Start::default()),
                Event::Ended(Ended::Clean, None)
            ]
        );
        assert!(slept.is_empty());
    }

    #[test]
    fn a_crash_restarts_with_backoff_and_a_clean_exit_then_ends_it() {
        let mut host = Fake::new(&[Run::Exit(3), Run::Exit(0xC000_0005), Run::Clean]);
        let (outcome, events, slept) = run(&mut host, &policy(5));
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(host.spawns, 3);
        assert!(events.contains(&Event::Ended(Ended::Crashed(0xC000_0005), None)));
        assert_eq!(slept, [Duration::from_millis(1), Duration::from_millis(2)]);
    }

    #[test]
    fn exit_code_zero_without_the_message_is_a_crash() {
        let mut host = Fake::new(&[Run::Exit(0), Run::Clean]);
        let (_, events, _) = run(&mut host, &policy(3));
        assert!(events.contains(&Event::Ended(Ended::Crashed(0), None)));
    }

    #[test]
    fn a_crash_loop_starts_safe_mode_and_one_in_safe_mode_stops() {
        let mut host = Fake::new(&[Run::Exit(3)]);
        let (outcome, _, slept) = run(&mut host, &policy(5));
        assert_eq!(outcome, Outcome::CrashLoop { ends: 5 });
        assert_eq!(host.spawns, 10);
        assert_eq!(
            slept,
            [1, 2, 5, 5, 1, 2, 5, 5].map(Duration::from_millis),
            "the last step repeats, and safe mode starts at once"
        );
        let safe = |start: &Start| start.safe_mode.is_some();
        assert!(!host.starts[..5].iter().any(safe));
        assert!(host.starts[5..].iter().all(safe));
    }

    #[test]
    fn what_most_of_the_crashes_were_on_is_the_suspect() {
        let suspect = |runs: &[Run]| {
            let mut host = Fake::new(&[runs, &[Run::Clean]].concat());
            let (outcome, events, _) = run(&mut host, &policy(3));
            assert_eq!(outcome, Outcome::Clean);
            let safe = host.starts[3].safe_mode.clone().expect("safe mode");
            assert!(events.contains(&Event::Loop {
                ends: 3,
                suspect: safe.suspect.clone()
            }));
            safe.suspect
        };
        use Run::{Exit, On};
        assert_eq!(suspect(&[On("a"), On("b"), On("a")]), Some("a".into()));
        assert_eq!(suspect(&[On("a"), Exit(1), On("a")]), Some("a".into()));
        assert_eq!(suspect(&[On("a"), On("b"), On("c")]), None);
        assert_eq!(suspect(&[Exit(1), On("a"), Exit(1)]), None);
    }

    #[test]
    fn a_choice_in_safe_mode_starts_as_usual_with_the_count_at_none() {
        let crash = Run::Exit(3);
        let runs = [crash, crash, crash, Run::Again, crash, crash, Run::Clean];
        let mut host = Fake::new(&runs);
        assert_eq!(run(&mut host, &policy(3)).0, Outcome::Clean);
        let starts: Vec<_> = host
            .starts
            .iter()
            .map(|start| (start.restart, start.safe_mode.is_some()))
            .collect();
        assert_eq!(starts[3..], [(3, true), (0, false), (1, false), (2, false)]);
    }

    #[test]
    fn the_host_asking_for_its_update_ends_the_supervisor_for_the_swap() {
        let mut host = Fake::new(&[Run::Update]);
        let (outcome, events, _) = run(&mut host, &policy(3));
        assert_eq!(outcome, Outcome::Update);
        assert_eq!(events.last(), Some(&Event::Ended(Ended::Update, None)));
        assert_eq!(host.spawns, 1);
    }

    #[test]
    fn an_update_on_trial_is_kept_once_its_host_ran_and_beat() {
        let mut on_trial = policy(3);
        on_trial.trial = Some(Duration::from_millis(60));
        let mut host = Fake::new(&[Run::Runs(200)]);
        let (outcome, events, _) = run(&mut host, &on_trial);
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(events.iter().filter(|e| **e == Event::Proven).count(), 1);
        // A host that exits before the trial is over proves nothing.
        let mut host = Fake::new(&[Run::Runs(10)]);
        let (outcome, events, _) = run(&mut host, &on_trial);
        assert_eq!(outcome, Outcome::Clean);
        assert!(!events.contains(&Event::Proven));
    }

    #[test]
    fn an_update_on_trial_that_hangs_or_crash_loops_is_taken_back() {
        let mut on_trial = policy(3);
        on_trial.trial = Some(Duration::from_secs(30));
        on_trial.hang_timeout = Duration::from_millis(50);
        let mut host = Fake::new(&[Run::Hang]);
        let (outcome, events, _) = run(&mut host, &on_trial);
        assert_eq!(outcome, Outcome::RollBack(Ended::Hung));
        assert_eq!((host.spawns, host.terminated), (1, 1));
        assert!(!events.contains(&Event::Proven));

        // Crashes below the limit are restarts; the limit is a rollback,
        // with no safe mode in between.
        let mut host = Fake::new(&[Run::Exit(3)]);
        let (outcome, _, _) = run(&mut host, &on_trial);
        assert_eq!(outcome, Outcome::RollBack(Ended::Crashed(3)));
        assert_eq!(host.spawns, 3);
        assert!(host.starts.iter().all(|s| s.safe_mode.is_none()));

        // With no update on trial a crash loop is safe mode, as ever.
        let mut host = Fake::new(&[Run::Exit(3)]);
        let (outcome, _, _) = run(&mut host, &policy(3));
        assert_eq!(outcome, Outcome::CrashLoop { ends: 3 });
    }

    #[test]
    fn a_hang_is_terminated_and_counts_toward_the_loop() {
        let mut host = Fake::new(&[Run::Hang, Run::Clean]);
        let started = Instant::now();
        let (outcome, events, _) = run(&mut host, &policy(3));
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(host.terminated, 1);
        assert!(events.contains(&Event::Ended(Ended::Hung, None)));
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
        assert_eq!(recent.record(t, window, None), 1);
        assert_eq!(recent.record(t + Duration::from_secs(60), window, None), 2);
        assert_eq!(recent.record(t + Duration::from_secs(181), window, None), 1);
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
            fn spawn(&mut self, _: &Start) -> Result<(), String> {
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
            fn said_again(&self) -> bool {
                false
            }
            fn said_update(&self) -> bool {
                false
            }
            fn doing(&self) -> Option<String> {
                None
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
