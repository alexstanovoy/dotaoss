//! Ember Spirit's abilities: Immolation (innate), Searing Chains, Sleight of Fist,
//! Flame Guard, Fire Remnant, and Activate Fire Remnant.

use dotaoss_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind, clamp_to_map, move_towards,
    per_tick, point_along, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, RelocationCause, Target, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::{Specimen, StateHash};
use crate::game::area_scratch::AreaTargets;
use crate::game::{CooldownAdjust, Entity, InstantAttackSpec, Modifier, RemovalReason, World};
use dotaoss_core::heroes::ember_spirit::data::{
    EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT_V, EMBER_SPIRIT_FIRE_REMNANT_V, EMBER_SPIRIT_FLAME_GUARD_V,
    EMBER_SPIRIT_IMMOLATION_V, EMBER_SPIRIT_SEARING_CHAINS_V, EMBER_SPIRIT_SLEIGHT_OF_FIST_V,
};

/// Global bounded cap on active Fire Remnants.
pub const MAX_FIRE_REMNANTS: usize = 32;
/// Per-hero bounded cap on concurrent Fire Remnants.
pub const MAX_FIRE_REMNANTS_PER_HERO: usize = 10;

/// An active Fire Remnant rushing to or standing at `target_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FireRemnant {
    pub id: Entity,
    pub owner: Entity,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub arrived: bool,
}

/// Active Sleight of Fist slash sequence for one caster.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SleightOfFistState {
    pub caster: Entity,
    pub start_pos: Vec2,
    pub level: u8,
    pub targets: Vec<Entity>,
    pub next_index: usize,
    pub next_slash_tick: u32,
}

/// Active Activate Fire Remnant dash visiting remnants in order.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FireRemnantDash {
    pub caster: Entity,
    pub level: u8,
    pub waypoints: Vec<Vec2>,
    pub next_idx: usize,
    pub speed_per_tick: Fixed,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
struct FlameGuardAura {
    caster: Entity,
    /// The tick it was cast on, which it looks for whom to burn from.
    since: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
struct FlameBurn {
    caster: Entity,
    victim: Entity,
    /// The tick the aura took hold of the victim, which its burn beats from.
    since: u32,
    until: u32,
}

/// Match-scoped Ember Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x2e)]
pub struct EmberSpiritState {
    pub remnants: Vec<FireRemnant>,
    pub sleights: Vec<SleightOfFistState>,
    pub dashes: Vec<FireRemnantDash>,
    dash_landed_at: Vec<(Entity, u32)>,
    guards: Vec<FlameGuardAura>,
    burns: Vec<FlameBurn>,
}

impl EmberSpiritState {
    pub fn is_idle(&self) -> bool {
        let Self {
            remnants,
            sleights,
            dashes,
            dash_landed_at,
            guards,
            burns,
        } = self;
        remnants.is_empty()
            && sleights.is_empty()
            && dashes.is_empty()
            && dash_landed_at.is_empty()
            && guards.is_empty()
            && burns.is_empty()
    }
}
impl World {
    /// Q — Searing Chains: roots up to `unit_count` random nearby enemies and deals Magical DoT.
    pub(crate) fn cast_searing_chains(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let idx = level.min(3);
        let data = &EMBER_SPIRIT_SEARING_CHAINS_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let max_units = self.lv_int(caster, &data.unit_count, idx).max(1) as usize;
        let dur = self.lv_ticks(caster, &data.duration, idx);
        let dps = self.lv_int(caster, &data.damage_per_second, idx);
        let interval = self.lv_ticks(caster, &data.tick_interval, idx).max(1);
        let beat_dmg = (dps * interval as i32) / rules::TICKS_PER_SECOND as i32;

        let mut candidates =
            self.enemy_area_targets(caster, origin, crate::game::Radius::aoe(radius), true);
        // Debuff immunity holds off the root alone: the burn goes on, weakened.
        candidates.retain(|&unit| !self.stats.get(unit).is_some_and(|stats| stats.hides));
        // Deterministic Fisher-Yates partial shuffle from the caster's own choices.
        let count = candidates.len().min(max_units);
        let mut choice = self.spell_choice(caster, 0);
        for i in 0..count {
            let rem = candidates.len() - i;
            let pick = i + (choice.below(rem as u32) as usize);
            candidates.swap(i, pick);
        }
        for &victim in &candidates[..count] {
            let mod_kind = ModifierKind::periodic(
                EffectId::SEARING_CHAINS,
                period_of(interval),
                beat_dmg,
                DamageKind::Magical,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                ModFlags::NONE,
            );
            self.put_stat_modifier(
                victim,
                Modifier::from_delta(
                    mod_kind,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SEARING_CHAINS)),
                    Some(dur),
                ),
            );
        }
        true
    }

    /// W — Sleight of Fist: slashes every enemy in AoE once every `attack_interval` while
    /// invulnerable, then returns to the starting position.
    pub(crate) fn is_sleight_of_fisting(&self, caster: Entity) -> bool {
        self.ember_spirit
            .sleights
            .iter()
            .any(|s| s.caster == caster)
    }

    /// Whether Ember is dashing through his Fire Remnants (or just landed on this tick):
    /// the dash owns his movement and swings, and a pending walk resumes on the following frame.
    pub(crate) fn is_fire_remnant_dashing(&self, caster: Entity) -> bool {
        self.ember_spirit.dashes.iter().any(|d| d.caster == caster)
            || self
                .ember_spirit
                .dash_landed_at
                .iter()
                .any(|&(c, tick)| c == caster && tick == self.tick)
    }

    pub(crate) fn cast_sleight_of_fist(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let idx = level.min(3);
        let range =
            self.ability_cast_range(caster, AbilityId::SLEIGHT_OF_FIST, idx as u8 + 1, false);
        let (start_pos, aim, _) =
            self.validate_point_cast(caster, AbilityId::SLEIGHT_OF_FIST, target, Some(range))?;
        let data = &EMBER_SPIRIT_SLEIGHT_OF_FIST_V;
        let max_charges = self.lv_int(caster, &data.ability_charges, idx);
        let adjust = if max_charges > 0 {
            self.consume_ability_charge(caster, AbilityId::SLEIGHT_OF_FIST)?
        } else {
            CooldownAdjust::None
        };

        let radius = self.lv_int(caster, &data.radius, idx);
        let targets = self.sleight_targets(caster, aim, radius);
        if targets.is_empty() {
            return Some(adjust);
        }

        let interval = self.lv_ticks(caster, &data.attack_interval, idx).max(1);
        let total_dur = (targets.len() as u32) * interval + 10;
        self.put_stat_modifier(
            caster,
            Modifier::from_delta(
                ModifierKind::state(EffectId::SLEIGHT_OF_FIST_CASTER, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::SLEIGHT_OF_FIST)),
                Some(total_dur),
            ),
        );

        // Replace any existing sleight for this caster (should not normally overlap).
        self.ember_spirit.sleights.retain(|s| s.caster != caster);
        self.ember_spirit.sleights.push(SleightOfFistState {
            caster,
            start_pos,
            level: idx as u8,
            targets: targets.to_vec(),
            next_index: 0,
            next_slash_tick: self.tick,
        });
        // Execute the first slash immediately on the cast tick.
        self.step_sleight_for(caster);
        Some(adjust)
    }

    /// Dota's Sleight takes only what Ember's team sees (`FOW_VISIBLE | NO_INVIS`): a slash on a
    /// fogged or invisible unit would both hurt it and put Ember beside it.
    fn sleight_targets(&self, caster: Entity, aim: Vec2, radius: i32) -> AreaTargets {
        let Some(query) =
            self.enemy_area_query(caster, aim, crate::game::Radius::aoe(radius), true)
        else {
            return self.area_scratch.take();
        };
        self.area_targets(query.seen_by(query.side))
    }

    fn step_sleight_for(&mut self, caster: Entity) {
        let Some(pos_idx) = self
            .ember_spirit
            .sleights
            .iter()
            .position(|s| s.caster == caster)
        else {
            return;
        };
        let data = &EMBER_SPIRIT_SLEIGHT_OF_FIST_V;
        let lvl = usize::from(self.ember_spirit.sleights[pos_idx].level).min(3);
        let interval = self.lv_ticks(caster, &data.attack_interval, lvl).max(1);
        let effectiveness = self.lv_int(caster, &data.attack_effectiveness, lvl);
        let bonus_hero = self.lv_int(caster, &data.bonus_hero_damage, lvl);

        let sleight = &self.ember_spirit.sleights[pos_idx];
        let target = sleight
            .targets
            .iter()
            .copied()
            .enumerate()
            .skip(sleight.next_index)
            .find(|&(_, victim)| {
                self.alive(victim)
                    && !self.is_out_of_world(victim)
                    && self.can_see_of(caster, victim)
            });
        if let Some((index, victim)) = target {
            self.ember_spirit.sleights[pos_idx].next_index = index + 1;
            if let (Some(vpos), Some(tr)) = (self.pos(victim), self.transform.get(caster)) {
                // Retain an attack direction when the primary hit lands, including for cleave.
                let slash_from = if tr.pos == vpos {
                    dotaoss_core::point_ahead(
                        vpos,
                        dotaoss_proto::Angle {
                            brads: tr.facing.brads.wrapping_add(32768),
                        },
                        Fixed::ONE,
                    )
                } else {
                    point_along(vpos, tr.pos, Fixed::ONE)
                };
                self.place_unit(caster, slash_from, RelocationCause::Blink);
            }
            let bonus = if self.kind.get(victim) == Some(&UnitKind::Hero) {
                bonus_hero
            } else {
                0
            };
            self.perform_instant_attack(InstantAttackSpec {
                roll_damage: true,
                inflictor: Some(dotaoss_proto::Inflictor::Ability(
                    AbilityId::SLEIGHT_OF_FIST,
                )),
                item_potency: Some(dotaoss_core::ItemPotency::from_percent(effectiveness as u8)),
                bonus_flat_damage: bonus,
                ..InstantAttackSpec::with_procs(caster, victim)
            });
            self.ember_spirit.sleights[pos_idx].next_slash_tick = self.tick + interval;
        } else {
            let finished = self.ember_spirit.sleights.remove(pos_idx);
            self.finish_sleight_of_fist(caster, finished.start_pos);
        }
    }

    fn finish_sleight_of_fist(&mut self, caster: Entity, start_pos: Vec2) {
        self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
            h.kind.effect_id() == EffectId::SLEIGHT_OF_FIST_CASTER
        });
        if self.alive(caster) {
            let landing = self.resolve_landing_for(caster, start_pos).at;
            self.place_unit(caster, landing, RelocationCause::Blink);
        }
        self.ensure_stats(caster);
    }

    /// E — Flame Guard: grants a Magical damage barrier and deals AoE Magical DoT around Ember
    /// Spirit while the barrier holds.
    pub(crate) fn cast_flame_guard(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(3);
        let data = &EMBER_SPIRIT_FLAME_GUARD_V;
        let dur = self.lv_ticks(caster, &data.duration, idx);
        let absorb = self.lv_int(caster, &data.absorb_amount, idx).max(1);
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::FLAME_GUARD
        });
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::Barrier {
                    effect: EffectId::FLAME_GUARD,
                    dispel: CoreDispel::Basic,
                    kind: BarrierKind::Magical,
                    remaining: absorb,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::FLAME_GUARD)),
                Some(dur),
            ),
        );
        if !self
            .ember_spirit
            .guards
            .iter()
            .any(|guard| guard.caster == caster)
        {
            let since = self.tick;
            self.ember_spirit
                .guards
                .push(FlameGuardAura { caster, since });
        }
        self.ensure_stats(caster);
        true
    }

    /// R — Fire Remnant: sends a charge-based Fire Remnant rushing to the target position.
    pub(crate) fn cast_fire_remnant(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let aim = match target {
            Target::Pos(p) => clamp_to_map(p),
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u))?,
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        let origin = self.pos(caster)?;
        let adjust = self.consume_ability_charge(caster, AbilityId::FIRE_REMNANT)?;
        let idx = level.min(2);
        let max_range =
            self.ability_cast_range(caster, AbilityId::FIRE_REMNANT, (idx + 1) as u8, false);
        let target_pos = clamp_to_map(move_towards(
            origin,
            aim,
            rules::units(self.reach_of(caster, max_range)),
        ));
        self.spawn_fire_remnant(caster, origin, target_pos, idx);
        Some(adjust)
    }

    fn spawn_fire_remnant(&mut self, caster: Entity, origin: Vec2, target_pos: Vec2, idx: usize) {
        let data = &EMBER_SPIRIT_FIRE_REMNANT_V;
        let caster_ms = self
            .stats
            .get(caster)
            .map_or(295, |s| s.move_speed.to_int().max(100));
        let speed_mult = self.lv_int(caster, &data.speed_multiplier, idx).max(100);
        let scepter_mult = self
            .lv_int(caster, &data.scepter_speed_multiplier, idx)
            .max(1);
        let speed = caster_ms * speed_mult * scepter_mult / 100;
        let dur = self
            .lv_ticks(caster, &data.duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;

        let owned = self
            .ember_spirit
            .remnants
            .iter()
            .filter(|r| r.owner == caster);
        if owned.clone().count() >= MAX_FIRE_REMNANTS_PER_HERO
            && let Some(oldest) = self
                .ember_spirit
                .remnants
                .iter()
                .position(|r| r.owner == caster)
        {
            self.remove_fire_remnant(oldest);
        }
        if self.ember_spirit.remnants.len() >= MAX_FIRE_REMNANTS {
            let caster_team = self.team.get(caster).copied();
            let victim = self
                .ember_spirit
                .remnants
                .iter()
                .position(|r| r.owner == caster)
                .or_else(|| {
                    self.ember_spirit
                        .remnants
                        .iter()
                        .position(|r| self.team.get(r.owner).copied() == caster_team)
                })
                .unwrap_or(0);
            self.remove_fire_remnant(victim);
        }
        let id = self.spawn_remnant_unit(
            caster,
            &dotaoss_core::FIRE_REMNANT_UNIT,
            AbilityId::FIRE_REMNANT,
            origin,
            u32::from(dur),
        );
        self.ember_spirit.remnants.push(FireRemnant {
            id,
            owner: caster,
            pos: origin,
            target_pos,
            speed_per_tick: per_tick(Fixed::from_int(speed)),
            arrived: origin == target_pos,
        });
    }

    fn remove_fire_remnant(&mut self, index: usize) -> FireRemnant {
        let remnant = self.ember_spirit.remnants.remove(index);
        self.despawn(remnant.id);
        remnant
    }

    fn collect_remnant_waypoints(&mut self, caster: Entity, origin: Vec2, aim: Vec2) -> Vec<Vec2> {
        let mut owned = Vec::new();
        for index in (0..self.ember_spirit.remnants.len()).rev() {
            if self.ember_spirit.remnants[index].owner == caster {
                owned.push(self.remove_fire_remnant(index));
            }
        }
        let nearest = |point, remnants: &[FireRemnant]| {
            remnants
                .iter()
                .enumerate()
                .min_by_key(|(_, r)| (r.pos.distance_squared(point), r.id.index().0))
                .map(|(index, _)| index)
        };
        let Some(last) = nearest(aim, &owned) else {
            return Vec::new();
        };
        let last = owned.swap_remove(last).pos;
        let mut waypoints = Vec::with_capacity(owned.len() + 1);
        let mut from = origin;
        for _ in 0..owned.len() {
            let index = nearest(from, &owned).expect("one remaining waypoint");
            from = owned.swap_remove(index).pos;
            waypoints.push(from);
        }
        waypoints.push(last);
        waypoints
    }

    /// D — Activate Fire Remnant: dashes invulnerably through all active Fire Remnants in order,
    /// ending at the remnant closest to `target` and exploding each for AoE Magical damage.
    pub(crate) fn cast_activate_fire_remnant(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let aim = match target {
            Target::Pos(p) => clamp_to_map(p),
            Target::Unit(id) => match self.of_wire(id).and_then(|u| self.pos(u)) {
                Some(p) => p,
                None => return false,
            },
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let waypoints = self.collect_remnant_waypoints(caster, origin, aim);
        if waypoints.is_empty() {
            return false;
        }
        self.cancel_sleight_for_dash(caster);
        self.start_fire_remnant_dash(caster, level.min(2), waypoints);
        true
    }

    fn cancel_sleight_for_dash(&mut self, caster: Entity) {
        self.ember_spirit.sleights.retain(|s| s.caster != caster);
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::SLEIGHT_OF_FIST_CASTER
        });
    }

    fn start_fire_remnant_dash(&mut self, caster: Entity, idx: usize, waypoints: Vec<Vec2>) {
        let speed = self
            .lv_int(caster, &EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT_V.speed, idx)
            .max(1300);
        self.put_stat_modifier(
            caster,
            Modifier::from_delta(
                ModifierKind::state(EffectId::FIRE_REMNANT_DASH, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ACTIVATE_FIRE_REMNANT)),
                Some(600),
            ),
        );
        self.ember_spirit.dashes.retain(|d| d.caster != caster);
        self.ember_spirit.dashes.push(FireRemnantDash {
            caster,
            level: idx as u8,
            waypoints,
            next_idx: 0,
            speed_per_tick: per_tick(Fixed::from_int(speed)),
            hit: Vec::new(),
        });
    }

    /// Aghanim's Shard: restores 1 Fire Remnant charge when an enemy hero dies near Ember Spirit
    /// (or is killed by Ember Spirit).
    #[inline(never)]
    pub(crate) fn on_death_ember_spirit(&mut self, victim: Entity, killer: Option<Entity>) {
        if !self.is_non_illusion_hero(victim) {
            return;
        }
        let Some(at) = self.pos(victim) else {
            return;
        };
        if self.has_shard(victim)
            && let Some(level) = self
                .carried_level(victim, AbilityId::FIRE_REMNANT)
                .checked_sub(1)
        {
            self.spawn_fire_remnant(victim, at, at, usize::from(level));
        }
        let mut owners = self.kit_carrying_heroes();
        if let Some(killer) = killer.filter(|killer| !owners.contains(killer)) {
            owners.push(killer);
        }
        for owner in owners {
            if !self.is_non_illusion_hero(owner)
                || !self.alive(owner)
                || !self.foes(owner, victim)
                || self.carried_level(owner, AbilityId::FIRE_REMNANT) == 0
            {
                continue;
            }
            let radius = self.lv_int(owner, &EMBER_SPIRIT_FIRE_REMNANT_V.shard_charge_radius, 0);
            if radius > 0
                && (killer == Some(owner)
                    || self.pos(owner).is_some_and(|p| {
                        p.within(
                            at,
                            self.ability_reach(owner, AbilityId::FIRE_REMNANT, radius),
                        )
                    }))
            {
                self.refund_ability_charge(owner, AbilityId::FIRE_REMNANT);
            }
        }
    }

    /// Cleans up Ember Spirit runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub(crate) fn teardown_ember_spirit(&mut self, entity: Entity, full: bool) {
        self.ember_spirit.sleights.retain(|s| s.caster != entity);
        self.ember_spirit.dashes.retain(|d| d.caster != entity);
        self.ember_spirit
            .dash_landed_at
            .retain(|&(c, _)| c != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::SLEIGHT_OF_FIST_CASTER | EffectId::FIRE_REMNANT_DASH
            )
        });
        if full {
            self.ember_spirit
                .guards
                .retain(|guard| guard.caster != entity);
            self.ember_spirit
                .burns
                .retain(|burn| burn.caster != entity && burn.victim != entity);
            for index in (0..self.ember_spirit.remnants.len()).rev() {
                if self.ember_spirit.remnants[index].owner == entity {
                    self.remove_fire_remnant(index);
                }
            }
        }
    }

    /// Per-tick update for Ember Spirit: charges, Fire Remnants, Activate dashes, Sleight of Fist,
    /// Flame Guard AoE burn, and Immolation innate aura.
    #[inline(never)]
    pub(crate) fn tick_ember_spirit(&mut self) {
        self.tick_fire_remnants();
        self.tick_fire_remnant_dashes();
        self.tick_sleight_of_fist();
        self.tick_flame_guard_burn();
        self.tick_immolation();
    }

    fn tick_fire_remnants(&mut self) {
        self.ember_spirit
            .remnants
            .retain(|remnant| self.entities.contains(remnant.id));
        for remnant in &mut self.ember_spirit.remnants {
            let Some(transform) = self.transform.get_mut(remnant.id) else {
                continue;
            };
            if !remnant.arrived {
                transform.step_to(move_towards(
                    transform.pos,
                    remnant.target_pos,
                    remnant.speed_per_tick,
                ));
                remnant.arrived = transform.pos == remnant.target_pos;
            }
            remnant.pos = transform.pos;
        }
    }

    fn tick_fire_remnant_dashes(&mut self) {
        self.ember_spirit
            .dash_landed_at
            .retain(|&(_, tick)| tick == self.tick);
        let casters: Vec<Entity> = self.ember_spirit.dashes.iter().map(|d| d.caster).collect();
        for caster in casters {
            let Some(pos_idx) = self
                .ember_spirit
                .dashes
                .iter()
                .position(|d| d.caster == caster)
            else {
                continue;
            };
            if !self.alive(caster) {
                self.ember_spirit.dashes.remove(pos_idx);
                continue;
            }
            let Some(cur_pos) = self.pos(caster) else {
                self.ember_spirit.dashes.remove(pos_idx);
                continue;
            };
            let target_wp = self.ember_spirit.dashes[pos_idx].waypoints
                [self.ember_spirit.dashes[pos_idx].next_idx];
            let step = self.ember_spirit.dashes[pos_idx].speed_per_tick;
            let next_pos = move_towards(cur_pos, target_wp, step);
            if let Some(tr) = self.transform.get_mut(caster) {
                tr.step_to(next_pos);
            }
            let lvl = usize::from(self.ember_spirit.dashes[pos_idx].level).min(2);
            let data = &EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT_V;
            let radius = self.lv_int(caster, &data.radius, lvl);
            let dmg = self.lv_int(caster, &data.damage, lvl);
            // Dota 7.20+: Activate Fire Remnant deals damage along the dash path at half radius
            // (225 base) and at full radius (450 base) upon reaching each remnant, once per leg.
            let path_reach =
                self.ability_reach(caster, AbilityId::ACTIVATE_FIRE_REMNANT, radius / 2);
            let path_hits =
                self.fire_remnant_dash_path_enemies(caster, cur_pos, next_pos, path_reach);
            for victim in path_hits {
                if !self.ember_spirit.dashes[pos_idx].hit.contains(&victim) {
                    self.ember_spirit.dashes[pos_idx].hit.push(victim);
                    self.push_spell_hit(
                        Some(caster),
                        AbilityId::ACTIVATE_FIRE_REMNANT,
                        victim,
                        dmg,
                        DamageKind::Magical,
                    );
                }
            }
            if next_pos == target_wp {
                let enemies = self.enemy_area_targets(
                    caster,
                    target_wp,
                    crate::game::Radius::aoe(radius),
                    true,
                );
                for victim in enemies {
                    if !self.ember_spirit.dashes[pos_idx].hit.contains(&victim) {
                        self.ember_spirit.dashes[pos_idx].hit.push(victim);
                        self.push_spell_hit(
                            Some(caster),
                            AbilityId::ACTIVATE_FIRE_REMNANT,
                            victim,
                            dmg,
                            DamageKind::Magical,
                        );
                    }
                }
                self.ember_spirit.dashes[pos_idx].hit.clear();
                self.ember_spirit.dashes[pos_idx].next_idx += 1;
                if self.ember_spirit.dashes[pos_idx].next_idx
                    >= self.ember_spirit.dashes[pos_idx].waypoints.len()
                {
                    self.ember_spirit.dashes.remove(pos_idx);
                    self.ember_spirit.dash_landed_at.push((caster, self.tick));
                    self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == EffectId::FIRE_REMNANT_DASH
                    });
                    let landing = self.resolve_landing_for(caster, target_wp).at;
                    if let Some(tr) = self.transform.get_mut(caster) {
                        tr.step_to(landing);
                    }
                    self.ensure_stats(caster);
                }
            }
        }
    }

    fn fire_remnant_dash_path_enemies(
        &self,
        caster: Entity,
        start: Vec2,
        end: Vec2,
        reach: Fixed,
    ) -> Vec<Entity> {
        let Some(&side) = self.team.get(caster) else {
            return Vec::new();
        };
        let dx = i128::from(end.x.raw) - i128::from(start.x.raw);
        let dy = i128::from(end.y.raw) - i128::from(start.y.raw);
        let seg_sq = dx * dx + dy * dy;
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(start.x.raw) + i64::from(end.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(start.y.raw) + i64::from(end.y.raw)) / 2) as i32,
            },
        };
        let half_len = Fixed {
            raw: (dotaoss_core::isqrt64(start.distance_squared(end)) / 2 + 1) as i32,
        };
        let mut enemies = Vec::new();
        self.bodies.near(mid, reach + half_len, |body| {
            if !self.valid_area_enemy(side, body.entity, true) {
                return;
            }
            let Some(pos) = self.pos(body.entity) else {
                return;
            };
            let nearest = if seg_sq == 0 {
                start
            } else {
                let px = i128::from(pos.x.raw) - i128::from(start.x.raw);
                let py = i128::from(pos.y.raw) - i128::from(start.y.raw);
                let along = (px * dx + py * dy).clamp(0, seg_sq);
                Vec2 {
                    x: Fixed {
                        raw: (i128::from(start.x.raw) + dx * along / seg_sq) as i32,
                    },
                    y: Fixed {
                        raw: (i128::from(start.y.raw) + dy * along / seg_sq) as i32,
                    },
                }
            };
            if pos.within(nearest, reach + body.bound) {
                enemies.push(body.entity);
            }
        });
        enemies.sort_unstable();
        enemies
    }

    fn tick_sleight_of_fist(&mut self) {
        let due: Vec<Entity> = self
            .ember_spirit
            .sleights
            .iter()
            .filter(|s| self.tick >= s.next_slash_tick)
            .map(|s| s.caster)
            .collect();
        for caster in due {
            self.step_sleight_for(caster);
        }
    }

    fn tick_flame_guard_burn(&mut self) {
        let interval = EMBER_SPIRIT_FLAME_GUARD_V
            .tick_interval
            .first()
            .secs()
            .ticks();
        let period = period_of(interval);
        let mut guards = std::mem::take(&mut self.ember_spirit.guards);
        guards.retain(|guard| {
            if !self.alive(guard.caster) || !self.has_flame_guard(guard.caster) {
                return false;
            }
            let elapsed = self.tick.saturating_sub(guard.since);
            self.refresh_flame_burn(guard.caster, elapsed > 0 && beats(elapsed, period));
            true
        });
        self.ember_spirit.guards = guards;
        let mut burns = std::mem::take(&mut self.ember_spirit.burns);
        burns.retain(|burn| self.tick < burn.until && self.alive(burn.victim));
        for burn in &burns {
            let elapsed = self.tick.saturating_sub(burn.since);
            if elapsed == 0 || !beats(elapsed, period) {
                continue;
            }
            let level = usize::from(
                self.carried_level(burn.caster, AbilityId::FLAME_GUARD)
                    .saturating_sub(1),
            );
            let dps = self.lv_int(
                burn.caster,
                &EMBER_SPIRIT_FLAME_GUARD_V.damage_per_second,
                level,
            );
            self.push_spirit_burn(
                burn.caster,
                burn.victim,
                AbilityId::FLAME_GUARD,
                dps,
                interval,
            );
        }
        self.ember_spirit.burns = burns;
    }

    fn has_flame_guard(&self, caster: Entity) -> bool {
        self.modifiers.get(caster).is_some_and(|mods| {
            mods.active()
                .any(|held| held.kind.effect_id() == EffectId::FLAME_GUARD)
        })
    }

    /// Keeps Flame Guard's burn on whoever stands in it, and lays it on newcomers as the aura
    /// `takes_hold`.
    fn refresh_flame_burn(&mut self, caster: Entity, takes_hold: bool) {
        let Some(origin) = self.pos(caster).filter(|_| !self.is_out_of_world(caster)) else {
            return;
        };
        let data = &EMBER_SPIRIT_FLAME_GUARD_V;
        let radius = self.lv_int(caster, &data.radius, 0);
        let until = self.tick + self.lv_ticks(caster, &data.linger_duration, 0);
        for victim in
            self.enemy_area_targets(caster, origin, crate::game::Radius::aoe(radius), true)
        {
            if let Some(burn) = self
                .ember_spirit
                .burns
                .iter_mut()
                .find(|burn| burn.caster == caster && burn.victim == victim)
            {
                burn.until = until;
            } else if takes_hold {
                self.ember_spirit.burns.push(FlameBurn {
                    caster,
                    victim,
                    since: self.tick,
                    until,
                });
            }
        }
    }

    fn push_spirit_burn(
        &mut self,
        caster: Entity,
        victim: Entity,
        ability: AbilityId,
        dps: i32,
        interval: u32,
    ) {
        let damage = dotaoss_core::Damage::whole(dps)
            .ratio(i64::from(interval), i64::from(rules::TICKS_PER_SECOND));
        self.push_damage(
            Some(caster),
            victim,
            damage,
            DamageKind::Magical,
            Some(Inflictor::Ability(ability)),
        );
    }

    fn tick_immolation(&mut self) {
        let interval = EMBER_SPIRIT_IMMOLATION_V
            .tick_interval
            .first()
            .secs()
            .ticks();
        if !beats(self.tick, period_of(interval)) {
            return;
        }
        let mut bearers: Vec<Entity> = self
            .kit_carrying_heroes()
            .into_iter()
            .filter(|&unit| {
                self.alive(unit)
                    && !self.is_out_of_world(unit)
                    && self.passive_active(unit, AbilityId::IMMOLATION)
                    && self.is_non_illusion_hero(unit)
                    && self.has_ability_or_innate(unit, AbilityId::IMMOLATION)
            })
            .collect();
        for remnant in &self.ember_spirit.remnants {
            if remnant.arrived && self.has_shard(remnant.owner) && !bearers.contains(&remnant.owner)
            {
                bearers.push(remnant.owner);
            }
        }
        for caster in bearers {
            self.burn_immolation(caster, interval);
        }
    }

    fn burn_immolation(&mut self, caster: Entity, interval: u32) {
        let data = &EMBER_SPIRIT_IMMOLATION_V;
        let radius = self.lv_int(caster, &data.radius, 0);
        let damage = self.lv_int(caster, &data.damage, 0);
        let caster_origin = self.pos(caster).filter(|_| {
            self.alive(caster)
                && !self.is_out_of_world(caster)
                && self.passive_active(caster, AbilityId::IMMOLATION)
                && self.has_ability_or_innate(caster, AbilityId::IMMOLATION)
        });
        let remnant_origins = self
            .ember_spirit
            .remnants
            .iter()
            .filter(|r| r.owner == caster && r.arrived && self.has_shard(caster))
            .map(|r| r.pos);
        let mut victims = self.area_scratch.take();
        for origin in caster_origin.into_iter().chain(remnant_origins) {
            if let Some(query) =
                self.enemy_area_query(caster, origin, crate::game::Radius::aoe(radius), true)
            {
                self.for_each_in_area(query, |entity| victims.push_unique(entity));
            }
        }
        victims.sort_unstable();
        for victim in victims {
            self.push_spirit_burn(caster, victim, AbilityId::IMMOLATION, damage, interval);
        }
    }
}
