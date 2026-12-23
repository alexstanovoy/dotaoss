//! When something that repeats beats: told from the ticks since its first instant alone, so nothing
//! drifts and nothing but that instant is held.

use dotaoss_core::{Ms, TickSchedule};
use dotaoss_proto::Period;

/// Whether a beat of `period` falls on this tick. Beat `k` lands on the first tick at or after `k`
/// periods, beat zero on the first instant itself.
pub fn beats(elapsed_ticks: u32, period: Period) -> bool {
    u64::from(elapsed_ticks) * Period::PER_TICK % u64::from(period.get()) < Period::PER_TICK
}

/// Whether an effect laid `elapsed_ticks` ago beats now: every `period`, on the first tick of all
/// only where its schedule says so. The beat on its last tick is asked for as it expires
/// ([`TickSchedule::fires_final`]).
pub fn beats_on(schedule: TickSchedule, elapsed_ticks: u32, period: Period) -> bool {
    elapsed_ticks >= u32::from(schedule.phase().delay(period.ticks_ceil()))
        && beats(elapsed_ticks, period)
}

/// The tick of the last beat of `period` at or before this one.
pub fn last_beat(elapsed_ticks: u32, period: Period) -> u32 {
    let period = u64::from(period.get());
    let begun = u64::from(elapsed_ticks) * Period::PER_TICK / period;
    (begun * period).div_ceil(Period::PER_TICK) as u32
}

/// The period of `ticks` ticks a rank, a talent or a facet gave: at least one, and at most
/// [`Period::MAX`], which no script comes near.
pub fn period_of(ticks: impl Into<u32>) -> Period {
    let ticks = ticks.into();
    debug_assert!(
        ticks == 0 || Period::try_ticks(ticks).is_some(),
        "{ticks} ticks are longer than a period can be"
    );
    Period::try_ticks(ticks.max(1)).unwrap_or(Period::MAX)
}

/// The period of a script's `span`: at least a millisecond, and at most [`Period::MAX`].
pub fn period_of_ms(span: Ms) -> Period {
    debug_assert!(
        span.0 == 0 || Period::try_millis(span.0).is_some(),
        "{} ms are longer than a period can be",
        span.0
    );
    Period::try_millis(span.0.max(1)).unwrap_or(Period::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beat_ticks(period: Period, until: u32) -> Vec<u32> {
        (1..=until).filter(|&tick| beats(tick, period)).collect()
    }

    #[test]
    fn a_period_of_whole_ticks_beats_on_its_multiples() {
        for ticks in 1..=655 {
            let period = Period::try_ticks(ticks).expect("whole ticks");
            for elapsed in 0..=2_000 {
                assert_eq!(
                    beats(elapsed, period),
                    elapsed.is_multiple_of(ticks),
                    "{elapsed} ticks into a period of {ticks}"
                );
            }
        }
    }

    #[test]
    fn a_period_of_whole_ticks_beats_on_its_multiples_to_the_last_tick() {
        for ticks in [1, 7, 30, 655] {
            let period = Period::try_ticks(ticks).expect("whole ticks");
            for elapsed in u32::MAX - 2_000..=u32::MAX {
                assert_eq!(beats(elapsed, period), elapsed.is_multiple_of(ticks));
            }
        }
    }

    #[test]
    fn a_quarter_second_beats_at_ticks_8_15_23_and_30() {
        assert_eq!(beat_ticks(Period::of_millis::<250>(), 30), [8, 15, 23, 30]);
    }

    #[test]
    fn a_fractional_period_never_drifts() {
        let beaten = beat_ticks(Period::of_millis::<250>(), 30 * 3_600);
        assert_eq!(beaten.len(), 4 * 3_600);
        for (index, tick) in beaten.into_iter().enumerate() {
            let due_ms = (index as u64 + 1) * 250;
            assert_eq!(u64::from(tick), (due_ms * 30).div_ceil(1_000));
        }
    }

    #[test]
    fn a_period_under_a_tick_beats_every_tick() {
        assert_eq!(beat_ticks(Period::of_millis::<1>(), 4), [1, 2, 3, 4]);
    }

    #[test]
    fn only_an_immediate_schedule_beats_on_the_first_tick() {
        let quarter = Period::of_millis::<250>();
        for (schedule, first) in [
            (TickSchedule::AfterInterval, 8),
            (TickSchedule::ImmediateNoFinal, 0),
            (TickSchedule::ImmediateAndFinal, 0),
        ] {
            let beaten = (0..).find(|&tick| beats_on(schedule, tick, quarter));
            assert_eq!(beaten, Some(first), "{schedule:?}");
        }
    }

    #[test]
    fn the_last_beat_is_the_latest_tick_that_beats() {
        for period in [
            Period::of_ticks::<1>(),
            Period::of_ticks::<6>(),
            Period::of_millis::<250>(),
            Period::of_millis::<350>(),
            Period::MAX,
        ] {
            let mut last = 0;
            for elapsed in 0..=2_000 {
                if beats(elapsed, period) {
                    last = elapsed;
                }
                assert_eq!(
                    last_beat(elapsed, period),
                    last,
                    "{elapsed} into {period:?}"
                );
            }
        }
    }

    #[test]
    fn a_period_given_as_no_ticks_lasts_one() {
        assert_eq!(period_of(0_u32), Period::of_ticks::<1>());
        assert_eq!(period_of(45_u16), Period::of_ticks::<45>());
        assert_eq!(period_of_ms(Ms(0)), Period::of_millis::<1>());
        assert_eq!(period_of_ms(Ms(250)), Period::of_millis::<250>());
    }
}
