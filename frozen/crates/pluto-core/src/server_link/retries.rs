//! When a server that was lost, or did not answer at launch, is tried again. The delays are those
//! of T3's clients (`client-runtime/src/connection/supervisor.ts`): the tries slow down to one
//! every few minutes, stop while the machine has no network, and start over at once when a network
//! comes, the client comes to the front or the owner asks.

use std::time::{Duration, Instant, SystemTime};

/// The most a live session that was just lost waits.
const JUST_LOST: Duration = Duration::from_millis(250);
pub(super) const BASE: Duration = Duration::from_secs(1);
const CEILING: Duration = Duration::from_secs(300);
/// A connection shorter than this does not start the delays over: a server
/// that takes it and drops it would be tried in a loop.
pub(super) const STABLE: Duration = Duration::from_secs(30);
/// By how much the wall clock goes on more than [`Instant`], which stops while the machine sleeps,
/// before the machine is taken to have slept. A clock set forward looks the same: it costs a try.
const SLEPT: Duration = Duration::from_secs(5);

/// The wait before the next try, after `failures` in a row: half of a
/// ceiling that doubles, and a part of the other half by `chance` (0 to 1),
/// so that clients of one server do not all come back together.
fn delay(failures: u32, chance: f64) -> Duration {
    let ceiling = match failures {
        0 => JUST_LOST,
        // 2^9 seconds is past the ceiling.
        _ => (BASE * (1 << failures.min(9))).min(CEILING),
    };
    let chance = if chance.is_nan() { 0.0 } else { chance };
    ceiling.mul_f64(0.5 + chance.clamp(0.0, 1.0) / 2.0)
}

fn chance() -> f64 {
    // The last four bytes of a random UUID are all random.
    f64::from(uuid::Uuid::new_v4().as_u128() as u32) / f64::from(u32::MAX)
}

/// The next try.
pub(super) struct Planned {
    wait: Duration,
    pub at: Instant,
    /// When it was planned, by both clocks.
    pub since: (Instant, SystemTime),
    told: bool,
}

#[derive(Default)]
pub(super) struct Retries {
    /// Failures in a row, short connections included.
    pub failures: u32,
    /// When the present connection synchronized.
    pub since: Option<Instant>,
    /// The machine's network, none when it has none.
    pub network: Option<i64>,
    /// Until the try starts.
    pub planned: Option<Planned>,
}

impl Retries {
    /// Another connection takes the place of the present one, or none does.
    pub fn replaced(&mut self) {
        self.since = None;
        self.planned = None;
    }

    /// The connection synchronized.
    pub fn reached(&mut self) {
        self.since = Some(Instant::now());
    }

    /// The connection ended or never started: plans the next try, unless
    /// there is no network to try on.
    pub fn failed(&mut self) {
        let lasted = self.since.take().is_some_and(|at| at.elapsed() >= STABLE);
        self.failures = if lasted {
            0
        } else {
            self.failures.saturating_add(1)
        };
        self.planned = None;
        if self.network.is_some() {
            self.plan(delay(self.failures, chance()));
        }
    }

    pub fn plan(&mut self, wait: Duration) {
        let now = Instant::now();
        self.planned = Some(Planned {
            wait,
            at: now + wait,
            since: (now, SystemTime::now()),
            told: false,
        });
    }

    pub fn slept(&self) -> bool {
        self.planned.as_ref().is_some_and(|planned| {
            let (awake, wall) = planned.since;
            // A clock set back says nothing of a sleep.
            let wall = wall.elapsed().unwrap_or_default();
            wall > awake.elapsed() + SLEPT
        })
    }

    pub fn sleep_through(&mut self, long: Duration) {
        if let Some(planned) = &mut self.planned {
            planned.since.1 -= long;
        }
    }

    pub fn take_wait(&mut self) -> Option<Duration> {
        let planned = self.planned.as_mut()?;
        (!std::mem::replace(&mut planned.told, true)).then_some(planned.wait)
    }

    /// Nothing waits any more, and the next failure counts as the first.
    pub fn start_over(&mut self) {
        self.failures = 0;
        self.planned = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tries_slow_down_to_a_ceiling() {
        let ms = |failures, chance| delay(failures, chance).as_millis();
        // A live session just lost is tried almost at once.
        assert_eq!((ms(0, 0.0), ms(0, 1.0)), (125, 250));
        // Then the ceiling doubles, half of it left to chance.
        assert_eq!((ms(1, 0.0), ms(1, 1.0)), (1_000, 2_000));
        assert_eq!((ms(2, 0.0), ms(2, 1.0)), (2_000, 4_000));
        assert_eq!((ms(8, 0.0), ms(8, 1.0)), (128_000, 256_000));
        // Up to five minutes, however long the server stays away.
        for failures in [9, 10, 31, 32, 33, 64, u32::MAX] {
            assert_eq!(
                (ms(failures, 0.0), ms(failures, 1.0)),
                (150_000, 300_000),
                "{failures}"
            );
        }
        // Chance out of its range changes nothing.
        assert_eq!((ms(1, -1.0), ms(1, 9.0)), (1_000, 2_000));
        assert_eq!(ms(1, f64::NAN), 1_000);
    }
}
