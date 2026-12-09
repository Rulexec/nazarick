//! The clock of the use cases.
//!
//! Each time of the app comes from a [`Clock`]. The daemon and the CLI use [`SystemClock`].
//! The tests use a clock with a time that the test sets.

use jiff::Timestamp;

/// The source of the current time.
pub trait Clock: Send + Sync {
    /// The current time.
    fn now(&self) -> Timestamp;
}

/// The clock of the system.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemClock;

impl SystemClock {
    /// A new clock of the system.
    pub const fn new() -> SystemClock {
        SystemClock
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_of_the_system_gives_the_current_time() {
        let before = Timestamp::now();
        let now = SystemClock::new().now();
        let after = Timestamp::now();
        assert!(before <= now);
        assert!(now <= after);
    }
}
