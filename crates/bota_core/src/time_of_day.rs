//! Day and night, read off the tick and the match's horn.
//!
//! Dota's cycle (Liquipedia, Time of Day): the pregame is night, the first
//! day breaks at the horn, and day and night then take turns of five minutes
//! each. Every unit sees by its day or its night vision accordingly, and
//! neutral camps sleep through the night.

use crate::rules;

/// Whether it is night on a tick, and for how much longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeOfDay {
    pub night: bool,
    /// Ticks until it turns, at least 1: tick `tick + ticks_left` is the
    /// first of the other.
    pub ticks_left: u32,
}

/// The time of day on a tick of a match with schedule `schedule`.
///
/// A pure function of the tick and the match's horn, the same for every
/// viewer, so it is no state of the world and crosses no wire: a client and
/// a replay read it off a view's tick and the match's pregame.
pub fn time_of_day(tick: u32, schedule: impl Into<rules::MatchSchedule>) -> TimeOfDay {
    let schedule = schedule.into();
    let Some(since_horn) = tick.checked_sub(schedule.horn().index()) else {
        return TimeOfDay {
            night: true,
            ticks_left: schedule.horn().index() - tick,
        };
    };
    TimeOfDay {
        night: (since_horn / schedule.ticks(rules::HALF_DAY)) % 2 == 1,
        ticks_left: schedule.ticks(rules::HALF_DAY) - since_horn % schedule.ticks(rules::HALF_DAY),
    }
}

/// Normalized clock phase as a numerator/denominator: sunrise is one quarter,
/// sunset three quarters. O(1), using the same day/night schedule as the simulation.
pub fn day_phase(tick: u32, schedule: impl Into<rules::MatchSchedule>) -> (u32, u32) {
    let schedule = schedule.into();
    let cycle = 2 * schedule.ticks(rules::HALF_DAY);
    let shifted = i64::from(tick) - i64::from(schedule.horn().index()) + i64::from(cycle / 4);
    (shifted.rem_euclid(i64::from(cycle)) as u32, cycle)
}
