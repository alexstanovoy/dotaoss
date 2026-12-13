//! Who a unit picks to attack when nobody told it.

use dotaoss_core::{
    Pierces, PriorityOrder, ability_def, class_rank, deniable, isqrt64, kind_def, rules,
};
use dotaoss_proto::{AbilityId, Fixed, Team, UnitKind, Vec2};

use crate::game::{Entity, Spots, UnitOrder, World};

/// Every entity that stands somewhere, by where it stood when laid, for
/// choosing targets among.
#[derive(Clone, Default)]
pub struct Candidates {
    spots: Spots<Entity>,
    /// The largest bound radius of any entity laid, in raw units.
    widest: i64,
}

/// Only the nearest candidate of each behaviour in the best class can win.
fn nearest_by_behaviour<Key: Copy + Ord>(
    found: impl Iterator<Item = (u8, i64, Key)>,
    behaviour: impl Fn(Key) -> u8,
) -> Option<Key> {
    let mut best_class = u8::MAX;
    let mut nearest = [None; 3];
    for (class, distance, other) in found {
        if class > best_class {
            continue;
        }
        if class < best_class {
            best_class = class;
            nearest.fill(None);
        }
        let candidate = (distance, other);
        let best = &mut nearest[usize::from(behaviour(other))];
        if best.is_none_or(|held| candidate < held) {
            *best = Some(candidate);
        }
    }
    let closest = nearest
        .iter()
        .flatten()
        .map(|&(distance, _)| distance)
        .min()?;
    let tied = closest + i64::from(rules::units(rules::AGGRO_TIE_RANGE).raw);
    nearest
        .into_iter()
        .flatten()
        .find_map(|(distance, other)| (distance <= tied).then_some(other))
}

impl World {
    /// Where every entity stands now, for choosing targets among.
    pub fn candidates(&self) -> Candidates {
        let mut candidates = Candidates::default();
        self.lay_candidates(&mut candidates);
        candidates
    }

    /// Lays candidates afresh from where every entity stands now.
    pub fn lay_candidates(&self, candidates: &mut Candidates) {
        candidates.spots.clear();
        candidates.widest = 0;
        for entity in self.entities.iter() {
            if self.loot.get(entity).is_some() || self.rune.contains(entity) {
                continue;
            }
            let Some(at) = self.transform.get(entity) else {
                continue;
            };
            candidates.spots.push(at.pos, entity);
            let bound = self.hull.get(entity).map_or(0, |hull| hull.bound.raw);
            candidates.widest = candidates.widest.max(i64::from(bound).abs());
        }
        candidates.spots.sort();
    }

    /// Every candidate that may stand within a range of a seeker at a spot,
    /// edge to edge; the range itself is checked by the caller.
    pub(crate) fn near<'a>(
        &self,
        seeker: Entity,
        at: Vec2,
        range: Fixed,
        candidates: &'a Candidates,
    ) -> impl Iterator<Item = Entity> + 'a {
        let own = self.hull.get(seeker).map_or(0, |hull| hull.bound.raw);
        let reach = i64::from(range.raw).abs() + i64::from(own).abs() + candidates.widest;
        candidates.spots.around(at, reach)
    }

    pub fn priority_of(&self, entity: Entity) -> PriorityOrder {
        self.kind
            .get(entity)
            .map_or(PriorityOrder::Normal, |kind| kind_def(*kind).priority)
    }

    /// Whether one entity attacks another of its own accord.
    ///
    /// Never one of its own side, anything down, anything its side cannot
    /// see, or anything invulnerable. The jungle pays a courier no mind; a
    /// structure never takes on the jungle, and a lane creep takes on only the
    /// neutrals of a pull camp.
    pub fn hostile(&self, seeker: Entity, target: Entity) -> bool {
        self.can_see_of(seeker, target) && self.hostile_unseen(seeker, target)
    }

    pub(crate) fn hostile_spell_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Entity,
    ) -> bool {
        if ability == AbilityId::ENSNARE {
            self.can_see_of(caster, target)
                && dotaoss_core::hostile_body(
                    self.team.get(caster).copied(),
                    self.team.get(target).copied(),
                    self.alive(target),
                    self.ensnare_excludes_target(target),
                )
        } else if ability == AbilityId::STORM_BOLT && self.has_scepter(caster) {
            self.can_see_of(caster, target)
                && !self.is_escape_boxed(target)
                && dotaoss_core::hostile_body(
                    self.team.get(caster).copied(),
                    self.team.get(target).copied(),
                    self.alive(target),
                    self.is_untargetable(target)
                        || self.stats.get(target).is_some_and(|s| s.out_of_world),
                )
        } else {
            self.hostile(caster, target)
        }
    }

    /// Whether an ability's effect reaches a unit under Dota 7.33+ Debuff Immunity:
    /// heroes and creeps can be targeted and struck through Debuff Immunity (non-piercing
    /// debuffs are suppressed dormantly and non-piercing Pure damage is blocked in `hitting`);
    /// a spell-immune courier still requires `Pierces::All`.
    pub(crate) fn spell_reaches(&self, ability: AbilityId, target: Entity) -> bool {
        if !self
            .stats
            .get(target)
            .is_some_and(|stats| stats.spell_immune)
        {
            return true;
        }
        let kind = self.kind.get(target).copied();
        if kind != Some(UnitKind::Courier) {
            return true;
        }
        ability_def(ability)
            .map_or(Pierces::No, |def| def.pierces)
            .reaches(kind)
    }

    /// Whether `ability` may hit `target` (neither invulnerable, nor a glyphed creep, and
    /// piercing spell immunity if `target` is spell immune).
    pub(crate) fn spell_can_hit(&self, ability: AbilityId, target: Entity) -> bool {
        let Some(&kind) = self.kind.get(target) else {
            return false;
        };
        if self.stats.get(target).is_some_and(|stats| {
            stats.out_of_world || stats.invulnerable || (kind_def(kind).creep && stats.glyph)
        }) {
            return false;
        }
        self.spell_reaches(ability, target)
    }

    /// Whether one entity would attack another of its own accord were it
    /// seen: [`hostile`](World::hostile) less the sight.
    pub fn hostile_unseen(&self, seeker: Entity, target: Entity) -> bool {
        let (Some(mine), Some(theirs)) = (
            self.team.get(seeker).copied(),
            self.team.get(target).copied(),
        ) else {
            return false;
        };
        if self.is_escape_boxed(target)
            || !dotaoss_core::hostile_body(
                Some(mine),
                Some(theirs),
                self.alive(target),
                self.is_untargetable(target)
                    || self
                        .stats
                        .get(target)
                        .is_some_and(|s| s.out_of_world || s.invulnerable),
            )
        {
            return false;
        }
        if self.kind.get(target) == Some(&UnitKind::Hero)
            && self
                .lane_ai
                .get(seeker)
                .is_some_and(|ai| ai.first_wave && !ai.aggro_unlocked)
            && self.clock() < self.schedule().free_aggro()
        {
            return false;
        }
        if mine == Team::Neutral
            && self.kind.get(target) == Some(&UnitKind::Courier)
            && self
                .neutral
                .get(seeker)
                .is_none_or(|kind| !kind.neutral().home.attacks_couriers)
        {
            return false;
        }
        if theirs == Team::Neutral {
            let seeker_kind = self.kind.get(seeker).copied();
            if seeker_kind.is_some_and(|kind| kind_def(kind).structure) {
                return false;
            }
            if seeker_kind.is_some_and(|kind| kind_def(kind).lane_creep) {
                return self
                    .kind
                    .get(target)
                    .is_some_and(|&kind| kind == UnitKind::CreepNeutral);
            }
        }
        true
    }

    /// Where a hero sits among equally close candidates.
    ///
    /// Zero for one attacking a hero of the seeker's own side, two for one
    /// attacking its own allies, one for everything else.
    fn behaviour_rank(&self, seeker_team: Team, candidate: Entity) -> u8 {
        if self.kind.get(candidate) != Some(&UnitKind::Hero) {
            return 1;
        }
        let Some(UnitOrder::Attack { target, .. }) = self.orders.get(candidate).map(|o| o.current)
        else {
            return 1;
        };
        dotaoss_core::behaviour_rank(
            seeker_team,
            self.team.get(candidate).copied(),
            self.team.get(target).copied(),
            self.kind.get(target).copied(),
        )
    }

    /// The target an entity acquires within `range`, or nothing.
    ///
    /// The best class decides first. Siege units prefer enemies attacking them,
    /// then those attacking an ally, then the nearest eligible target by hull edge.
    /// Other units compare the actions of enemies within the ordinary distance tie range.
    pub fn acquire_attack_target(
        &self,
        seeker: Entity,
        range: Fixed,
        order: PriorityOrder,
        candidates: &Candidates,
    ) -> Option<Entity> {
        self.acquire_demoting(seeker, range, order, None, candidates)
    }

    /// The same, with one candidate put last however close it stands.
    pub fn acquire_demoting(
        &self,
        seeker: Entity,
        range: Fixed,
        order: PriorityOrder,
        demoted: Option<Entity>,
        candidates: &Candidates,
    ) -> Option<Entity> {
        if order == PriorityOrder::Tower {
            return self.best_valid_in_range_demoting(seeker, range, demoted, candidates);
        }
        self.ranked(seeker, range, order, demoted, candidates)
            .or_else(|| demoted.filter(|&last| self.reachable(seeker, range, last)))
    }

    /// Whether an entity is a candidate for another's attacks at all: none
    /// that no attack reaches.
    pub fn reachable(&self, seeker: Entity, range: Fixed, other: Entity) -> bool {
        self.within_reach(seeker, other, range)
            && self.hostile(seeker, other)
            && self.attack_form_allows_target(seeker, other)
    }

    /// Whether two entities stand within `reach` of each other, edge to edge.
    pub(crate) fn within_reach(&self, one: Entity, other: Entity, reach: Fixed) -> bool {
        let (Some(here), Some(there)) = (self.pos(one), self.pos(other)) else {
            return false;
        };
        here.within(there, reach + self.hulls(one, other))
    }

    /// The bound radii of a pair added together: how far apart their
    /// centres stand when they touch edge to edge.
    pub(crate) fn hulls(&self, one: Entity, other: Entity) -> Fixed {
        self.hull.get(one).map_or(Fixed::ZERO, |h| h.bound)
            + self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound)
    }

    /// The best candidate by class, then closeness, then what it is doing.
    fn ranked(
        &self,
        seeker: Entity,
        range: Fixed,
        order: PriorityOrder,
        skip: Option<Entity>,
        candidates: &Candidates,
    ) -> Option<Entity> {
        let side = self.team.get(seeker).copied()?;
        let at = self.pos(seeker)?;
        let found = self
            .near(seeker, at, range, candidates)
            .filter_map(|other| {
                if other == seeker || Some(other) == skip || !self.reachable(seeker, range, other) {
                    return None;
                }
                let their_at = self.pos(other)?;
                let kind = *self.kind.get(other)?;
                let class = class_rank(kind_def(kind).target_class, order);
                let mut distance = isqrt64(at.distance_squared(their_at));
                if order == PriorityOrder::SiegeFirst {
                    distance -= i64::from(self.hull.get(other).map_or(0, |hull| hull.bound.raw));
                }
                Some((class, distance, other))
            });
        if order == PriorityOrder::SiegeFirst {
            return found
                .map(|(class, distance, other)| {
                    // An attack order sets the victim during the approach. Pending spells
                    // have a separate target and do not enter attack acquisition.
                    let victim = match self.orders.get(other).map(|orders| orders.current) {
                        Some(UnitOrder::Attack { target, .. }) => Some(target),
                        _ => self.target_of(other),
                    };
                    let tower_on_ally_hero = self.kind.get(other) == Some(&UnitKind::Tower)
                        && victim.is_some_and(|v| {
                            self.team.get(v) == Some(&side)
                                && self.kind.get(v) == Some(&UnitKind::Hero)
                        });
                    let aggression = match victim {
                        Some(victim) if victim == seeker => 0,
                        Some(victim)
                            if self.team.get(victim) == Some(&side) && !tower_on_ally_hero =>
                        {
                            1
                        }
                        _ => 2,
                    };
                    ((class, aggression, distance), other)
                })
                .min_by_key(|&(key, other)| (key, self.tie_key(seeker, other)))
                .map(|(_, other)| other);
        }
        nearest_by_behaviour(found, |other| self.behaviour_rank(side, other))
    }

    /// Whether `unit` may execute a deny attack against a ground rune (Dota 7.42a build 7029:
    /// any attacking hero, illusion, or player-controlled summon — not couriers or wards).
    pub(crate) fn can_deny_rune(&self, unit: Entity) -> bool {
        self.can_attack(unit)
            && !matches!(
                self.kind.get(unit),
                Some(
                    UnitKind::Courier
                        | UnitKind::Ward
                        | UnitKind::WardSentry
                        | UnitKind::WardCombat
                )
            )
    }

    /// Whether one entity may be attacked by another on an order.
    ///
    /// Only what is alive, seen by the attacker's side and open to attacks.
    /// An enemy may unless it is invulnerable; one of your own only once it
    /// is [`deniable`](World::deniable). A ground rune may be attacked by any
    /// unit satisfying [`can_deny_rune`](World::can_deny_rune).
    pub fn may_attack_on_order(&self, attacker: Entity, on: Entity) -> bool {
        if self.rune.contains(on) {
            return self.can_deny_rune(attacker) && self.can_see_of(attacker, on);
        }
        if !self.alive(on)
            || !self.can_see_of(attacker, on)
            || !self.attack_form_allows_target(attacker, on)
            || self.is_escape_boxed(on)
            || self.is_teammate_loot(attacker, on)
        {
            return false;
        }
        let (Some(mine), Some(theirs)) =
            (self.team.get(attacker).copied(), self.team.get(on).copied())
        else {
            return false;
        };
        if mine != theirs
            || self
                .little_friend(attacker)
                .is_some_and(|order| order.target == on)
        {
            return !self.is_untargetable(on)
                && !self
                    .stats
                    .get(on)
                    .is_some_and(|s| s.out_of_world || s.invulnerable);
        }
        if let Some(&kind) = self.kind.get(on)
            && kind_def(kind).lane_creep
            && let Some(percent) = self.feast_creep_deny_percent(attacker)
            && let (Some(health), Some(stats)) = (self.health.get(on), self.stats.get(on))
        {
            return i64::from(health.hp.raw) * 100
                < i64::from(stats.max_hp.raw) * i64::from(percent);
        }
        self.owns_power_cog(attacker, on) || self.deniable(on)
    }

    /// Whether one of your own is worn down far enough to be put out.
    ///
    /// A lane creep goes below [`DENY_HP_PCT`](dotaoss_core::rules::DENY_HP_PCT)
    /// of what it can hold, a ward below
    /// [`WARD_DENY_HP_PCT`](dotaoss_core::rules::WARD_DENY_HP_PCT), a building
    /// below [`DENY_BUILDING_HP_PCT`](dotaoss_core::rules::DENY_BUILDING_HP_PCT).
    /// A hero goes only under an effect that lets it, strictly below that
    /// effect's share of its health ([`World::hero_deny_pct`]); nothing else
    /// of your own goes at all.
    pub fn deniable(&self, entity: Entity) -> bool {
        let (Some(kind), Some(health), Some(stats)) = (
            self.kind.get(entity).copied(),
            self.health.get(entity),
            self.stats.get(entity),
        ) else {
            return false;
        };
        if kind == dotaoss_proto::UnitKind::Hero {
            return self.hero_deny_pct(entity).is_some_and(|pct| {
                i64::from(health.hp.raw) * 100 < i64::from(stats.max_hp.raw) * i64::from(pct)
            });
        }
        deniable(kind, health.hp, stats.max_hp)
    }

    /// The share of its health (%) below which allies may deny a hero: the largest an active,
    /// unsuppressed effect on it allows (Shadow Strike's, Doom's `deniable_pct`), if any does.
    fn hero_deny_pct(&self, hero: Entity) -> Option<i32> {
        let mods = self.modifiers.get(hero)?;
        let debuff_immune = crate::game::has_debuff_immunity(mods);
        mods.active()
            .filter(|held| !crate::game::modifier_suppressed_by_immunity(held, debuff_immune))
            .filter_map(|held| match held.kind {
                dotaoss_core::ModifierKind::ShadowStrike { .. } => {
                    Some(dotaoss_core::rules::SHADOW_STRIKE_DENY_HP_PCT)
                }
                dotaoss_core::ModifierKind::Periodic {
                    effect: dotaoss_proto::EffectId::DOOM,
                    ..
                } => Some(self.doom_deny_pct(held.source)),
                dotaoss_core::ModifierKind::Periodic {
                    effect: dotaoss_proto::EffectId::VENOMANCER_VENOMOUS_GALE,
                    ..
                } => Some(25),
                _ => None,
            })
            .max()
    }

    /// Whether the attacker's side sees the other one.
    pub fn can_see_of(&self, attacker: Entity, on: Entity) -> bool {
        if self.is_reflection(attacker) && self.reflection_target(attacker) != Some(on) {
            return false;
        }
        self.team.get(attacker).copied().is_some_and(|side| {
            self.can_see(side, on)
                || (self.all_vision
                    && side != Team::Neutral
                    && !self.hides_from_shared_sight(on)
                    && self
                        .visibility
                        .get(on)
                        .is_some_and(|seen| seen.by(Team::Radiant) || seen.by(Team::Dire)))
        })
    }
}

#[cfg(test)]
mod ranking_tests {
    use super::*;

    #[test]
    fn targeting_stream_agrees_with_the_ranked_slice() {
        let close = i64::from(rules::units(rules::AGGRO_TIE_RANGE).raw);
        let rows = [
            (2, 1, 3),
            (1, 2 * close + 2, 0),
            (1, close + 2, 1),
            (1, 2, 5),
            (0, 3 * close, 6),
            (0, 4 * close + 1, 9),
            (0, 3 * close, 4),
            (0, 3 * close, 7),
        ];
        let rank = |key: u8| key % 3;
        for prefix in 0..=rows.len() {
            let candidates = &rows[..prefix];
            let expected = dotaoss_core::pick_target(candidates, rank);
            assert_eq!(
                nearest_by_behaviour(candidates.iter().copied(), rank),
                expected
            );
            assert_eq!(
                nearest_by_behaviour(candidates.iter().rev().copied(), rank),
                expected
            );
        }
    }
}
