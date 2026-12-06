//! Rollup maths: the aggregates that summarise a span of beats, and how
//! spans merge (minute into hour into day). The rules are on [`Rollup`] and
//! the p95 strategy on [`LatencyHistogram`].

use std::time::Duration;

use crate::{Beat, Health, Verdict};

/// Upper bounds of the latency buckets, in microseconds: `1000 * 2^(i/4)`,
/// rounded. A latency falls into the first bucket whose bound it does not
/// exceed, or into the overflow bucket after the last. Bounds are compared
/// in nanoseconds, so a latency just past a bound lands in the next bucket.
const BOUNDS_US: [u64; 65] = [
    1_000, 1_189, 1_414, 1_682, 2_000, 2_378, 2_828, 3_364, 4_000, 4_757, 5_657, 6_727, 8_000,
    9_514, 11_314, 13_454, 16_000, 19_027, 22_627, 26_909, 32_000, 38_055, 45_255, 53_817, 64_000,
    76_109, 90_510, 107_635, 128_000, 152_219, 181_019, 215_269, 256_000, 304_437, 362_039,
    430_539, 512_000, 608_874, 724_077, 861_078, 1_024_000, 1_217_748, 1_448_155, 1_722_156,
    2_048_000, 2_435_496, 2_896_309, 3_444_312, 4_096_000, 4_870_992, 5_792_619, 6_888_623,
    8_192_000, 9_741_985, 11_585_238, 13_777_247, 16_384_000, 19_483_969, 23_170_475, 27_554_494,
    32_768_000, 38_967_939, 46_340_950, 55_108_987, 65_536_000,
];

/// The number of latency buckets: one per bound plus the overflow bucket.
const BUCKETS: usize = BOUNDS_US.len() + 1;

/// Counts of latencies in fixed buckets, for percentiles of merged spans.
///
/// A p95 cannot be averaged or otherwise combined from per-span p95s, so
/// every [`Rollup`] keeps one of these instead: counts in fixed buckets whose
/// bounds grow by a factor of 2^(1/4) (about 19%) from 1 ms to about 65.5 s,
/// plus an overflow bucket. Merging adds the counts bucket by bucket, which is
/// exact, associative and commutative, and the p95 of any merged span is read
/// from its histogram. The reported value is the upper bound of the bucket
/// holding the 95th-percentile sample, so within 1 ms to 65.536 s it
/// overstates the true p95 by at most 19% and never understates it. Outside
/// that range the value is clamped: latencies under 1 ms report 1 ms, and
/// latencies beyond 65.536 s report 65.536 s, which understates them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LatencyHistogram {
    counts: [u32; BUCKETS],
}

impl Default for LatencyHistogram {
    fn default() -> Self {
        Self { counts: [0; BUCKETS] }
    }
}

impl LatencyHistogram {
    /// Counts one latency.
    pub fn record(&mut self, latency: Duration) {
        let nanos = latency.as_nanos();
        let bucket =
            BOUNDS_US.partition_point(|&bound| u128::from(bound).saturating_mul(1_000) < nanos);
        if let Some(count) = self.counts.get_mut(bucket) {
            *count = count.saturating_add(1);
        }
    }

    /// Adds `other`'s counts to these.
    pub fn merge(&mut self, other: &Self) {
        for (count, more) in self.counts.iter_mut().zip(other.counts) {
            *count = count.saturating_add(more);
        }
    }

    /// How many latencies were counted.
    #[must_use = "counting the samples does not change the histogram"]
    pub fn len(&self) -> u64 {
        self.counts.iter().map(|&count| u64::from(count)).sum()
    }

    /// Whether no latency was counted.
    #[must_use = "checking for samples does not change the histogram"]
    pub fn is_empty(&self) -> bool {
        self.counts.iter().all(|&count| count == 0)
    }

    /// The 95th percentile, as the upper bound of its bucket; `None` when
    /// empty.
    #[must_use = "computing the percentile does not record it"]
    pub fn p95(&self) -> Option<Duration> {
        let rank = self.len().saturating_mul(95).div_ceil(100);
        if rank == 0 {
            return None;
        }
        let mut seen = 0u64;
        let bucket = self.counts.iter().position(|&count| {
            seen = seen.saturating_add(u64::from(count));
            seen >= rank
        })?;
        let bound = BOUNDS_US.get(bucket).or(BOUNDS_US.last())?;
        Some(Duration::from_micros(*bound))
    }

    /// The count in each bucket, lowest bound first, overflow last; for
    /// storage.
    #[must_use = "reading the bucket counts has no effect on its own"]
    pub const fn counts(&self) -> &[u32; BUCKETS] {
        &self.counts
    }

    /// A histogram from counts that [`Self::counts`] returned.
    #[must_use = "the rebuilt histogram is lost if it is dropped"]
    pub const fn from_counts(counts: [u32; BUCKETS]) -> Self {
        Self { counts }
    }
}

/// The aggregate of a span of beats: a minute, an hour or a day.
///
/// - **Uptime** counts checks, not health: a beat whose check passed is up
///   and one whose check failed is down, including the failures a
///   [`Health::Pending`] monitor is still retrying. Beats taken while the
///   monitor is in [`Health::Maintenance`] or [`Health::Paused`] are
///   *excluded*: counted, but in neither the numerator nor the denominator.
///   Uptime % is `up / (up + down)`, and there is none for a span with no
///   counted beats.
/// - **Response time** averages and percentiles cover the up beats that
///   measured a latency; a failed check's latency (often a timeout) says
///   nothing about how fast the service answers.
/// - **p95** is read from a [`LatencyHistogram`], which documents its error.
///
/// Spans combine with [`Rollup::merge`]. Every count saturates instead of
/// overflowing, which keeps merging associative even at the limits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rollup {
    /// Beats whose check passed, outside maintenance and pauses.
    pub up: u32,
    /// Beats whose check failed, outside maintenance and pauses.
    pub down: u32,
    /// Beats taken in maintenance or while paused; not part of uptime.
    pub excluded: u32,
    /// The sum of the latencies in `latency`.
    pub latency_total: Duration,
    /// The latencies of the up beats that measured one.
    pub latency: LatencyHistogram,
}

impl Rollup {
    /// Counts one beat.
    pub fn record(&mut self, beat: &Beat) {
        if matches!(beat.health, Health::Maintenance | Health::Paused) {
            self.excluded = self.excluded.saturating_add(1);
            return;
        }
        match beat.outcome.verdict {
            Verdict::Up => {
                self.up = self.up.saturating_add(1);
                if let Some(latency) = beat.outcome.latency {
                    self.latency_total = self.latency_total.saturating_add(latency);
                    self.latency.record(latency);
                }
            }
            Verdict::Down { .. } => self.down = self.down.saturating_add(1),
        }
    }

    /// Adds `other`, a span next to this one, so this covers both.
    pub fn merge(&mut self, other: &Self) {
        self.up = self.up.saturating_add(other.up);
        self.down = self.down.saturating_add(other.down);
        self.excluded = self.excluded.saturating_add(other.excluded);
        self.latency_total = self.latency_total.saturating_add(other.latency_total);
        self.latency.merge(&other.latency);
    }

    /// Uptime as a percentage, 0 to 100; `None` when no beat counts.
    #[must_use = "computing the uptime does not record it"]
    pub fn uptime_percent(&self) -> Option<f64> {
        let counted = f64::from(self.up) + f64::from(self.down);
        (counted > 0.0).then(|| 100.0 * f64::from(self.up) / counted)
    }

    /// The mean latency of the up beats; `None` when none measured one.
    #[must_use = "computing the average latency does not record it"]
    pub fn avg_latency(&self) -> Option<Duration> {
        let nanos = self.latency_total.as_nanos().checked_div(u128::from(self.latency.len()))?;
        let secs = u64::try_from(nanos / 1_000_000_000).ok()?;
        let subsec = u32::try_from(nanos % 1_000_000_000).ok()?;
        Some(Duration::new(secs, subsec))
    }

    /// The 95th-percentile latency of the up beats; see
    /// [`LatencyHistogram::p95`].
    #[must_use = "computing the percentile latency does not record it"]
    pub fn p95_latency(&self) -> Option<Duration> {
        self.latency.p95()
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use proptest::prelude::*;

    use super::*;
    use crate::{MonitorId, Outcome};

    fn beat(health: Health, pass: bool, latency_ms: Option<u64>) -> Beat {
        let verdict =
            if pass { Verdict::Up } else { Verdict::Down { reason: "timeout".to_owned() } };
        Beat {
            monitor: MonitorId::new("m"),
            at: Timestamp::UNIX_EPOCH,
            outcome: Outcome {
                verdict,
                latency: latency_ms.map(Duration::from_millis),
                cert_expires_at: None,
            },
            health,
        }
    }

    fn rollup_of(beats: &[Beat]) -> Rollup {
        let mut rollup = Rollup::default();
        for beat in beats {
            rollup.record(beat);
        }
        rollup
    }

    #[test]
    fn bounds_increase() {
        assert!(BOUNDS_US.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn uptime_excludes_maintenance_and_paused_beats() {
        let rollup = rollup_of(&[
            beat(Health::Up, true, Some(10)),
            beat(Health::Up, true, Some(10)),
            beat(Health::Up, true, Some(10)),
            beat(Health::Down, false, None),
            beat(Health::Maintenance, false, None),
            beat(Health::Maintenance, false, None),
            beat(Health::Paused, true, None),
        ]);
        assert_eq!((rollup.up, rollup.down, rollup.excluded), (3, 1, 3));
        assert_eq!(rollup.uptime_percent(), Some(75.0));
    }

    #[test]
    fn pending_failures_count_as_down() {
        let rollup = rollup_of(&[
            beat(Health::Up, true, None),
            beat(Health::Pending { attempt: 1 }, false, None),
        ]);
        assert_eq!(rollup.uptime_percent(), Some(50.0));
    }

    #[test]
    fn no_uptime_without_counted_beats() {
        assert_eq!(Rollup::default().uptime_percent(), None);
        assert_eq!(rollup_of(&[beat(Health::Maintenance, true, None)]).uptime_percent(), None);
    }

    #[test]
    fn latency_covers_up_beats_only() {
        let rollup = rollup_of(&[
            beat(Health::Up, true, Some(100)),
            beat(Health::Up, true, Some(300)),
            beat(Health::Up, true, None),
            beat(Health::Down, false, Some(10_000)),
            beat(Health::Maintenance, true, Some(10_000)),
        ]);
        assert_eq!(rollup.latency.len(), 2);
        assert_eq!(rollup.avg_latency(), Some(Duration::from_millis(200)));
        assert_eq!(Rollup::default().avg_latency(), None);
    }

    #[test]
    fn p95_is_the_upper_bound_of_its_bucket() {
        let mut histogram = LatencyHistogram::default();
        assert_eq!(histogram.p95(), None);
        for _ in 0..95 {
            histogram.record(Duration::from_millis(10));
        }
        for _ in 0..5 {
            histogram.record(Duration::from_secs(2));
        }
        // 10 ms falls in the bucket bounded by 11.314 ms.
        assert_eq!(histogram.p95(), Some(Duration::from_micros(11_314)));
        histogram.record(Duration::from_secs(2));
        // 2 s is exactly a bound (2.048 s is the next).
        assert_eq!(histogram.p95(), Some(Duration::from_millis(2_048)));
    }

    #[test]
    fn p95_overstates_by_at_most_a_fifth() {
        for ms in [1, 7, 42, 250, 999, 1_234, 30_000] {
            let mut histogram = LatencyHistogram::default();
            histogram.record(Duration::from_millis(ms));
            let p95 = histogram.p95().unwrap();
            let exact = Duration::from_millis(ms);
            assert!(p95 >= exact && p95 <= exact.mul_f64(1.2), "{ms} ms gave {p95:?}");
        }
    }

    #[test]
    fn avg_latency_divides_by_the_full_sample_count() {
        let mut counts = [0; BUCKETS];
        counts[0] = u32::MAX;
        counts[4] = u32::MAX;
        let samples = 2 * u64::from(u32::MAX);
        let rollup = Rollup {
            // Half the samples at 1 ms and half at 2 ms.
            latency_total: Duration::from_micros(1_500).saturating_mul(u32::MAX) * 2,
            latency: LatencyHistogram::from_counts(counts),
            ..Rollup::default()
        };
        assert_eq!(rollup.latency.len(), samples);
        assert_eq!(rollup.avg_latency(), Some(Duration::from_micros(1_500)));
    }

    #[test]
    fn latency_just_past_a_bound_falls_in_the_next_bucket() {
        let mut exact = LatencyHistogram::default();
        exact.record(Duration::from_millis(1));
        assert_eq!(exact.p95(), Some(Duration::from_millis(1)));
        let mut past = LatencyHistogram::default();
        past.record(Duration::from_nanos(1_000_001));
        assert_eq!(past.p95(), Some(Duration::from_micros(1_189)));
    }

    #[test]
    fn p95_of_very_slow_and_very_fast_latencies() {
        let mut histogram = LatencyHistogram::default();
        histogram.record(Duration::from_secs(600));
        assert_eq!(histogram.p95(), Some(Duration::from_millis(65_536)));
        let mut fast = LatencyHistogram::default();
        fast.record(Duration::from_micros(3));
        assert_eq!(fast.p95(), Some(Duration::from_millis(1)));
    }

    #[test]
    fn merged_rollup_equals_rollup_of_all_beats() {
        let first = [beat(Health::Up, true, Some(5)), beat(Health::Down, false, None)];
        let second = [beat(Health::Up, true, Some(900)), beat(Health::Paused, true, None)];
        let mut merged = rollup_of(&first);
        merged.merge(&rollup_of(&second));
        let all: Vec<Beat> = first.into_iter().chain(second).collect();
        assert_eq!(merged, rollup_of(&all));
    }

    #[test]
    fn counts_round_trip() {
        let mut histogram = LatencyHistogram::default();
        histogram.record(Duration::from_millis(3));
        assert_eq!(LatencyHistogram::from_counts(*histogram.counts()), histogram);
    }

    fn any_rollup() -> impl Strategy<Value = Rollup> {
        // Counts reach the top of u32 so saturation is part of what is tested.
        let count = prop_oneof![0u32..1_000, Just(u32::MAX), (u32::MAX - 10)..=u32::MAX];
        (
            count.clone(),
            count.clone(),
            count.clone(),
            prop_oneof![(0u64..1 << 40).prop_map(Duration::from_micros), Just(Duration::MAX)],
            prop::collection::vec(count, BUCKETS),
        )
            .prop_map(|(up, down, excluded, latency_total, counts)| Rollup {
                up,
                down,
                excluded,
                latency_total,
                latency: LatencyHistogram::from_counts(counts.try_into().unwrap()),
            })
    }

    fn merged(mut a: Rollup, b: &Rollup) -> Rollup {
        a.merge(b);
        a
    }

    proptest! {
        #[test]
        fn merge_is_associative(a in any_rollup(), b in any_rollup(), c in any_rollup()) {
            prop_assert_eq!(merged(merged(a, &b), &c), merged(a, &merged(b, &c)));
        }

        #[test]
        fn merge_is_commutative_with_an_identity(a in any_rollup(), b in any_rollup()) {
            prop_assert_eq!(merged(a, &b), merged(b, &a));
            prop_assert_eq!(merged(a, &Rollup::default()), a);
        }

        #[test]
        fn uptime_is_a_percentage(a in any_rollup()) {
            if let Some(uptime) = a.uptime_percent() {
                prop_assert!((0.0..=100.0).contains(&uptime));
            }
        }
    }
}
