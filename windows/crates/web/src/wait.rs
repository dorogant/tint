//! A wait that Spotify asked for.

use std::time::{Duration, Instant, SystemTime};

/// Over as soon as either of two clocks says so. The one that never steps stands still while a Mac sleeps:
/// of ten hours asked for in the evening, most were still to go in the morning. The other is the time of day,
/// which can be set back.
#[derive(Clone, Copy, Debug)]
pub struct Wait(Instant, SystemTime);

impl Wait {
    /// No wait is longer than a day, whatever was asked for.
    pub fn new(length: Duration) -> Wait {
        let length = length.min(Duration::from_secs(86_400));
        Wait(Instant::now() + length, SystemTime::now() + length)
    }

    /// What is left of it, if anything is.
    pub fn left(&self) -> Option<Duration> {
        self.left_at(Instant::now(), SystemTime::now())
    }

    fn left_at(&self, now: Instant, day: SystemTime) -> Option<Duration> {
        let left = self.0.saturating_duration_since(now).min(self.1.duration_since(day).unwrap_or_default());
        (!left.is_zero()).then_some(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_goes_on_while_the_computer_sleeps_and_is_no_longer_when_the_clock_is_set_back() {
        let hours = |count: u64| Duration::from_secs(count * 3600);
        let (now, day) = (Instant::now(), SystemTime::now());
        let wait = Wait::new(hours(10));
        let left = |awake: Duration, day: SystemTime| wait.left_at(now + awake, day).map(|left| (left.as_secs_f64() / 3600.0).round());
        assert_eq!(left(hours(1), day + hours(1)), Some(9.0));
        assert_eq!((left(hours(1), day + hours(9)), left(hours(1), day + hours(11))), (Some(1.0), None));
        assert_eq!((left(hours(1), day - hours(5)), left(hours(11), day - hours(5))), (Some(9.0), None));
    }
}
