//! The frame clock (DESIGN §13.4): frames are asked for only while an
//! animation runs, no more often than its rate, and not at all otherwise.
//! It keeps no time of its own: whoever draws tells it when each draw
//! began and ended, and sets its timer by the answer.

use std::time::Duration;

/// The clock started or stopped with this draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockEvent {
    Started,
    /// How many frames were drawn while it ran, and for how long; how
    /// many took longer to draw than a frame lasts, the longest draw, and
    /// the time spent drawing in all (the animation log, DESIGN §12.1).
    Stopped {
        frames: u32,
        ran: Duration,
        slow: u32,
        longest: Duration,
        drawing: Duration,
    },
}

pub struct FrameClock {
    interval: Duration,
    /// When it started, while it runs.
    started: Option<Duration>,
    frames: u32,
    slow: u32,
    longest: Duration,
    drawing: Duration,
}

impl FrameClock {
    /// A clock of at most `fps` frames a second.
    pub fn new(fps: u32) -> Self {
        Self {
            interval: Duration::from_secs(1) / fps.max(1),
            started: None,
            frames: 0,
            slow: 0,
            longest: Duration::ZERO,
            drawing: Duration::ZERO,
        }
    }

    /// At most `fps` frames a second from the next draw.
    pub fn set_rate(&mut self, fps: u32) {
        self.interval = Duration::from_secs(1) / fps.max(1);
    }

    pub fn is_running(&self) -> bool {
        self.started.is_some()
    }

    /// Call after every draw, with when it `began` and `ended` (since any
    /// fixed moment) and whether an animation is still `animating`.
    /// Returns how long to wait before the next frame — `None` when
    /// nothing moves, and the next draw waits for a value — and whether
    /// the clock started or stopped.
    pub fn drawn(
        &mut self,
        began: Duration,
        ended: Duration,
        animating: bool,
    ) -> (Option<Duration>, Option<ClockEvent>) {
        let took = ended.saturating_sub(began);
        if animating || self.started.is_some() {
            if self.started.is_none() {
                self.slow = 0;
                self.longest = Duration::ZERO;
                self.drawing = Duration::ZERO;
            }
            self.slow += u32::from(took > self.interval);
            self.longest = self.longest.max(took);
            self.drawing += took;
        }
        let event = match (self.started, animating) {
            (None, true) => {
                self.started = Some(began);
                self.frames = 0;
                Some(ClockEvent::Started)
            }
            (Some(_), true) => {
                self.frames += 1;
                None
            }
            (Some(started), false) => {
                self.started = None;
                Some(ClockEvent::Stopped {
                    frames: self.frames + 1,
                    ran: ended.saturating_sub(started),
                    slow: self.slow,
                    longest: self.longest,
                    drawing: self.drawing,
                })
            }
            (None, false) => None,
        };
        // The time the draw took comes out of the wait, so a slow frame
        // doesn't slow the rate; a timer needs at least a millisecond.
        let wait = animating.then(|| {
            self.interval
                .saturating_sub(took)
                .max(Duration::from_millis(1))
        });
        (wait, event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn it_runs_only_while_something_animates() {
        let mut clock = FrameClock::new(60);
        // A value was drawn and nothing moves: no next frame.
        assert_eq!(clock.drawn(ms(0), ms(1), false), (None, None));
        assert!(!clock.is_running());
        // A meter began to move.
        let (wait, event) = clock.drawn(ms(1000), ms(1001), true);
        assert!(wait.is_some());
        assert_eq!(event, Some(ClockEvent::Started));
        assert!(clock.is_running());
        // Still moving: no event, another frame.
        let (wait, event) = clock.drawn(ms(1017), ms(1018), true);
        assert!(wait.is_some());
        assert_eq!(event, None);
    }

    #[test]
    fn it_stops_when_the_last_animation_ends() {
        let mut clock = FrameClock::new(60);
        clock.drawn(ms(0), ms(1), true);
        clock.drawn(ms(17), ms(18), true);
        clock.drawn(ms(33), ms(34), true);
        let (wait, event) = clock.drawn(ms(50), ms(51), false);
        assert_eq!(wait, None);
        assert_eq!(
            event,
            Some(ClockEvent::Stopped {
                frames: 3,
                ran: ms(51),
                slow: 0,
                longest: ms(1),
                drawing: ms(4),
            })
        );
        assert!(!clock.is_running());
        // And stays stopped.
        assert_eq!(clock.drawn(ms(1000), ms(1001), false), (None, None));
    }

    #[test]
    fn a_run_counts_its_slow_frames_and_its_longest_draw() {
        let mut clock = FrameClock::new(60);
        clock.drawn(ms(0), ms(2), true);
        clock.drawn(ms(17), ms(40), true); // 23 ms: longer than a sixtieth
        let (_, event) = clock.drawn(ms(50), ms(53), false);
        assert_eq!(
            event,
            Some(ClockEvent::Stopped {
                frames: 2,
                ran: ms(53),
                slow: 1,
                longest: ms(23),
                drawing: ms(28),
            })
        );
        // The next run starts its counts afresh.
        clock.drawn(ms(100), ms(101), true);
        let (_, event) = clock.drawn(ms(117), ms(118), false);
        assert!(matches!(
            event,
            Some(ClockEvent::Stopped { slow: 0, longest, drawing, .. }) if longest == ms(1) && drawing == ms(2)
        ));
    }

    #[test]
    fn frames_are_no_closer_together_than_the_rate() {
        let mut clock = FrameClock::new(60);
        // A draw that took 2 ms waits for the rest of a sixtieth.
        let (wait, _) = clock.drawn(ms(0), ms(2), true);
        let wait = wait.unwrap();
        assert!(wait + ms(2) >= Duration::from_secs(1) / 60);
        assert!(wait + ms(2) <= Duration::from_secs(1) / 60 + ms(1));
        // A draw slower than a frame still leaves the timer something.
        let (wait, _) = clock.drawn(ms(100), ms(140), true);
        assert_eq!(wait, Some(ms(1)));
        // Half the rate, twice the wait.
        let mut slow = FrameClock::new(30);
        let (wait, _) = slow.drawn(ms(0), ms(0), true);
        assert_eq!(wait, Some(Duration::from_secs(1) / 30));
    }
}
