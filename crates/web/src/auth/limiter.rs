//! Login rate limiting: a fixed window of failed attempts per client address.
//!
//! A client that fails [`MAX_FAILURES`] times within [`WINDOW`] of its first
//! failure is refused until that window ends; a successful login clears its
//! count. At most [`MAX_TRACKED`] addresses are tracked: past that, new
//! addresses share one window, so a flood of addresses costs bounded memory
//! (and can at worst slow logins down for everyone, never let a guess through).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Failed logins allowed within one window.
pub const MAX_FAILURES: u32 = 5;
/// How long a window lasts, from its first failure.
pub const WINDOW: Duration = Duration::from_mins(15);
/// Addresses tracked before new ones share a window.
const MAX_TRACKED: usize = 10_000;

/// A client: its address, or `None` for requests without one (and for the
/// shared overflow window).
type Client = Option<IpAddr>;

#[derive(Clone, Copy, Debug)]
struct Window {
    started: Instant,
    failures: u32,
}

impl Window {
    /// The time left in this window at `now`, or `None` once it is over.
    fn remaining(&self, now: Instant) -> Option<Duration> {
        WINDOW.checked_sub(now.saturating_duration_since(self.started)).filter(|d| !d.is_zero())
    }
}

/// Failed logins per client, in memory: a restart forgets them.
#[derive(Debug, Default)]
pub struct Limiter {
    windows: Mutex<HashMap<Client, Window>>,
}

impl Limiter {
    /// `Ok` when `client` may try to log in at `now`, else how long it must wait.
    pub fn check(&self, client: Client, now: Instant) -> Result<(), Duration> {
        let windows = self.lock();
        let key = key(&windows, client);
        match windows.get(&key) {
            Some(window) if window.failures >= MAX_FAILURES => {
                window.remaining(now).map_or(Ok(()), Err)
            }
            _ => Ok(()),
        }
    }

    /// Records a failed login by `client` at `now`.
    pub fn fail(&self, client: Client, now: Instant) {
        let mut windows = self.lock();
        if windows.len() >= MAX_TRACKED {
            windows.retain(|_, window| window.remaining(now).is_some());
        }
        let key = key(&windows, client);
        let window = windows.entry(key).or_insert(Window { started: now, failures: 0 });
        if window.remaining(now).is_none() {
            *window = Window { started: now, failures: 0 };
        }
        window.failures = window.failures.saturating_add(1);
        drop(windows);
    }

    /// Clears `client`'s failures after it logged in.
    pub fn succeed(&self, client: Client) {
        self.lock().remove(&client);
    }

    /// The map, even if a thread panicked holding it: every update leaves it
    /// consistent.
    fn lock(&self) -> MutexGuard<'_, HashMap<Client, Window>> {
        self.windows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The window `client` counts against: its own, or the shared one once the
/// map is full and it has none yet.
fn key(windows: &HashMap<Client, Window>, client: Client) -> Client {
    if windows.len() < MAX_TRACKED || windows.contains_key(&client) { client } else { None }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};

    use super::{Limiter, MAX_FAILURES, MAX_TRACKED, WINDOW};

    const A: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)));
    const B: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2)));

    fn later(at: Instant, by: Duration) -> Instant {
        at.checked_add(by).unwrap()
    }

    fn fail_times(limiter: &Limiter, client: Option<IpAddr>, n: u32, at: Instant) {
        for _ in 0..n {
            limiter.fail(client, at);
        }
    }

    #[test]
    fn blocks_after_max_failures_until_the_window_ends() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES - 1, start);
        assert_eq!(limiter.check(A, start), Ok(()));

        limiter.fail(A, start);
        let wait = limiter.check(A, later(start, Duration::from_secs(60))).unwrap_err();
        assert_eq!(wait, WINDOW.checked_sub(Duration::from_secs(60)).unwrap());
        assert_eq!(limiter.check(B, start), Ok(()), "other clients are unaffected");
        assert_eq!(limiter.check(A, later(start, WINDOW)), Ok(()));
    }

    #[test]
    fn a_failure_after_the_window_starts_a_new_one() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES - 1, start);
        let next = later(start, WINDOW);
        limiter.fail(A, next);
        assert_eq!(limiter.check(A, next), Ok(()));
    }

    #[test]
    fn success_clears_the_count() {
        let limiter = Limiter::default();
        let start = Instant::now();
        fail_times(&limiter, A, MAX_FAILURES, start);
        limiter.succeed(A);
        assert_eq!(limiter.check(A, start), Ok(()));
    }

    #[test]
    fn past_the_cap_new_clients_share_one_window() {
        let limiter = Limiter::default();
        let start = Instant::now();
        for n in 0..MAX_TRACKED {
            let n = u32::try_from(n).unwrap();
            limiter.fail(Some(IpAddr::V4(Ipv4Addr::from(n))), start);
        }
        fail_times(&limiter, A, MAX_FAILURES, start);
        assert!(limiter.check(A, start).is_err());
        assert!(limiter.check(B, start).is_err(), "B shares the overflow window");
        assert_eq!(limiter.lock().len(), MAX_TRACKED + 1);

        // Once the old windows are over they are dropped to make room.
        let next = later(start, WINDOW);
        limiter.fail(B, next);
        assert_eq!(limiter.lock().len(), 1);
    }
}
