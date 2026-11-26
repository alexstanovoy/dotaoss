//! Ember Spirit's abilities: Immolation (innate), Searing Chains, Sleight of Fist,
//! Flame Guard, Fire Remnant, and Activate Fire Remnant.

use bota_core::heroes::ember_spirit::data::{
    EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT, EMBER_SPIRIT_FIRE_REMNANT, EMBER_SPIRIT_FLAME_GUARD,
    EMBER_SPIRIT_IMMOLATION, EMBER_SPIRIT_SEARING_CHAINS, EMBER_SPIRIT_SLEIGHT_OF_FIST,
};
use bota_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, clamp_to_map,
    move_towards, per_tick, point_along, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Entity, Hit, InstantAttackSpec, Modifier, Purpose, RemovalReason, World,
};

/// Global bounded cap on active Fire Remnants.
pub const MAX_FIRE_REMNANTS: usize = 32;
/// Per-hero bounded cap on concurrent Fire Remnants.
pub const MAX_FIRE_REMNANTS_PER_HERO: usize = 10;

/// An active Fire Remnant rushing to or standing at `target_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireRemnant {
    pub id: Entity,
    pub owner: Entity,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub arrived: bool,
    pub ticks_left: u16,
}

state_hash!(FireRemnant {
    id,
    owner,
    pos,
    target_pos,
    speed_per_tick,
    arrived,
    ticks_left
});

/// Active Sleight of Fist slash sequence for one caster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SleightOfFistState {
    pub caster: Entity,
    pub start_pos: Vec2,
    pub level: u8,
    pub targets: Vec<Entity>,
    pub next_index: usize,
    pub next_slash_tick: u32,
}

state_hash!(SleightOfFistState {
    caster,
    start_pos,
    level,
    targets,
    next_index,
    next_slash_tick
});

/// Active Activate Fire Remnant dash visiting remnants in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FireRemnantDash {
    pub caster: Entity,
    pub level: u8,
    pub waypoints: Vec<Vec2>,
    pub next_idx: usize,
    pub speed_per_tick: Fixed,
}

state_hash!(FireRemnantDash {
    caster,
    level,
    waypoints,
    next_idx,
    speed_per_tick
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FlameBurn {
    caster: Entity,
    victim: Entity,
    until: u32,
}

state_hash!(FlameBurn {
    caster,
    victim,
    until
});

/// Match-scoped Ember Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmberSpiritState {
    pub remnants: Vec<FireRemnant>,
    pub sleights: Vec<SleightOfFistState>,
    pub dashes: Vec<FireRemnantDash>,
    guards: Vec<Entity>,
    burns: Vec<FlameBurn>,
}

impl StateHash for EmberSpiritState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.remnants.is_empty()
            && self.sleights.is_empty()
            && self.dashes.is_empty()
            && self.guards.is_empty()
            && self.burns.is_empty()
        {
            return;
        }
        fnv.u8(0x2e);
        self.remnants.state_hash(fnv);
        self.sleights.state_hash(fnv);
        self.dashes.state_hash(fnv);
        self.guards.state_hash(fnv);
        self.burns.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for EmberSpiritState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            remnants: vec![FireRemnant {
                id: crate::engine::Specimen::high(),
                owner: crate::engine::Specimen::low(),
                pos: Vec2::from_ints(100, 200),
                target_pos: Vec2::from_ints(400, 200),
                speed_per_tick: Fixed::from_int(25),
                arrived: false,
                ticks_left: 900,
            }],
            sleights: vec![SleightOfFistState {
                caster: crate::engine::Specimen::low(),
                start_pos: Vec2::ZERO,
                level: 3,
                targets: vec![crate::engine::Specimen::high()],
                next_index: 0,
                next_slash_tick: 18,
            }],
            dashes: vec![FireRemnantDash {
                caster: crate::engine::Specimen::low(),
                level: 2,
                waypoints: vec![Vec2::from_ints(400, 200)],
                next_idx: 0,
                speed_per_tick: Fixed::from_int(43),
            }],
            guards: vec![crate::engine::Specimen::low()],
            burns: vec![FlameBurn {
                caster: crate::engine::Specimen::low(),
                victim: crate::engine::Specimen::high(),
                until: 30,
            }],
        }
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
        let data = &EMBER_SPIRIT_SEARING_CHAINS;
        let radius = self.ab_int(caster, data, "radius", idx);
        let max_units = self.ab_int(caster, data, "unit_count", idx).max(1) as usize;
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let dps = self.ab_int(caster, data, "damage_per_second", idx);
        let interval = self.ab_ticks(caster, data, "tick_interval", idx).max(1);
        let beat_dmg = (dps * interval as i32) / rules::TICKS_PER_SECOND as i32;

        let mut candidates = self.enemies_in_radius(caster, origin, radius, true);
        candidates.retain(|&unit| {
            !self.is_debuff_immune(unit) && !self.stats.get(unit).is_some_and(|stats| stats.hides)
        });
        // Deterministic Fisher-Yates partial shuffle using world.rng.
        let count = candidates.len().min(max_units);
        for i in 0..count {
            let rem = candidates.len() - i;
            let pick = i + (self.rng.global(Purpose::HitOrder).below(rem as u32) as usize);
            candidates.swap(i, pick);
        }
        for &victim in &candidates[..count] {
            let mod_kind = ModifierKind::Periodic {
                effect: EffectId::SEARING_CHAINS,
                dispel: CoreDispel::Basic,
                interval_ticks: interval as u16,
                amount: beat_dmg,
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: StatDelta::ZERO,
                flags: ModFlags::ROOTED,
            };
            self.put_modifier(
                victim,
                Modifier::new(
                    mod_kind,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SEARING_CHAINS)),
                    Some(dur),
                ),
            );
            self.refresh_stats_of(victim);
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
        let data = &EMBER_SPIRIT_SLEIGHT_OF_FIST;
        let max_charges = self.ab_int(caster, data, "AbilityCharges", idx);
        let adjust = if max_charges > 0 {
            self.consume_ability_charge(caster, AbilityId::SLEIGHT_OF_FIST)?
        } else {
            CooldownAdjust::None
        };

        let radius = self.ab_int(caster, data, "radius", idx);
        let targets = self.enemies_in_radius(caster, aim, radius, true);
        if targets.is_empty() {
            return Some(adjust);
        }

        let interval = self.ab_ticks(caster, data, "attack_interval", idx).max(1);
        let total_dur = (targets.len() as u32) * interval + 10;
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::SLEIGHT_OF_FIST_CASTER,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::SLEIGHT_OF_FIST)),
                Some(total_dur),
            ),
        );
        self.refresh_stats_of(caster);

        // Replace any existing sleight for this caster (should not normally overlap).
        self.ember_spirit.sleights.retain(|s| s.caster != caster);
        self.ember_spirit.sleights.push(SleightOfFistState {
            caster,
            start_pos,
            level: idx as u8,
            targets,
            next_index: 0,
            next_slash_tick: self.tick,
        });
        // Execute the first slash immediately on the cast tick.
        self.step_sleight_for(caster);
        Some(adjust)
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
        let data = &EMBER_SPIRIT_SLEIGHT_OF_FIST;
        let lvl = usize::from(self.ember_spirit.sleights[pos_idx].level).min(3);
        let interval = self.ab_ticks(caster, data, "attack_interval", lvl).max(1);
        let effectiveness = self.ab_int(caster, data, "attack_effectiveness", lvl);
        let bonus_hero = self.ab_int(caster, data, "bonus_hero_damage", lvl);

        let sleight = &self.ember_spirit.sleights[pos_idx];
        let target = sleight
            .targets
            .iter()
            .copied()
            .enumerate()
            .skip(sleight.next_index)
            .find(|&(_, victim)| self.alive(victim) && !self.is_out_of_world(victim));
        if let Some((index, victim)) = target {
            self.ember_spirit.sleights[pos_idx].next_index = index + 1;
            if let (Some(vpos), Some(tr)) = (self.pos(victim), self.transform.get_mut(caster)) {
                // Retain an attack direction when the primary hit lands, including for cleave.
                tr.pos = if tr.pos == vpos {
                    bota_core::point_ahead(
                        vpos,
                        bota_proto::Angle {
                            brads: tr.facing.brads.wrapping_add(32768),
                        },
                        Fixed::ONE,
                    )
                } else {
                    point_along(vpos, tr.pos, Fixed::ONE)
                };
            }
            let bonus = if self.kind.get(victim) == Some(&UnitKind::Hero) {
                bonus_hero
            } else {
                0
            };
            self.perform_instant_attack(InstantAttackSpec {
                roll_damage: true,
                attack_ability: Some(AbilityId::SLEIGHT_OF_FIST),
                item_potency: Some(bota_core::ItemPotency::from_percent(effectiveness as u8)),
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
            if let Some(tr) = self.transform.get_mut(caster) {
                tr.pos = landing;
            }
        }
        self.refresh_stats_of(caster);
    }

    /// E — Flame Guard: grants a Magical damage barrier and deals AoE Magical DoT around Ember
    /// Spirit while the barrier holds.
    pub(crate) fn cast_flame_guard(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(3);
        let data = &EMBER_SPIRIT_FLAME_GUARD;
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let absorb = self.ab_int(caster, data, "absorb_amount", idx).max(1);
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
        if !self.ember_spirit.guards.contains(&caster) {
            self.ember_spirit.guards.push(caster);
        }
        self.refresh_stats_of(caster);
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
        let data = &EMBER_SPIRIT_FIRE_REMNANT;
        let caster_ms = self
            .stats
            .get(caster)
            .map_or(295, |s| s.move_speed.to_int().max(100));
        let speed_mult = self.ab_int(caster, data, "speed_multiplier", idx).max(100);
        let scepter_mult = self
            .ab_int(caster, data, "scepter_speed_multiplier", idx)
            .max(1);
        let speed = caster_ms * speed_mult * scepter_mult / 100;
        let dur = self
            .ab_ticks(caster, data, "duration", idx)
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
            self.remove_fire_remnant(0);
        }
        let id = self.spawn();
        self.ember_spirit.remnants.push(FireRemnant {
            id,
            owner: caster,
            pos: origin,
            target_pos,
            speed_per_tick: per_tick(Fixed::from_int(speed)),
            arrived: origin == target_pos,
            ticks_left: dur,
        });
    }

    fn remove_fire_remnant(&mut self, index: usize) -> FireRemnant {
        let remnant = self.ember_spirit.remnants.remove(index);
        self.entities.free(remnant.id);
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
            .ab_int(caster, &EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT, "speed", idx)
            .max(1300);
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::FIRE_REMNANT_DASH,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ACTIVATE_FIRE_REMNANT)),
                Some(600),
            ),
        );
        self.refresh_stats_of(caster);
        self.ember_spirit.dashes.retain(|d| d.caster != caster);
        self.ember_spirit.dashes.push(FireRemnantDash {
            caster,
            level: idx as u8,
            waypoints,
            next_idx: 0,
            speed_per_tick: per_tick(Fixed::from_int(speed)),
        });
    }

    /// Aghanim's Shard: restores 1 Fire Remnant charge when an enemy hero dies near Ember Spirit
    /// (or is killed by Ember Spirit).
    pub(crate) fn on_death_ember_spirit(&mut self, victim: Entity, killer: Option<Entity>) {
        if !self.is_real_hero(victim) {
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
        let mut owners: Vec<_> = self.seats.iter().filter_map(|seat| seat.unit).collect();
        if let Some(killer) = killer.filter(|killer| !owners.contains(killer)) {
            owners.push(killer);
        }
        for owner in owners {
            if !self.is_real_hero(owner)
                || !self.alive(owner)
                || !self.foes(owner, victim)
                || self.carried_level(owner, AbilityId::FIRE_REMNANT) == 0
            {
                continue;
            }
            let radius = self.ab_int(owner, &EMBER_SPIRIT_FIRE_REMNANT, "shard_charge_radius", 0);
            if radius > 0
                && (killer == Some(owner)
                    || self
                        .pos(owner)
                        .is_some_and(|p| p.within(at, self.widened_of(owner, radius))))
            {
                self.refund_ability_charge(owner, AbilityId::FIRE_REMNANT);
            }
        }
    }

    /// Cleans up Ember Spirit runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_ember_spirit(&mut self, entity: Entity, full: bool) {
        self.ember_spirit.sleights.retain(|s| s.caster != entity);
        self.ember_spirit.dashes.retain(|d| d.caster != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::SLEIGHT_OF_FIST_CASTER | EffectId::FIRE_REMNANT_DASH
            )
        });
        if full {
            self.ember_spirit.guards.retain(|&caster| caster != entity);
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
    pub(crate) fn tick_ember_spirit(&mut self) {
        self.tick_fire_remnants();
        self.tick_fire_remnant_dashes();
        self.tick_sleight_of_fist();
        self.tick_flame_guard_burn();
        self.tick_immolation();
    }

    fn tick_fire_remnants(&mut self) {
        let mut idx = 0;
        while idx < self.ember_spirit.remnants.len() {
            let owner = self.ember_spirit.remnants[idx].owner;
            if !self.entities.contains(owner) || self.ember_spirit.remnants[idx].ticks_left == 0 {
                self.remove_fire_remnant(idx);
                continue;
            }
            let r = &mut self.ember_spirit.remnants[idx];
            if !r.arrived {
                r.pos = move_towards(r.pos, r.target_pos, r.speed_per_tick);
                if r.pos == r.target_pos {
                    r.arrived = true;
                }
            }
            r.ticks_left -= 1;
            idx += 1;
        }
    }

    fn tick_fire_remnant_dashes(&mut self) {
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
                tr.pos = next_pos;
            }
            if next_pos == target_wp {
                let lvl = usize::from(self.ember_spirit.dashes[pos_idx].level).min(2);
                let data = &EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT;
                let radius = self.ab_int(caster, data, "radius", lvl);
                let dmg = self.ab_int(caster, data, "damage", lvl);
                let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
                let enemies = self.enemies_in_radius(caster, target_wp, radius, true);
                for victim in enemies {
                    self.hits.push_back(Hit::spell(
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::ACTIVATE_FIRE_REMNANT)),
                        victim,
                        dmg,
                        DamageKind::Magical,
                        amp,
                    ));
                }
                self.ember_spirit.dashes[pos_idx].next_idx += 1;
                if self.ember_spirit.dashes[pos_idx].next_idx
                    >= self.ember_spirit.dashes[pos_idx].waypoints.len()
                {
                    self.ember_spirit.dashes.remove(pos_idx);
                    self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == EffectId::FIRE_REMNANT_DASH
                    });
                    let landing = self.resolve_landing_for(caster, target_wp).at;
                    if let Some(tr) = self.transform.get_mut(caster) {
                        tr.pos = landing;
                    }
                    self.refresh_stats_of(caster);
                }
            }
        }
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
        let interval = EMBER_SPIRIT_FLAME_GUARD
            .value("tick_interval")
            .first()
            .secs()
            .ticks();
        let mut guards = std::mem::take(&mut self.ember_spirit.guards);
        guards.retain(|&caster| {
            if !self.alive(caster) || !self.has_flame_guard(caster) {
                return false;
            }
            self.refresh_flame_burn(caster);
            true
        });
        self.ember_spirit.guards = guards;
        let mut burns = std::mem::take(&mut self.ember_spirit.burns);
        burns.retain(|burn| self.tick < burn.until && self.alive(burn.victim));
        if self.tick.is_multiple_of(interval) {
            for burn in &burns {
                let level = usize::from(
                    self.carried_level(burn.caster, AbilityId::FLAME_GUARD)
                        .saturating_sub(1),
                );
                let dps = self.ab_int(
                    burn.caster,
                    &EMBER_SPIRIT_FLAME_GUARD,
                    "damage_per_second",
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
        }
        self.ember_spirit.burns = burns;
    }

    fn has_flame_guard(&self, caster: Entity) -> bool {
        self.modifiers.get(caster).is_some_and(|mods| {
            mods.active()
                .any(|held| held.kind.effect_id() == EffectId::FLAME_GUARD)
        })
    }

    fn refresh_flame_burn(&mut self, caster: Entity) {
        let Some(origin) = self.pos(caster).filter(|_| !self.is_out_of_world(caster)) else {
            return;
        };
        let data = &EMBER_SPIRIT_FLAME_GUARD;
        let radius = self.ab_int(caster, data, "radius", 0);
        let until = self.tick + self.ab_ticks(caster, data, "linger_duration", 0);
        for victim in self.enemies_in_radius(caster, origin, radius, true) {
            if let Some(burn) = self
                .ember_spirit
                .burns
                .iter_mut()
                .find(|burn| burn.caster == caster && burn.victim == victim)
            {
                burn.until = until;
            } else {
                self.ember_spirit.burns.push(FlameBurn {
                    caster,
                    victim,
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
        let second = rules::TICKS_PER_SECOND as i32;
        let damage = (dps * interval as i32 + second / 2) / second;
        self.push_spell_hit(
            Some(caster),
            ability,
            victim,
            damage,
            DamageKind::Magical,
            self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
        );
    }

    fn tick_immolation(&mut self) {
        let interval = EMBER_SPIRIT_IMMOLATION
            .value("tick_interval")
            .first()
            .secs()
            .ticks();
        if !self.tick.is_multiple_of(interval) {
            return;
        }
        let mut bearers: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter(|&unit| {
                self.alive(unit)
                    && !self.is_out_of_world(unit)
                    && !self.broken(unit)
                    && self.is_real_hero(unit)
                    && self.has_ability_or_innate(unit, AbilityId::IMMOLATION)
            })
            .collect();
        for remnant in &self.ember_spirit.remnants {
            if self.has_shard(remnant.owner) && !bearers.contains(&remnant.owner) {
                bearers.push(remnant.owner);
            }
        }
        for caster in bearers {
            self.burn_immolation(caster, interval);
        }
    }

    fn burn_immolation(&mut self, caster: Entity, interval: u32) {
        let data = &EMBER_SPIRIT_IMMOLATION;
        let radius = self.ab_int(caster, data, "radius", 0);
        let damage = self.ab_int(caster, data, "damage", 0);
        let caster_origin = self.pos(caster).filter(|_| {
            self.alive(caster)
                && !self.is_out_of_world(caster)
                && !self.broken(caster)
                && self.has_ability_or_innate(caster, AbilityId::IMMOLATION)
        });
        let remnant_origins = self
            .ember_spirit
            .remnants
            .iter()
            .filter(|r| r.owner == caster && self.has_shard(caster))
            .map(|r| r.pos);
        let mut victims: Vec<_> = caster_origin
            .into_iter()
            .chain(remnant_origins)
            .flat_map(|origin| self.enemies_in_radius(caster, origin, radius, true))
            .collect();
        victims.sort_by_key(|e| e.index().0);
        victims.dedup();
        for victim in victims {
            self.push_spirit_burn(caster, victim, AbilityId::IMMOLATION, damage, interval);
        }
    }
}
