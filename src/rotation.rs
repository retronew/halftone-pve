//! Page rotation has its own clock. A countdown tick never represents a data sample.
use std::time::{Duration, Instant};

pub struct Rotation {
    period: Duration,
    left: Duration,
    last: Option<Instant>,
}

impl Rotation {
    pub fn new(seconds: u32) -> Self {
        let period = Duration::from_secs(seconds.into());
        Self {
            period,
            left: period,
            last: None,
        }
    }

    pub fn reset(&mut self) {
        self.left = self.period;
        self.last = None;
    }

    /// Advance once at most, so a stalled terminal never skips through several views.
    pub fn tick(&mut self, now: Instant, running: bool) -> bool {
        let previous = self.last;
        self.last = running.then_some(now);
        if let Some(last) = previous {
            self.left = self
                .left
                .saturating_sub(now.saturating_duration_since(last));
        }
        if running && self.left.is_zero() {
            self.left = self.period;
            return true;
        }
        false
    }

    pub fn seconds(&self) -> u64 {
        self.left.as_secs() + u64::from(self.left.subsec_nanos() != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_keep_fractional_time_and_skip_no_pages() {
        let mut clock = Rotation::new(5);
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert!(!clock.tick(at(0), true));
        assert!(!clock.tick(at(999), true));
        assert_eq!(clock.seconds(), 5);
        assert!(!clock.tick(at(1250), false));
        assert_eq!(clock.seconds(), 4);
        assert!(!clock.tick(at(11250), true));
        assert!(!clock.tick(at(14999), true));
        assert_eq!(clock.seconds(), 1);
        assert!(clock.tick(at(15000), true));
        assert_eq!(clock.seconds(), 5);
        assert!(clock.tick(at(70000), true));
        assert!(!clock.tick(at(70000), true));
        assert!(!clock.tick(at(73500), true));
        clock.reset();
        assert_eq!(clock.seconds(), 5);
        assert!(!clock.tick(at(90000), true));
    }
}
