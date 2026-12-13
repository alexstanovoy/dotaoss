//! Counts derived from the game clock, never accumulated across updates.
use crate::rules::MatchSchedule;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrowthClock {
    pub first_after_horn: u32,
    pub period: u32,
    pub cap: u32,
}
impl GrowthClock {
    pub const fn per_minute(rate: dotaoss_proto::TickRate) -> Self {
        let minute = rate.ticks(crate::rules::MINUTE).count();
        Self {
            first_after_horn: minute,
            period: minute,
            cap: u32::MAX,
        }
    }

    pub fn count(self, clock: u32, schedule: impl Into<MatchSchedule>) -> u32 {
        let schedule = schedule.into();
        assert!(self.period > 0);
        let first = schedule.horn().index() as u64 + self.first_after_horn as u64;
        if (clock as u64) < first {
            return 0;
        }
        let count = 1 + ((clock as u64) - first) / (self.period as u64);
        if count > self.cap as u64 {
            self.cap
        } else {
            count as u32
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralGrowth {
    pub clock: GrowthClock,
    pub ability: crate::NeutralAbility,
}

/// Damage added by one clock interval, per ability level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageGrowth {
    pub clock: GrowthClock,
    pub per_step: crate::FourLevels,
}
impl DamageGrowth {
    pub fn amount(
        self,
        base: i32,
        level: u8,
        clock: u32,
        schedule: impl Into<MatchSchedule>,
    ) -> i32 {
        (i64::from(base)
            + i64::from(crate::at_level(&self.per_step, level))
                * i64::from(self.clock.count(clock, schedule)))
        .clamp(0, i32::MAX.into()) as i32
    }
}
