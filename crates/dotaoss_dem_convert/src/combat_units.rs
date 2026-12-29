//! The units a combat log line can name.
//!
//! A line carries NPC names and a side, never an entity: `npc_dota_hero_meepo` may be the seat's
//! hero or one of its clones, `npc_dota_lone_druid_bear1` is the only way to tell a bear's heal
//! from the druid's own. The index remembers what the state samples showed under each name, so
//! the projection can give a recipient or a healer its own entity instead of its owner's.

use dotaoss_proto::{EntityId, SlotId, Team, Vec2};
use rustc_hash::FxHashMap;

/// How long a unit stays nameable after a sample last showed it. A line may describe a unit that
/// died or left the view since, and an effect outlives its caster: Spider's Milk keeps healing for
/// 3 s, and a Shallow Grave ends, and heals, up to 6.5 s after it began (5.5 s, a talent adds 1 s)
/// while the clone that cast it may have been gone for most of that.
const RETAIN_TICKS: u32 = 7 * dotaoss_core::rules::TICKS_PER_SECOND;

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

/// Where a sample showed a unit and the health it had then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sighting {
    pub pos: Vec2,
    /// Its health on the latest sample.
    pub health: i32,
    /// Its health on the sample before, the health a line of the latest sample's stretch may
    /// still report.
    pub previous_health: i32,
}

#[derive(Clone, Copy)]
struct Seen {
    unit: CombatUnit,
    tick: u32,
    sighting: Option<Sighting>,
}

/// What a combat log line tells of the unit it names, besides its name and side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Clue {
    /// Nothing more: a standing unit, the one nearest to `near` when several share the name.
    Standing,
    /// The health a damage or heal line left it with, and what the line took or gave.
    Health { left: i32, change: i32 },
    /// It fell to a blow of this much damage: the unit of that name the latest samples stopped
    /// showing standing, or one still standing with no more health than the blow took.
    Fell(i32),
}

/// How recently a fallen unit must have stood to be the one a death line speaks of: two samples.
const FALL_WINDOW: u32 = 4;

/// How far from the other party of a line a same-named unit may stand and still be taken for the
/// one the line speaks of: past the longest attack and cast reach of a creep or summon.
const MAX_REACH: i64 = 1_600;

/// Health a unit may regain or lose to regeneration between two samples while a line reports it.
const HEALTH_SLACK: i64 = 8;

/// Units by NPC name and side, from the latest state samples.
#[derive(Default)]
pub(crate) struct CombatUnits {
    /// Radiant, Dire and the neutral side.
    sides: [FxHashMap<Box<str>, Vec<Seen>>; 3],
    /// The latest sample's tick: the units it showed stand now.
    latest: u32,
    /// Units a death line was already taken to speak of: a unit falls once.
    fallen: std::cell::RefCell<rustc_hash::FxHashSet<EntityId>>,
    /// The health the latest sample's lines have so far left each unit with, so that of two
    /// creeps one blow hits alike each line finds its own.
    booked: std::cell::RefCell<FxHashMap<EntityId, i32>>,
}

fn side(team: Team) -> Option<usize> {
    match team {
        Team::Neutral => Some(2),
        team => dotaoss_core::side_index(team),
    }
}

/// The name a unit is looked up by: its level or copy number is left out, since a line names the
/// template the unit was cast from (`npc_dota_lone_druid_bear1`) and the state may show another
/// level of it.
fn kind_of(name: &str) -> &str {
    name.trim_end_matches(|c: char| c.is_ascii_digit())
}

/// The one of `units` nearest to `near`, within reach of it.
fn nearest(units: &[&Seen], near: Vec2) -> Option<EntityId> {
    units
        .iter()
        .filter_map(|seen| {
            let at = seen.sighting?.pos;
            let dx = i64::from(at.x.to_int() - near.x.to_int());
            let dy = i64::from(at.y.to_int() - near.y.to_int());
            let distance_sq = dx * dx + dy * dy;
            (distance_sq <= MAX_REACH * MAX_REACH).then_some((distance_sq, seen.unit.id))
        })
        .min()
        .map(|(_, id)| id)
}

impl CombatUnits {
    pub(crate) fn clear(&mut self) {
        self.sides.iter_mut().for_each(FxHashMap::clear);
        self.latest = 0;
        self.fallen.get_mut().clear();
        self.booked.get_mut().clear();
    }

    /// A sample at `tick` shows `unit` standing under `name`.
    #[cfg(test)]
    pub(crate) fn observe(&mut self, tick: u32, name: &str, team: Team, unit: CombatUnit) {
        self.observe_at(tick, name, team, unit, None);
    }

    /// A sample at `tick` shows `unit` standing under `name` at `pos` with `health`.
    pub(crate) fn observe_at(
        &mut self,
        tick: u32,
        name: &str,
        team: Team,
        unit: CombatUnit,
        at: Option<(Vec2, i32)>,
    ) {
        let Some(side) = side(team) else {
            return;
        };
        if tick > self.latest {
            self.booked.get_mut().clear();
        }
        self.latest = self.latest.max(tick);
        if at.is_none_or(|(_, health)| health > 0) {
            self.fallen.get_mut().remove(&unit.id);
        }
        let (map, name) = (&mut self.sides[side], kind_of(name));
        let seen = match map.get_mut(name) {
            Some(seen) => seen,
            None => map.entry(name.into()).or_default(),
        };
        let held = seen.iter_mut().find(|held| held.unit.id == unit.id);
        let previous = held.as_deref().and_then(|held| {
            let before = held.sighting?;
            Some(if held.tick < tick {
                before.health
            } else {
                before.previous_health
            })
        });
        let sighting = at.map(|(pos, health)| Sighting {
            pos,
            health,
            previous_health: previous.unwrap_or(health),
        });
        let next = Seen {
            unit,
            tick,
            sighting,
        };
        if let Some(held) = held {
            *held = next;
        } else if seen.len() < MAX_PER_NAME {
            seen.push(next);
        }
    }

    /// Where the latest sample that showed `id` saw it.
    pub(crate) fn position(&self, id: EntityId) -> Option<Vec2> {
        self.sides
            .iter()
            .flat_map(FxHashMap::values)
            .flatten()
            .find(|seen| seen.unit.id == id)
            .and_then(|seen| seen.sighting)
            .map(|sighting| sighting.pos)
    }

    /// The unit a line speaks of, as the state tells it apart from others of its name: the only
    /// one of `wanted` kind under `name` (and `owner`, when known), or else the one `clue` and
    /// the line's other party at `near` single out. `None` while the state cannot tell.
    pub(crate) fn resolve(
        &self,
        name: &str,
        team: Team,
        wanted: Wanted,
        owner: Option<SlotId>,
        clue: Clue,
        near: Option<Vec2>,
    ) -> Option<EntityId> {
        let candidates: Vec<&Seen> = self.sides[side(team)?]
            .get(kind_of(name))?
            .iter()
            .filter(|seen| {
                wanted.admits(seen.unit.role)
                    && owner.is_none_or(|slot| seen.unit.owner == Some(slot))
            })
            .collect();
        let found = if let [only] = candidates.as_slice()
            && !matches!(
                clue,
                Clue::Fell(blow)
                    if only.tick == self.latest
                        && only.sighting.is_some_and(|at| {
                            i64::from(at.health) > i64::from(blow.max(0)) + HEALTH_SLACK
                        })
            )
            && !self.fallen.borrow().contains(&only.unit.id)
        {
            Some(only.unit.id)
        } else {
            let standing = |seen: &&&Seen| seen.tick == self.latest;
            let narrowed: Vec<&Seen> = match clue {
                Clue::Standing => candidates.iter().filter(standing).copied().collect(),
                Clue::Health { left, change } if left > 0 => {
                    self.changed_candidates(&candidates, left, change)
                }
                Clue::Health { change, .. } => self.killed_candidates(&candidates, change),
                Clue::Fell(blow) => self.fell_candidates(&candidates, blow),
            };
            match (narrowed.as_slice(), near) {
                ([only], _) => Some(only.unit.id),
                (_, Some(near)) => nearest(&narrowed, near),
                _ => None,
            }
        }?;
        match clue {
            Clue::Standing => {}
            Clue::Health { left, .. } => {
                self.booked.borrow_mut().insert(found, left);
            }
            Clue::Fell(_) => {
                self.fallen.borrow_mut().insert(found);
            }
        }
        Some(found)
    }

    /// The units of `candidates` a line may speak of that took the last of its unit's health:
    /// those the `change` was enough for and no line before it killed.
    fn killed_candidates<'a>(&self, candidates: &[&'a Seen], change: i32) -> Vec<&'a Seen> {
        let booked = self.booked.borrow();
        let fell = self.fell_candidates(candidates, 0);
        let killed: Vec<&Seen> = fell
            .iter()
            .filter(|seen| {
                let before = booked.get(&seen.unit.id).copied().or_else(|| {
                    let at = seen.sighting?;
                    Some(if seen.tick == self.latest {
                        at.previous_health
                    } else {
                        at.health
                    })
                });
                before.is_some_and(|before| {
                    before > 0 && i64::from(before) + i64::from(change) <= HEALTH_SLACK
                })
            })
            .copied()
            .collect();
        if killed.is_empty() { fell } else { killed }
    }

    /// Whether the latest samples stopped showing a unit so lately that it may have fallen in them.
    fn fell_lately(&self, seen: &Seen) -> bool {
        self.latest.saturating_sub(seen.tick) <= FALL_WINDOW
    }

    /// The units of `candidates` a line may speak of that left its unit with `left` health after
    /// a `change`: those whose health before was just as much more or less, first the ones it
    /// brought to the health the sample shows. Where lines the log does not hold came between,
    /// any unit whose health passed through `left`.
    fn changed_candidates<'a>(
        &self,
        candidates: &[&'a Seen],
        left: i32,
        change: i32,
    ) -> Vec<&'a Seen> {
        let booked = self.booked.borrow();
        let fits = |seen: &&Seen| {
            let at = seen.sighting?;
            let stands = seen.tick == self.latest;
            if !stands && !self.fell_lately(seen) {
                return None;
            }
            let before = booked.get(&seen.unit.id).copied().unwrap_or(if stands {
                at.previous_health
            } else {
                at.health
            });
            let now = if stands { at.health } else { 0 };
            // A line of the log may tell any numbers, whose sums no `i32` holds.
            let [before, now, left, change] = [before, now, left, change].map(i64::from);
            // Only a heal, which its own line tells, raises what a blow left by more than this.
            let ends_apart = change < 0 && now > left + HEALTH_SLACK;
            let gap = (before + change - left).abs();
            if gap <= HEALTH_SLACK {
                let goes_on = (now - left).abs() > HEALTH_SLACK;
                return Some((u8::from(ends_apart) * 2, goes_on, gap));
            }
            let passed = before.min(now) - HEALTH_SLACK..=before.max(now) + HEALTH_SLACK;
            (passed.contains(&left) && !ends_apart).then_some((1, false, 0))
        };
        let ranked: Vec<((u8, bool, i64), &Seen)> = candidates
            .iter()
            .filter_map(|&seen| Some((fits(&seen)?, seen)))
            .collect();
        let best = ranked.iter().map(|(rank, _)| *rank).min();
        ranked
            .into_iter()
            .filter(|(rank, _)| Some(*rank) == best)
            .map(|(_, seen)| seen)
            .collect()
    }

    /// The units of `candidates` a death line may speak of: those not yet taken to have fallen
    /// that the latest samples stopped showing standing, or else the standing ones with no more
    /// health than the lethal `blow`.
    fn fell_candidates<'a>(&self, candidates: &[&'a Seen], blow: i32) -> Vec<&'a Seen> {
        let fallen = self.fallen.borrow();
        let open = || {
            candidates
                .iter()
                .filter(|seen| !fallen.contains(&seen.unit.id))
                .copied()
        };
        let gone: Vec<&Seen> = open()
            .filter(|seen| seen.tick < self.latest && self.fell_lately(seen))
            .collect();
        if !gone.is_empty() {
            return gone;
        }
        open()
            .filter(|seen| {
                seen.tick == self.latest
                    && seen.sighting.is_some_and(|at| {
                        i64::from(at.health) <= i64::from(blow.max(0)) + HEALTH_SLACK
                    })
            })
            .collect()
    }

    /// Forgets what no sample has shown for a second.
    pub(crate) fn retire(&mut self, tick: u32) {
        for seen in self.sides.iter_mut().flat_map(FxHashMap::values_mut) {
            seen.retain(|held| tick.saturating_sub(held.tick) <= RETAIN_TICKS);
        }
        let sides = &self.sides;
        self.fallen.get_mut().retain(|id| {
            sides
                .iter()
                .flat_map(FxHashMap::values)
                .flatten()
                .any(|held| held.unit.id == *id)
        });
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(idx: u32) -> EntityId {
        EntityId::new(idx, 1)
    }

    fn unit(idx: u32, role: UnitRole, owner: Option<u8>) -> CombatUnit {
        CombatUnit {
            id: id(idx),
            role,
            owner: owner.and_then(SlotId::new),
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
        assert_eq!(pick(Some(SlotId::of::<4>())).map(|u| u.id), Some(id(7)));
        assert_eq!(pick(Some(SlotId::of::<8>())).map(|u| u.id), Some(id(9)));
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
        units.retire(100 + 13 * dotaoss_core::rules::TICKS_PER_SECOND / 2);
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

    const CREEP: &str = "npc_dota_creep_badguys_melee";

    /// Units of one name in a row away from the origin, each with its health before and now.
    fn row(name: &str, role: UnitRole, healths: &[(i32, i32)]) -> CombatUnits {
        let mut units = CombatUnits::default();
        for tick in [10, 12] {
            for (index, &(before, now)) in (1..).zip(healths) {
                let at = Vec2::from_ints(100 * index as i32, 0);
                let health = if tick == 10 { before } else { now };
                if health > 0 {
                    let seen = unit(index, role, None);
                    units.observe_at(tick, name, Team::Dire, seen, Some((at, health)));
                }
            }
        }
        units
    }

    fn lines(units: &CombatUnits, name: &str, wanted: Wanted, told: &[(i32, i32)]) -> Vec<u32> {
        let line = |&(change, left)| {
            let clue = Clue::Health { left, change };
            let found = units.resolve(name, Team::Dire, wanted, None, clue, Some(Vec2::ZERO));
            found.map_or(0, EntityId::index)
        };
        told.iter().map(line).collect()
    }

    #[test]
    fn a_line_of_a_hero_with_clones_speaks_of_the_body_with_the_health_it_left() {
        let name = "npc_dota_hero_meepo";
        let units = row(name, UnitRole::Clone, &[(900, 901), (865, 853), (700, 700)]);
        assert_eq!(lines(&units, name, Wanted::Body, &[(-12, 853)]), [2]);
    }

    #[test]
    fn creeps_one_blow_hit_alike_each_get_their_own_line() {
        let units = row(
            CREEP,
            UnitRole::Companion,
            &[(550, 490), (550, 490), (550, 550)],
        );
        let told = [(-60, 490), (-60, 490)];
        assert_eq!(lines(&units, CREEP, Wanted::Companion, &told), [1, 2]);
    }

    #[test]
    fn a_cleave_is_the_neighbour_s_whose_health_it_explains() {
        let units = row(CREEP, UnitRole::Companion, &[(560, 391), (560, 492)]);
        let told = [(-68, 492), (-169, 391)];
        assert_eq!(lines(&units, CREEP, Wanted::Companion, &told), [2, 1]);
    }

    #[test]
    fn blows_on_one_unit_follow_each_other_past_a_like_one_nearby() {
        let units = row(CREEP, UnitRole::Companion, &[(300, 300), (300, 180)]);
        let told = [(-60, 240), (-60, 180)];
        assert_eq!(lines(&units, CREEP, Wanted::Companion, &told), [2, 2]);
    }

    #[test]
    fn creeps_one_blow_killed_each_get_their_own_line() {
        let units = row(
            CREEP,
            UnitRole::Companion,
            &[(550, 550), (90, 0), (120, 0), (400, 0)],
        );
        let told = [(-150, 0), (-150, 0)];
        assert_eq!(lines(&units, CREEP, Wanted::Companion, &told), [2, 3]);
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

    #[test]
    fn clear_resets_latest_tick_for_standing_resolution() {
        let mut units = CombatUnits::default();
        units.observe(
            1800,
            "npc_dota_lycan_wolf1",
            Team::Radiant,
            unit(1, UnitRole::Companion, Some(0)),
        );
        units.clear();
        units.observe_at(
            630,
            "npc_dota_lycan_wolf1",
            Team::Radiant,
            unit(25, UnitRole::Companion, Some(0)),
            Some((Vec2::from_ints(0, 0), 300)),
        );
        units.observe_at(
            630,
            "npc_dota_lycan_wolf1",
            Team::Radiant,
            unit(26, UnitRole::Companion, Some(0)),
            Some((Vec2::from_ints(150, 0), 300)),
        );
        units.observe_at(
            660,
            "npc_dota_lycan_wolf1",
            Team::Radiant,
            unit(26, UnitRole::Companion, Some(0)),
            Some((Vec2::from_ints(150, 0), 300)),
        );
        let found = units.resolve(
            "npc_dota_lycan_wolf1",
            Team::Radiant,
            Wanted::Companion,
            Some(SlotId::of::<0>()),
            Clue::Standing,
            Some(Vec2::from_ints(300, 0)),
        );
        assert_eq!(found, Some(id(26)));
    }

    #[test]
    fn single_living_full_hp_unit_is_not_killed_by_unmatched_death_clue() {
        let mut units = CombatUnits::default();
        let creep = unit(30, UnitRole::Companion, None);
        units.observe_at(10, CREEP, Team::Radiant, creep, Some((Vec2::ZERO, 550)));
        units.observe_at(12, CREEP, Team::Radiant, creep, Some((Vec2::ZERO, 550)));
        let spurious = units.resolve(
            CREEP,
            Team::Radiant,
            Wanted::Companion,
            None,
            Clue::Fell(0),
            None,
        );
        assert_eq!(spurious, None);
        // After a newer tick passes without the creep standing, its real death resolves.
        units.observe_at(
            14,
            "npc_dota_hero_axe",
            Team::Dire,
            unit(11, UnitRole::Hero, Some(5)),
            Some((Vec2::ZERO, 600)),
        );
        let real = units.resolve(
            CREEP,
            Team::Radiant,
            Wanted::Companion,
            None,
            Clue::Fell(0),
            None,
        );
        assert_eq!(real, Some(id(30)));
    }
}
