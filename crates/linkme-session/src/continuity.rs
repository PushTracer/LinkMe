//! A fail-closed timer for a running desktop task, not a source of identity.
//! The worker advances its heartbeat; UI reads cannot keep a stalled worker alive.
//! The pure session reducer and Android elapsed-realtime path remain independent.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

const MAX_GAP: Duration = Duration::from_millis(12_600);
const MAX_SKEW: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
struct Reading {
    mono: Instant,
    wall: SystemTime,
}

impl Reading {
    fn sample() -> Self {
        Self {
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }
    fn since(self, prior: Self) -> Option<(Duration, Duration)> {
        Some((
            self.mono.checked_duration_since(prior.mono)?,
            self.wall.duration_since(prior.wall).ok()?,
        ))
    }
}

struct Window {
    first: Reading,
    last: Reading,
    pulse: Reading,
}

impl Window {
    fn start(first: Reading) -> Self {
        Self {
            first,
            last: first,
            pulse: first,
        }
    }
    fn observe(&mut self, now: Reading, heartbeat: bool) -> Option<Duration> {
        // Never subtract a reversed wall clock, even when the difference
        // from the initial sample would still look plausible.
        now.since(self.last)?;
        let (mono, wall) = now.since(self.first)?;
        let (step, wall_step) = now.since(self.pulse)?;
        if mono.abs_diff(wall) >= MAX_SKEW || step.max(wall_step) >= MAX_GAP {
            return None;
        }
        self.last = now;
        if heartbeat {
            self.pulse = now;
        }
        Some(mono.max(wall))
    }
}

/// A new invitation or launcher must make a *new* clock. No reset exists.
/// No date or other wall-clock value is transmitted or stored on disk.
#[derive(Clone)]
pub struct Continuity {
    state: Arc<Mutex<Option<Window>>>,
}

impl Default for Continuity {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(Some(Window::start(Reading::sample())))),
        }
    }
}

impl Continuity {
    fn sample(&self, heartbeat: bool, take: impl FnOnce() -> Reading) -> Option<Duration> {
        // Sample *after* acquiring the lock so competing readers do not look
        // like a clock reversal. A poisoned lock is also terminal.
        let mut guard = self.state.lock().ok()?;
        let value = guard.as_mut()?.observe(take(), heartbeat);
        if value.is_none() {
            *guard = None;
        }
        value
    }
    /// Only the owner task should make progress calls.
    pub fn pulse(&self) -> Option<Duration> {
        self.sample(true, Reading::sample)
    }
    /// The UI and action handlers may check progress, but cannot renew it.
    pub fn elapsed(&self) -> Option<Duration> {
        self.sample(false, Reading::sample)
    }
    /// Explicit interruption has the same one-way semantics as clock loss.
    pub fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            *state = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_at(first: Reading, ms: u64, wall_ms: u64) -> Reading {
        Reading {
            mono: first.mono + Duration::from_millis(ms),
            wall: first.wall + Duration::from_millis(wall_ms),
        }
    }
    fn fixture() -> (Continuity, Reading) {
        let first = Reading::sample();
        (
            Continuity {
                state: Arc::new(Mutex::new(Some(Window::start(first)))),
            },
            first,
        )
    }

    #[test]
    fn faster_elapsed_time_wins_and_small_skew_cannot_extend_access() {
        let (watch, t) = fixture();
        for (mono, wall) in [(40, 41), (110, 110), (500, 498), (3200, 5199)] {
            assert_eq!(
                watch.sample(true, || sample_at(t, mono, wall)),
                Some(Duration::from_millis(mono.max(wall)))
            );
        }
    }

    #[test]
    fn reversal_skew_and_full_stop_latch_across_readers() {
        for (mono, wall) in [
            (1999, 2001),
            (2001, 1999),
            (2001, 4001),
            (4001, 2001),
            (14600, 14600),
        ] {
            let (watch, t) = fixture();
            let viewer = watch.clone();
            assert!(watch.sample(true, || sample_at(t, 2000, 2000)).is_some());
            assert_eq!(viewer.sample(false, || sample_at(t, mono, wall)), None);
            assert_eq!(watch.sample(true, || sample_at(t, 14601, 14601)), None);
            assert!(viewer.elapsed().is_none());
        }
    }

    #[test]
    fn a_busy_ui_is_not_a_heartbeat() {
        let (watch, t) = fixture();
        for ms in [1000, 4000, 10000, 12599] {
            assert!(watch.sample(false, || sample_at(t, ms, ms)).is_some());
        }
        assert_eq!(watch.sample(true, || sample_at(t, 12600, 12600)), None);
    }

    #[test]
    fn steady_full_launcher_duration_and_explicit_interruption() {
        let (watch, t) = fixture();
        for ms in (0..=45 * 60 * 1000).step_by(1000) {
            assert_eq!(
                watch.sample(true, || sample_at(t, ms, ms)),
                Some(Duration::from_millis(ms))
            );
        }
        watch.clone().close();
        assert!(watch.pulse().is_none());
        assert!(watch.elapsed().is_none());
        assert!(Continuity::default().pulse().is_some());
    }
}
