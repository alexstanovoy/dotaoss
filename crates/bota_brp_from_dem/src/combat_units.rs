//! The units a combat log line can name.
//!
//! A line carries NPC names and a side, never an entity: `npc_dota_hero_meepo` may be the seat's
//! hero or one of its clones, `npc_dota_lone_druid_bear1` is the only way to tell a bear's heal
//! from the druid's own. The index remembers what the state samples showed under each name, so
//! the projection can give a recipient or a healer its own entity instead of its owner's.

use bota_proto::{EntityId, SlotId, Team};
use rustc_hash::FxHashMap;

/// How long a unit stays nameable after a sample last showed it. A line may describe a unit that
/// died or left the view since, and an effect outlives its caster: Spider's Milk keeps healing for
/// 3 s, and a Shallow Grave ends, and heals, up to 6.5 s after it began (5.5 s, a talent adds 1 s)
/// while the clone that cast it may have been gone for most of that.
const RETAIN_TICKS: u32 = 7 * bota_core::rules::TICKS_PER_SECOND;

/// Bodies of one name kept per side: far above what a match holds at once (a hero, its clones and
/// illusions), so that a corrupt replay cannot grow the index without bound.
const MAX_PER_NAME: usize = 64;

/// What a unit is, as far as telling same-named units apart goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum UnitRole {
    /// A seat's own hero.
    Hero,
    /// Another body of a seat's hero that is not an illusion (Meepo, Tempest Double).
    Clone,
    /// A copy Source flags as an illusion.
    Illusion,
    /// A unit that is not a hero body: the Spirit Bear, a summon, a dominated creep.
    Companion,
}

/// Which same-named units a line speaks of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// The seat's hero or a clone of it.
    Body,
    Illusion,
    Companion,
    /// A body of the seat's hero of any kind: the hero, a clone or an illusion.
    Any,
}

impl Wanted {
    fn admits(self, role: UnitRole) -> bool {
        match self {
            Wanted::Body => matches!(role, UnitRole::Hero | UnitRole::Clone),
            Wanted::Illusion => role == UnitRole::Illusion,
            Wanted::Companion => role == UnitRole::Companion,
            Wanted::Any => role != UnitRole::Companion,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CombatUnit {
    pub id: EntityId,
    pub role: UnitRole,
    /// The seat controlling it, when the state names one.
    pub owner: Option<SlotId>,
}

#[derive(Clone, Copy)]
struct Seen {
    unit: CombatUnit,
    tick: u32,
}

/// Units by NPC name and side, from the latest state samples.
#[derive(Default)]
pub(crate) struct CombatUnits {
    sides: [FxHashMap<Box<str>, Vec<Seen>>; 2],
}

fn side(team: Team) -> Option<usize> {
    bota_core::side_index(team)
}

/// The name a unit is looked up by: its level or copy number is left out, since a line names the
/// template the unit was cast from (`npc_dota_lone_druid_bear1`) and the state may show another
/// level of it.
fn kind_of(name: &str) -> &str {
    name.trim_end_matches(|c: char| c.is_ascii_digit())
}

impl CombatUnits {
    pub(crate) fn clear(&mut self) {
        self.sides.iter_mut().for_each(FxHashMap::clear);
    }

    /// A sample at `tick` shows `unit` standing under `name`.
    pub(crate) fn observe(&mut self, tick: u32, name: &str, team: Team, unit: CombatUnit) {
        let Some(side) = side(team) else {
            return;
        };
        let (map, name) = (&mut self.sides[side], kind_of(name));
        if !map.contains_key(name) {
            map.insert(name.into(), Vec::new());
        }
        let seen = map.get_mut(name).expect("inserted above");
        if let Some(held) = seen.iter_mut().find(|held| held.unit.id == unit.id) {
            *held = Seen { unit, tick };
        } else if seen.len() < MAX_PER_NAME {
            seen.push(Seen { unit, tick });
        }
    }

    /// Forgets what no sample has shown for a second.
    pub(crate) fn retire(&mut self, tick: u32) {
        for seen in self.sides.iter_mut().flat_map(FxHashMap::values_mut) {
            seen.retain(|held| tick.saturating_sub(held.tick) <= RETAIN_TICKS);
        }
    }

    /// The unit a line most likely speaks of: of those of `wanted` kind under `name`, the one
    /// controlled by `owner`, then the seat's own hero before its clones, then the one seen most
    /// recently, then the lowest id. `except` leaves out a unit the line is known to mean
    /// another than.
    pub(crate) fn pick(
        &self,
        name: &str,
        team: Team,
        wanted: Wanted,
        owner: Option<SlotId>,
        except: Option<EntityId>,
    ) -> Option<CombatUnit> {
        self.sides[side(team)?]
            .get(kind_of(name))?
            .iter()
            .filter(|held| wanted.admits(held.unit.role) && Some(held.unit.id) != except)
            .min_by_key(|held| {
                (
                    owner.is_some() && held.unit.owner != owner,
                    held.unit.role,
                    std::cmp::Reverse(held.tick),
                    held.unit.id,
                )
            })
            .map(|held| held.unit)
    }

    /// Identifies a physical body only when the name, side, role and known owner name one unit.
    pub(crate) fn unique(
        &self,
        name: &str,
        team: Team,
        wanted: Wanted,
        owner: Option<SlotId>,
    ) -> Option<EntityId> {
        let mut matching = self.sides[side(team)?]
            .get(kind_of(name))?
            .iter()
            .filter(|seen| {
                wanted.admits(seen.unit.role)
                    && owner.is_none_or(|slot| seen.unit.owner == Some(slot))
            });
        let found = matching.next()?.unit.id;
        matching.next().is_none().then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(idx: u32) -> EntityId {
        EntityId { idx, generation: 1 }
    }

    fn unit(idx: u32, role: UnitRole, owner: Option<u8>) -> CombatUnit {
        CombatUnit {
            id: id(idx),
            role,
            owner: owner.map(SlotId),
        }
    }

    #[test]
    fn the_seats_own_hero_is_picked_before_its_clones_and_a_clone_when_the_hero_is_excluded() {
        let mut units = CombatUnits::default();
        units.observe(
            10,
            "npc_dota_hero_meepo",
            Team::Radiant,
            unit(30, UnitRole::Clone, Some(2)),
        );
        units.observe(
            10,
            "npc_dota_hero_meepo",
            Team::Radiant,
            unit(20, UnitRole::Hero, Some(2)),
        );
        let pick = |except| {
            units.pick(
                "npc_dota_hero_meepo",
                Team::Radiant,
                Wanted::Body,
                None,
                except,
            )
        };
        assert_eq!(pick(None).map(|u| u.id), Some(id(20)));
        assert_eq!(pick(Some(id(20))).map(|u| u.id), Some(id(30)));
        assert_eq!(pick(Some(id(30))).map(|u| u.id), Some(id(20)));
    }

    #[test]
    fn illusions_and_bodies_of_one_name_are_never_taken_for_each_other() {
        let mut units = CombatUnits::default();
        units.observe(
            10,
            "npc_dota_hero_furion",
            Team::Dire,
            unit(7, UnitRole::Illusion, Some(4)),
        );
        let find = |wanted| units.pick("npc_dota_hero_furion", Team::Dire, wanted, None, None);
        assert_eq!(find(Wanted::Illusion).map(|u| u.id), Some(id(7)));
        assert_eq!(find(Wanted::Body), None);
        assert_eq!(find(Wanted::Companion), None);
    }

    #[test]
    fn the_unit_of_the_named_owner_wins_over_a_more_recent_one_of_another_seat() {
        let mut units = CombatUnits::default();
        units.observe(
            10,
            "npc_dota_hero_furion",
            Team::Dire,
            unit(7, UnitRole::Illusion, Some(4)),
        );
        units.observe(
            12,
            "npc_dota_hero_furion",
            Team::Dire,
            unit(9, UnitRole::Illusion, Some(8)),
        );
        let pick = |owner| {
            units.pick(
                "npc_dota_hero_furion",
                Team::Dire,
                Wanted::Illusion,
                owner,
                None,
            )
        };
        assert_eq!(pick(Some(SlotId(4))).map(|u| u.id), Some(id(7)));
        assert_eq!(pick(Some(SlotId(8))).map(|u| u.id), Some(id(9)));
        assert_eq!(
            pick(None).map(|u| u.id),
            Some(id(9)),
            "without an owner the latest sample decides"
        );
    }

    #[test]
    fn a_unit_stays_nameable_while_an_effect_it_cast_can_still_run() {
        let mut units = CombatUnits::default();
        let clone = unit(5, UnitRole::Clone, Some(3));
        units.observe(100, "npc_dota_hero_dazzle", Team::Dire, clone);
        // A Shallow Grave with its talent lasts 6.5 s.
        units.retire(100 + 13 * bota_core::rules::TICKS_PER_SECOND / 2);
        assert_eq!(
            units.pick("npc_dota_hero_dazzle", Team::Dire, Wanted::Body, None, None),
            Some(clone)
        );
    }

    #[test]
    fn units_not_seen_for_longer_than_an_effect_can_run_are_forgotten_and_the_other_side_is_kept_apart()
     {
        let mut units = CombatUnits::default();
        let bear = unit(5, UnitRole::Companion, Some(3));
        units.observe(100, "npc_dota_lone_druid_bear1", Team::Radiant, bear);
        units.retire(100 + RETAIN_TICKS);
        assert_eq!(
            units.pick(
                "npc_dota_lone_druid_bear1",
                Team::Radiant,
                Wanted::Companion,
                None,
                None
            ),
            Some(bear)
        );
        assert_eq!(
            units.pick(
                "npc_dota_lone_druid_bear1",
                Team::Dire,
                Wanted::Companion,
                None,
                None
            ),
            None
        );
        units.retire(100 + RETAIN_TICKS + 1);
        assert_eq!(
            units.pick(
                "npc_dota_lone_druid_bear1",
                Team::Radiant,
                Wanted::Companion,
                None,
                None
            ),
            None
        );
    }

    #[test]
    fn a_unit_is_found_under_another_level_of_its_template_name() {
        let mut units = CombatUnits::default();
        let bear = unit(5, UnitRole::Companion, Some(3));
        units.observe(10, "npc_dota_lone_druid_bear3", Team::Radiant, bear);
        let found = units.pick(
            "npc_dota_lone_druid_bear1",
            Team::Radiant,
            Wanted::Companion,
            None,
            None,
        );
        assert_eq!(found, Some(bear));
    }

    #[test]
    fn a_name_holds_a_bounded_number_of_units() {
        let mut units = CombatUnits::default();
        for idx in 0..(MAX_PER_NAME as u32 + 10) {
            units.observe(
                1,
                "npc_dota_hero_meepo",
                Team::Dire,
                unit(idx, UnitRole::Clone, None),
            );
        }
        let held = units.sides[1][kind_of("npc_dota_hero_meepo")].len();
        assert_eq!(held, MAX_PER_NAME);
    }
}
