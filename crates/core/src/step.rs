//! The health state machine: how one check outcome moves a monitor's health.

use std::mem::discriminant;

use jiff::Timestamp;

use crate::{Health, Outcome, Verdict};

/// A change in the kind of a monitor's health, such as Up to Pending or
/// Pending to Down.
///
/// [`step`] emits one whenever the health moves between [`Health::Up`],
/// [`Health::Pending`] and [`Health::Down`]; a retry that only raises the
/// pending attempt count is not a transition. A beat that carries a
/// transition is an important beat. Transitions are the only notification
/// trigger: an alert fires on a transition to [`Health::Down`] and resolves
/// on one from it, so a monitor that recovers while still pending notifies
/// nobody.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Transition {
    /// The health before the beat.
    pub from: Health,
    /// The health after the beat; never the same kind as `from`.
    pub to: Health,
    /// When the beat that caused it ran.
    pub at: Timestamp,
}

/// The health that follows `prev` once `outcome` is in, and the transition,
/// if any, that the move makes.
///
/// `retries` is how many consecutive failures the monitor tolerates as
/// [`Health::Pending`]: with `retries = n` the monitor is down on the
/// `n + 1`th consecutive failure, and with `retries = 0` on the first. One
/// passing check brings it back up from pending or down. `at` is when the
/// check ran and stamps the transition.
///
/// [`Health::Maintenance`] and [`Health::Paused`] ignore outcomes: the
/// health stays as it is and no transition is emitted, so neither state can
/// alert. Entering and leaving them is the caller's decision, not an outcome's:
/// it sets the health directly, and a monitor leaving either state (like a new
/// one) starts again from [`Health::Up`], so its first failing check is a
/// transition like any other.
#[must_use = "the new health and the transition are lost if the result is dropped"]
pub fn step(
    prev: Health,
    outcome: &Outcome,
    retries: u8,
    at: Timestamp,
) -> (Health, Option<Transition>) {
    let next = next_health(prev, &outcome.verdict, retries);
    let changed = discriminant(&prev) != discriminant(&next);
    (next, changed.then_some(Transition { from: prev, to: next, at }))
}

fn next_health(prev: Health, verdict: &Verdict, retries: u8) -> Health {
    match (prev, verdict) {
        (Health::Maintenance | Health::Paused, _) => prev,
        (_, Verdict::Up) => Health::Up,
        (Health::Down, Verdict::Down { .. }) => Health::Down,
        (Health::Up, Verdict::Down { .. }) => after_failures(1, retries),
        (Health::Pending { attempt }, Verdict::Down { .. }) => {
            after_failures(u16::from(attempt).saturating_add(1), retries)
        }
    }
}

/// The health after `failures` consecutive failed checks.
fn after_failures(failures: u16, retries: u8) -> Health {
    match u8::try_from(failures) {
        Ok(attempt) if attempt <= retries => Health::Pending { attempt },
        _ => Health::Down,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const AT: Timestamp = Timestamp::UNIX_EPOCH;

    fn up() -> Outcome {
        Outcome { verdict: Verdict::Up, latency: None, cert_expires_at: None }
    }

    fn down() -> Outcome {
        let verdict = Verdict::Down { reason: "connection refused".to_owned() };
        Outcome { verdict, latency: None, cert_expires_at: None }
    }

    const fn pending(attempt: u8) -> Health {
        Health::Pending { attempt }
    }

    /// Runs `outcomes` from `start`, returning each health and whether the
    /// beat emitted a transition.
    fn run(start: Health, outcomes: &[Outcome], retries: u8) -> Vec<(Health, bool)> {
        let mut health = start;
        outcomes
            .iter()
            .map(|outcome| {
                let (next, transition) = step(health, outcome, retries, AT);
                health = next;
                (next, transition.is_some())
            })
            .collect()
    }

    #[test]
    fn fails_through_pending_to_down_for_each_retry_count() {
        let cases: [(u8, &[(Health, bool)]); 4] = [
            (0, &[(Health::Down, true), (Health::Down, false)]),
            (1, &[(pending(1), true), (Health::Down, true), (Health::Down, false)]),
            (
                2,
                &[
                    (pending(1), true),
                    (pending(2), false),
                    (Health::Down, true),
                    (Health::Down, false),
                ],
            ),
            (
                3,
                &[
                    (pending(1), true),
                    (pending(2), false),
                    (pending(3), false),
                    (Health::Down, true),
                    (Health::Down, false),
                ],
            ),
        ];
        for (retries, expected) in cases {
            let outcomes = vec![down(); expected.len()];
            assert_eq!(run(Health::Up, &outcomes, retries), expected, "retries = {retries}");
        }
    }

    #[test]
    fn one_pass_recovers_from_pending_and_down() {
        let cases = [(pending(1), 2), (pending(2), 2), (Health::Down, 0), (Health::Down, 3)];
        for (prev, retries) in cases {
            let (next, transition) = step(prev, &up(), retries, AT);
            assert_eq!(next, Health::Up);
            assert_eq!(transition, Some(Transition { from: prev, to: Health::Up, at: AT }));
        }
        assert_eq!(step(Health::Up, &up(), 2, AT), (Health::Up, None));
    }

    #[test]
    fn transition_carries_from_to_and_time() {
        let at: Timestamp = "2026-11-28T12:00:00Z".parse().unwrap();
        let (_, transition) = step(pending(2), &down(), 2, at);
        assert_eq!(transition, Some(Transition { from: pending(2), to: Health::Down, at }));
    }

    #[test]
    fn flapping_never_reaches_down_while_a_pass_breaks_each_failure_run() {
        let outcomes = [down(), up(), down(), down(), up(), down(), up()];
        let expected = [
            (pending(1), true),
            (Health::Up, true),
            (pending(1), true),
            (pending(2), false),
            (Health::Up, true),
            (pending(1), true),
            (Health::Up, true),
        ];
        assert_eq!(run(Health::Up, &outcomes, 2), expected);
    }

    #[test]
    fn flapping_with_no_retries_goes_straight_between_up_and_down() {
        let outcomes = [down(), up(), down(), up()];
        let expected =
            [(Health::Down, true), (Health::Up, true), (Health::Down, true), (Health::Up, true)];
        assert_eq!(run(Health::Up, &outcomes, 0), expected);
    }

    #[test]
    fn pending_beyond_a_lowered_retry_count_goes_down() {
        assert_eq!(step(pending(4), &down(), 1, AT).0, Health::Down);
    }

    #[test]
    fn max_retries_still_ends_down() {
        assert_eq!(step(pending(u8::MAX), &down(), u8::MAX, AT).0, Health::Down);
        assert_eq!(step(pending(254), &down(), u8::MAX, AT).0, pending(u8::MAX));
    }

    #[test]
    fn maintenance_and_paused_ignore_outcomes() {
        for held in [Health::Maintenance, Health::Paused] {
            for outcome in [up(), down()] {
                assert_eq!(step(held, &outcome, 0, AT), (held, None));
            }
        }
    }

    fn any_health() -> impl Strategy<Value = Health> {
        prop_oneof![
            Just(Health::Up),
            Just(Health::Down),
            any::<u8>().prop_map(pending),
            Just(Health::Maintenance),
            Just(Health::Paused),
        ]
    }

    fn any_outcome() -> impl Strategy<Value = Outcome> {
        any::<bool>().prop_map(|pass| if pass { up() } else { down() })
    }

    proptest! {
        #[test]
        fn transition_only_on_a_change_of_kind(
            prev in any_health(),
            outcome in any_outcome(),
            retries in any::<u8>(),
        ) {
            let (next, transition) = step(prev, &outcome, retries, AT);
            // The kind changes `Transition` documents, spelled out pair by
            // pair: Up, Pending and Down to each other, Pending{n} to
            // Pending{m} not among them, Maintenance and Paused never.
            let moves_kind = matches!(
                (prev, next),
                (Health::Up, Health::Pending { .. } | Health::Down)
                    | (Health::Pending { .. }, Health::Up | Health::Down)
                    | (Health::Down, Health::Up | Health::Pending { .. })
            );
            prop_assert_eq!(transition.is_some(), moves_kind, "{:?} -> {:?}", prev, next);
            if let Some(t) = transition {
                prop_assert_eq!(t.from, prev);
                prop_assert_eq!(t.to, next);
                prop_assert_eq!(t.at, AT);
            }
        }

        #[test]
        fn a_raised_pending_attempt_is_no_transition(
            attempt in 1u8..u8::MAX,
            retries in any::<u8>(),
        ) {
            prop_assume!(attempt < retries);
            let (next, transition) = step(pending(attempt), &down(), retries, AT);
            prop_assert_eq!(next, pending(attempt.saturating_add(1)));
            prop_assert_eq!(transition, None);
        }

        #[test]
        fn down_exactly_after_retries_plus_one_consecutive_failures(
            passes in prop::collection::vec(any::<bool>(), 0..64),
            retries in 0u8..6,
        ) {
            let outcomes: Vec<Outcome> =
                passes.iter().map(|&pass| if pass { up() } else { down() }).collect();
            let mut run_of_failures = 0usize;
            for ((health, _), &pass) in run(Health::Up, &outcomes, retries).iter().zip(&passes) {
                run_of_failures = if pass { 0 } else { run_of_failures.saturating_add(1) };
                let should_be_down = run_of_failures > usize::from(retries);
                prop_assert_eq!(*health == Health::Down, should_be_down);
            }
        }

        #[test]
        fn maintenance_and_paused_never_transition(
            held in prop_oneof![Just(Health::Maintenance), Just(Health::Paused)],
            outcomes in prop::collection::vec(any_outcome(), 0..32),
            retries in any::<u8>(),
        ) {
            for (health, transitioned) in run(held, &outcomes, retries) {
                prop_assert_eq!(health, held);
                prop_assert!(!transitioned);
            }
        }
    }
}
