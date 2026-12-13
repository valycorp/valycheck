//! Login rate limiting: a fixed window of failed attempts per client address.
//!
//! Past [`MAX_TRACKED`] addresses, new ones share one window, bounding memory. An
//! attempt counts as a failure *before* it is verified, so guesses in flight at
//! once cannot all pass before the first failures land.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Failed logins allowed within one window.
pub const MAX_FAILURES: u32 = 5;
/// How long a window lasts, from its first failure.
pub const WINDOW: Duration = Duration::from_mins(15);
const MAX_TRACKED: usize = 10_000;

/// A client's address; `None` also keys the shared overflow window.
type Client = Option<IpAddr>;

#[derive(Clone, Copy, Debug)]
struct Window {
    started: Instant,
    failures: u32,
}

impl Window {
    fn remaining(&self, now: Instant) -> Option<Duration> {
        WINDOW.checked_sub(now.saturating_duration_since(self.started)).filter(|d| !d.is_zero())
    }
}

/// Failed logins per client, in memory: a restart forgets them.
#[derive(Debug, Default)]
pub struct Limiter {
    windows: Mutex<HashMap<Client, Window>>,
}

/// One attempt, already counted as a failure. Dropping it keeps the failure,
/// so an attempt that ends early still counts.
#[derive(Debug)]
#[must_use = "an attempt counts as a failure until it is succeeded or released"]
pub struct Attempt<'a> {
    limiter: &'a Limiter,
    client: Client,
    key: Client,
    started: Instant,
}

impl Limiter {
    /// Counts an attempt as a failure, or returns how long `client` must wait.
    pub fn attempt(&self, client: Client, now: Instant) -> Result<Attempt<'_>, Duration> {
        let mut windows = self.lock();
        if windows.len() >= MAX_TRACKED {
            windows.retain(|_, window| window.remaining(now).is_some());
        }
        let key = key(&windows, client);
        let window = windows.entry(key).or_insert(Window { started: now, failures: 0 });
        if window.remaining(now).is_none() {
            *window = Window { started: now, failures: 0 };
        }
        if window.failures >= MAX_FAILURES {
            return Err(window.remaining(now).unwrap_or_default());
        }
        window.failures = window.failures.saturating_add(1);
        let started = window.started;
        drop(windows);
        Ok(Attempt { limiter: self, client, key, started })
    }

    /// Panics on a poisoned map rather than decide logins on a half-updated count.
    fn lock(&self) -> MutexGuard<'_, HashMap<Client, Window>> {
        #[expect(clippy::expect_used, reason = "a poisoned limiter must not decide logins")]
        self.windows.lock().expect("login limiter mutex poisoned")
    }
}

impl Attempt<'_> {
    /// The attempt failed: the counted failure stays.
    pub fn fail(self) {
        let Self { .. } = self;
    }

    /// Clears the client's failures; in the shared overflow window, only its own attempt.
    pub fn succeed(self) {
        if self.key == self.client {
            self.limiter.lock().remove(&self.client);
        } else {
            self.release();
        }
    }

    /// Right password, second factor pending: takes this attempt back; earlier failures stay.
    pub fn release(self) {
        let mut windows = self.limiter.lock();
        // A window started since belongs to later attempts.
        if let Some(window) = windows.get_mut(&self.key)
            && window.started == self.started
        {
            window.failures = window.failures.saturating_sub(1);
            if window.failures == 0 {
                windows.remove(&self.key);
            }
        }
    }
}

fn key(windows: &HashMap<Client, Window>, client: Client) -> Client {
    if windows.len() < MAX_TRACKED || windows.contains_key(&client) { client } else { None }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};

    use super::{Attempt, Limiter, MAX_FAILURES, MAX_TRACKED, WINDOW};

    const A: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)));
    const B: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2)));

    fn later(at: Instant, by: Duration) -> Instant {
        at.checked_add(by).unwrap()
    }

    fn fail_times(limiter: &Limiter, client: Option<IpAddr>, n: u32, at: Instant) {
        for _ in 0..n {
            limiter.attempt(client, at).unwrap().fail();
        }
    }

    fn allowed(limiter: &Limiter, client: Option<IpAddr>, at: Instant) -> Result<(), Duration> {
        limiter.attempt(client, at).map(Attempt::release)
    }

    #[test]
    fn blocks_after_max_failures_until_the_window_ends() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES - 1, start);
        assert_eq!(allowed(&limiter, A, start), Ok(()));

        fail_times(&limiter, A, 1, start);
        let wait = allowed(&limiter, A, later(start, Duration::from_secs(60))).unwrap_err();
        assert_eq!(wait, WINDOW.checked_sub(Duration::from_secs(60)).unwrap());
        assert_eq!(allowed(&limiter, B, start), Ok(()), "other clients are unaffected");
        assert_eq!(allowed(&limiter, A, later(start, WINDOW)), Ok(()));
    }

    #[test]
    fn attempts_in_flight_count_before_their_outcome() {
        let limiter = Limiter::default();
        let start = Instant::now();
        let in_flight: Vec<Attempt<'_>> =
            (0..MAX_FAILURES).map(|_| limiter.attempt(A, start).unwrap()).collect();
        assert!(limiter.attempt(A, start).is_err(), "no outcome yet, and still refused");
        in_flight.into_iter().for_each(Attempt::release);
        assert_eq!(allowed(&limiter, A, start), Ok(()));
        assert!(limiter.lock().is_empty(), "released attempts leave nothing behind");
    }

    #[test]
    fn a_failure_after_the_window_starts_a_new_one() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES - 1, start);
        let next = later(start, WINDOW);
        fail_times(&limiter, A, 1, next);
        assert_eq!(allowed(&limiter, A, next), Ok(()));
    }

    #[test]
    fn success_clears_the_count() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES - 1, start);
        limiter.attempt(A, start).unwrap().succeed();
        assert!(limiter.lock().is_empty());
    }

    #[test]
    fn release_keeps_earlier_failures() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES - 1, start);
        limiter.attempt(A, start).unwrap().release();
        fail_times(&limiter, A, 1, start);
        assert!(allowed(&limiter, A, start).is_err());
    }

    #[test]
    fn past_the_cap_new_clients_share_one_window() {
        let limiter = Limiter::default();
        let start = Instant::now();
        for n in 0..MAX_TRACKED {
            let n = u32::try_from(n).unwrap();
            fail_times(&limiter, Some(IpAddr::V4(Ipv4Addr::from(n))), 1, start);
        }
        fail_times(&limiter, A, MAX_FAILURES, start);
        assert!(allowed(&limiter, A, start).is_err());
        assert!(allowed(&limiter, B, start).is_err(), "B shares the overflow window");
        assert_eq!(limiter.lock().len(), MAX_TRACKED + 1);

        // Once the old windows are over they are dropped to make room.
        let next = later(start, WINDOW);
        fail_times(&limiter, B, 1, next);
        assert_eq!(limiter.lock().len(), 1);
    }
}
