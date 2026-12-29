//! The pace the creeps of the early waves walk out at on the side lanes: for their first seconds
//! those of the safe lane hurry and those of the offlane dawdle. The replay does not network
//! modifiers for this pace, so it is inferred from each creep's spawn wave and lane.

use crate::chat::LANES;
use dotaoss_core::{MapDef, creep_spawn_pos, latest_wave, rules, wave_spawn_tick};
use dotaoss_proto::{EffectId, EffectView, EntityId, LaneId, Team, Ticks, Vec2};
use rustc_hash::FxHashMap;

/// When a creep walked out, and at what pace unless its lane's own.
#[derive(Clone, Copy)]
struct Start {
    tick: u32,
    pace: Option<EffectId>,
    last_seen: u32,
}

/// Creeps remembered before those no longer seen are forgotten: as many as walk out in all of the
/// early waves.
const MAX_STARTS: usize = 1_024;

/// How many ticks a creep may go unseen and still be the one remembered: two samples.
const UNSEEN_TICKS: u32 = 4;

/// The creeps of the early waves, by their entities' handles.
#[derive(Default)]
pub(super) struct EarlyWaves {
    starts: FxHashMap<u32, Start>,
}

impl EarlyWaves {
    /// Takes note of a lane creep the first time it is seen.
    pub(super) fn observe(
        &mut self,
        creep: u32,
        (team, at): (Team, Vec2),
        tick: u32,
        (map, schedule): (&MapDef, rules::Schedule),
    ) {
        let Some(wave) = latest_wave(tick, schedule) else {
            return;
        };
        if wave > rules::EARLY_CREEP_SPEED_LAST_WAVE {
            self.starts.clear();
            return;
        }
        if let Some(start) = self.starts.get_mut(&creep) {
            start.last_seen = tick;
            return;
        }
        if self.starts.len() >= MAX_STARTS {
            self.starts
                .retain(|_, start| tick.saturating_sub(start.last_seen) <= UNSEEN_TICKS);
        }
        if self.starts.len() >= MAX_STARTS {
            return;
        }
        let due = wave_spawn_tick(wave, schedule);
        // HLTV broadcast snapshots step by up to BROADCAST_TICKS (2–3 ticks); a creep
        // first observed later than that is not of this wave.
        let of_the_wave = tick.saturating_sub(due) <= super::BROADCAST_TICKS;
        let start = Start {
            tick: due,
            pace: of_the_wave.then(|| pace_of(map, team, at)).flatten(),
            last_seen: tick,
        };
        self.starts.insert(creep, start);
    }

    /// The effect a creep walks out under, for as long as it does.
    pub(super) fn pace(&self, creep: u32, tick: u32, _wearer: EntityId) -> Option<EffectView> {
        let start = self.starts.get(&creep)?;
        let left = (start.tick + rules::EARLY_CREEP_SPEED_TICKS).checked_sub(tick)?;
        let id = start.pace.filter(|_| left > 0)?;
        Some(EffectView {
            id,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: Ticks::new(left),
                total: Ticks::new(rules::EARLY_CREEP_SPEED_TICKS),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
            effective_controls: 0,
        })
    }
}

/// The effect the early creeps of a side walk out under on the lane that begins at `at`.
fn pace_of(map: &MapDef, team: Team, at: Vec2) -> Option<EffectId> {
    let from =
        |&(_, lane): &(LaneId, u8)| super::dist_sq_vec2(creep_spawn_pos(map, team, lane), at);
    let (lane, _) = LANES.into_iter().min_by_key(from)?;
    match (team, lane) {
        (Team::Radiant, LaneId::Bot) | (Team::Dire, LaneId::Top) => Some(EffectId::CREEP_HASTE),
        (Team::Radiant, LaneId::Top) | (Team::Dire, LaneId::Bot) => Some(EffectId::CREEP_SLOW),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREEP: u32 = 77;

    fn schedule() -> rules::Schedule {
        rules::Schedule::of(rules::DOTA_PREGAME_TICKS)
    }

    /// What a creep first seen at a spawner is told to walk under so many ticks after its wave.
    fn walked(team: Team, lane: u8, wave: u32, seen_late: u32, after: u32) -> Option<EffectId> {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let due = wave_spawn_tick(wave, schedule());
        let at = creep_spawn_pos(map, team, lane);
        let mut waves = EarlyWaves::default();
        waves.observe(CREEP, (team, at), due + seen_late, (map, schedule()));
        let pace = waves.pace(CREEP, due + after, EntityId::new(5, 1))?;
        assert_eq!(
            pace.time.map(|time| time.left),
            Some(Ticks::new(rules::EARLY_CREEP_SPEED_TICKS - after))
        );
        Some(pace.id)
    }

    #[test]
    fn the_safe_lanes_creeps_hurry_the_offlanes_dawdle_and_mids_do_neither() {
        let [haste, slow] = [EffectId::CREEP_HASTE, EffectId::CREEP_SLOW].map(Some);
        for (team, lane, pace) in [
            (Team::Radiant, rules::LANE_BOT, haste),
            (Team::Dire, rules::LANE_TOP, haste),
            (Team::Radiant, rules::LANE_TOP, slow),
            (Team::Dire, rules::LANE_BOT, slow),
            (Team::Radiant, rules::LANE_MID, None),
            (Team::Dire, rules::LANE_MID, None),
        ] {
            assert_eq!(walked(team, lane, 1, 0, 2), pace, "{team:?} {lane}");
        }
    }

    #[test]
    fn the_pace_lasts_three_seconds_and_until_the_fifteenth_wave() {
        let hurried = |wave, after| walked(Team::Radiant, rules::LANE_BOT, wave, 1, after);
        assert!(hurried(1, 89).is_some());
        assert!(hurried(1, 90).is_none());
        assert!(hurried(15, 2).is_some());
        assert!(hurried(16, 2).is_none());
    }

    #[test]
    fn however_many_creeps_come_and_go_only_so_many_are_remembered() {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let due = wave_spawn_tick(1, schedule());
        let at = creep_spawn_pos(map, Team::Radiant, rules::LANE_BOT);
        let mut waves = EarlyWaves::default();
        let samples = (due..).step_by(2).take(100);
        for (sample, tick) in samples.enumerate() {
            // Every one is another creep, but for one that stays.
            for creep in 0..200 {
                let creep = if creep == 0 {
                    CREEP
                } else {
                    1_000 * (sample as u32 + 1) + creep
                };
                waves.observe(creep, (Team::Radiant, at), tick, (map, schedule()));
                assert!(waves.starts.len() <= MAX_STARTS);
            }
        }
        let first = waves.starts.get(&CREEP).expect("one that is still seen");
        assert_eq!((first.tick, first.pace), (due, Some(EffectId::CREEP_HASTE)));
    }

    #[test]
    fn more_creeps_than_are_remembered_at_once_walk_as_ever() {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let due = wave_spawn_tick(1, schedule());
        let at = creep_spawn_pos(map, Team::Radiant, rules::LANE_BOT);
        let mut waves = EarlyWaves::default();
        for creep in 0..MAX_STARTS as u32 * 3 {
            waves.observe(creep, (Team::Radiant, at), due, (map, schedule()));
        }
        assert_eq!(waves.starts.len(), MAX_STARTS);
        let walker = EntityId::new(5, 1);
        assert!(waves.pace(MAX_STARTS as u32 - 1, due, walker).is_some());
        assert!(waves.pace(MAX_STARTS as u32, due, walker).is_none());
    }

    #[test]
    fn a_creep_that_turns_up_between_waves_walks_as_ever() {
        assert_eq!(walked(Team::Radiant, rules::LANE_BOT, 2, 40, 42), None);
    }
}
