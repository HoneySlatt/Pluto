//! A moment, in milliseconds since the Unix epoch (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).
//!
//! The core reads no clock: whoever needs the time reads it at the edges and passes a
//! [`UnixMillis`] in. It is shown to people and recorded in logs, never used to order what a log
//! holds, which its sequence orders (docs/adr/0065-the-session-logs-lasting-rules.md).

use std::fmt;

/// Milliseconds since 1970-01-01T00:00:00Z, UTC, leap seconds not counted. Negative before 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct UnixMillis(pub i64);

impl UnixMillis {
    /// This moment plus `millis`, saturating at the type's bounds.
    pub const fn plus(self, millis: i64) -> Self {
        Self(self.0.saturating_add(millis))
    }

    /// How many milliseconds `earlier` is before this moment, negative when it is after.
    pub const fn since(self, earlier: Self) -> i64 {
        self.0.saturating_sub(earlier.0)
    }
}

impl fmt::Display for UnixMillis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ms after the Unix epoch", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_saturates_instead_of_overflowing() {
        assert_eq!(UnixMillis(i64::MAX).plus(1), UnixMillis(i64::MAX));
        assert_eq!(UnixMillis(i64::MIN).since(UnixMillis(1)), i64::MIN);
        assert_eq!(UnixMillis(1_500).since(UnixMillis(1_000)), 500);
    }
}
