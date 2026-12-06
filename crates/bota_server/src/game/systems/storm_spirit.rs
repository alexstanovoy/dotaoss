//! Storm Spirit (`npc_dota_hero_storm_spirit`) abilities: Static Remnant, Electric Vortex,
//! Overload (plus Aghanim's Shard Electric Rave), Ball Lightning, and Galvanized (innate).

use bota_core::heroes::storm_spirit::data::STORM_SPIRIT_STATIC_REMNANT;
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64, move_towards,
    rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{Modifier, RemovalReason, UnitOrder, World};
use bota_core::heroes::storm_spirit::data::{
    STORM_SPIRIT_BALL_LIGHTNING_V, STORM_SPIRIT_ELECTRIC_VORTEX_V, STORM_SPIRIT_GALVANIZED_V,
    STORM_SPIRIT_OVERLOAD_V, STORM_SPIRIT_STATIC_REMNANT_V,
};

const MAX_STATIC_REMNANTS_PER_OWNER: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StaticRemnant {
    pub owner: Entity,
    pub pos: Vec2,
    pub destination: Vec2,
    pub speed_per_tick: Fixed,
    pub arm_ticks_left: u16,
    pub ticks_left: u16,
    pub trigger_radius: i32,
    pub damage_radius: i32,
    pub damage: i32,
    pub amp_bp: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BallLightningZip {
    pub caster: Entity,
    pub target: Vec2,
    pub level: u8,
    pub speed_per_tick: i32,
    pub aoe: i32,
    pub distance_traveled: i32,
    pub next_remnant_dist: i32,
    pub auto_remnant_interval: i32,
    pub mana_per_100_base: i32,
    pub mana_per_100_pct_milli: i32,
    pub damage_per_100: i32,
    pub mana_dist_accum: i32,
    pub hit_targets: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ElectricVortexPull {
    pub caster: Entity,
    pub target: Entity,
    pub anchor: Vec2,
    pub step_per_tick: i32,
    pub remaining_dist: i32,
    pub moved: bool,
    pub tether_range: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GalvanizedRecord {
    pub unit: Entity,
    pub permanent: u16,
    pub temp: u16,
}

/// Active Storm Spirit runtime state. Empty by default (contributes zero bytes to `StateHash`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct StormSpiritState {
    pub remnants: Vec<StaticRemnant>,
    pub zips: Vec<BallLightningZip>,
    pub pulls: Vec<ElectricVortexPull>,
    pub galvanized: Vec<GalvanizedRecord>,
}

impl StormSpiritState {
    pub fn is_idle(&self) -> bool {
        let Self {
            remnants,
            zips,
            pulls,
            galvanized,
        } = self;
        remnants.is_empty() && zips.is_empty() && pulls.is_empty() && galvanized.is_empty()
    }
}

impl StateHash for StormSpiritState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.remnants.is_empty() {
            fnv.u8(0x96);
            self.remnants.state_hash(fnv);
        }
        if !self.zips.is_empty() {
            fnv.u8(0x97);
            self.zips.state_hash(fnv);
        }
        if !self.pulls.is_empty() {
            fnv.u8(0x98);
            self.pulls.state_hash(fnv);
        }
        if !self.galvanized.is_empty() {
            fnv.u8(0x99);
            self.galvanized.state_hash(fnv);
        }
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

impl World {
    pub(crate) fn is_ball_lightning_active(&self, unit: Entity) -> bool {
        self.storm_spirit.zips.iter().any(|z| z.caster == unit)
    }

    /// Initial mana cost of Ball Lightning: `ball_lightning_initial_mana_base +
    /// ball_lightning_initial_mana_percentage% * max_mana`.
    pub(crate) fn ball_lightning_initial_mana(&self, caster: Entity, level: usize) -> i32 {
        let data = &STORM_SPIRIT_BALL_LIGHTNING_V;
        let base = self.lv_int(caster, &data.ball_lightning_initial_mana_base, level);
        let pct_milli = self
            .lv(caster, &data.ball_lightning_initial_mana_percentage, level)
            .0;
        let max_mana = self.stats.get(caster).map_or(0, |s| s.max_mana.to_int());
        let pct_cost = (i64::from(max_mana) * i64::from(pct_milli) / 100_000) as i32;
        base + pct_cost
    }

    /// Q — Static Remnant: spawns an explosive remnant that walks to the selected point.
    pub(crate) fn cast_static_remnant(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(pos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let destination = match target {
            Target::Pos(point) => {
                let range = self.reach_of(caster, STORM_SPIRIT_STATIC_REMNANT.cast_range[0]);
                move_towards(pos, clamp_to_map(point), rules::units(range))
            }
            Target::None => pos,
            _ => return false,
        };
        self.spawn_static_remnant(caster, pos, destination, level);
        true
    }

    fn spawn_static_remnant(&mut self, caster: Entity, pos: Vec2, destination: Vec2, level: usize) {
        let idx = level.min(3);
        let data = &STORM_SPIRIT_STATIC_REMNANT_V;
        let speed_per_tick = Fixed::from_ratio(
            self.lv_int(caster, &data.static_remnant_travel_speed, idx),
            rules::TICKS_PER_SECOND as i32,
        );
        let trigger_radius = self.lv_int(caster, &data.static_remnant_radius, idx);
        let damage_radius = self.lv_int(caster, &data.static_remnant_damage_radius, idx);
        let arm_ticks = self
            .lv_ticks(caster, &data.static_remnant_delay, idx)
            .min(u32::from(u16::MAX)) as u16;
        let dur_ticks = self
            .lv_ticks(caster, &data.ability_duration, idx)
            .max(1)
            .min(u32::from(u16::MAX)) as u16;
        let damage = self.lv_int(caster, &data.static_remnant_damage, idx);
        let amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        // Enforce bounded per-owner cap by evicting the oldest remnant.
        let owned = self
            .storm_spirit
            .remnants
            .iter()
            .filter(|r| r.owner == caster)
            .count();
        if owned >= MAX_STATIC_REMNANTS_PER_OWNER
            && let Some(old_idx) = self
                .storm_spirit
                .remnants
                .iter()
                .position(|r| r.owner == caster)
        {
            self.storm_spirit.remnants.remove(old_idx);
        }

        if let Some(&side) = self.team.get(caster) {
            let vis_r = self.static_remnant_vision_radius(caster);
            self.add_fow_viewer(side, pos, vis_r, 2);
        }
        self.storm_spirit.remnants.push(StaticRemnant {
            owner: caster,
            pos,
            destination,
            speed_per_tick,
            arm_ticks_left: arm_ticks,
            ticks_left: dur_ticks,
            trigger_radius,
            damage_radius,
            damage,
            amp_bp,
        });
    }

    fn explode_static_remnant(&mut self, r: StaticRemnant) {
        let enemies = self.enemy_area_targets(
            r.owner,
            r.pos,
            crate::game::Radius::aoe(r.damage_radius),
            true,
        );
        for enemy in enemies {
            if self.structure(enemy) || self.kind.get(enemy) == Some(&UnitKind::Ward) {
                continue;
            }
            self.push_spell_hit(
                Some(r.owner),
                AbilityId::STATIC_REMNANT,
                enemy,
                r.damage,
                DamageKind::Magical,
                r.amp_bp,
            );
        }
    }

    /// W — Electric Vortex: stuns and pulls target enemy (or all nearby enemies with Scepter).
    pub(crate) fn cast_electric_vortex(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(origin) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let idx = level.min(3);
        let data = &STORM_SPIRIT_ELECTRIC_VORTEX_V;
        let scepter_r = self.lv_int(caster, &data.radius_scepter, idx);
        let pull_dist = self.lv_int(caster, &data.electric_vortex_pull_distance, idx);
        let tether_r = self.lv_int(caster, &data.electric_vortex_pull_tether_range, idx);
        let base_dur = self.lv_ticks(caster, &data.ability_duration, idx).max(1);

        let victims = if scepter_r > 0 {
            let mut victims =
                self.enemy_area_targets(caster, origin, crate::game::Radius::aoe(scepter_r), true);
            victims.retain(|&e| !self.structure(e) && self.kind.get(e) != Some(&UnitKind::Ward));
            victims
        } else {
            let Some(uc) =
                self.validate_unit_cast(caster, AbilityId::ELECTRIC_VORTEX, target, None, false)
            else {
                return false;
            };
            self.area_targets_from([uc.target])
        };

        for victim in victims {
            let vortex_kind =
                ModifierKind::state(EffectId::ELECTRIC_VORTEX_PULL, ModFlags::STUNNED);
            if self.kind.get(victim) == Some(&UnitKind::Courier) {
                continue;
            }
            self.apply_ability_stat_mod(
                victim,
                vortex_kind,
                Some(caster),
                AbilityId::ELECTRIC_VORTEX,
                Some(base_dur),
            );
            self.storm_spirit.pulls.retain(|p| p.target != victim);
            let duration = self
                .modifiers
                .get(victim)
                .and_then(|mods| mods.active().find(|held| held.kind == vortex_kind))
                .and_then(|held| held.ticks_left)
                .unwrap_or(base_dur);
            let step = (pull_dist.max(1) as u32).div_ceil(duration.max(1)) as i32;
            self.storm_spirit.pulls.push(ElectricVortexPull {
                caster,
                target: victim,
                anchor: origin,
                step_per_tick: step,
                remaining_dist: pull_dist,
                moved: false,
                tether_range: tether_r,
            });
        }
        true
    }

    /// E — Overload (Aghanim's Shard Electric Rave activation): grants Overload charges and
    /// bonus attack speed to the caster and nearby allied heroes.
    pub(crate) fn cast_overload_shard(&mut self, caster: Entity, level: usize) -> bool {
        if !self.has_shard(caster) || !self.alive(caster) {
            return false;
        }
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let idx = level.min(3);
        let data = &STORM_SPIRIT_OVERLOAD_V;
        let radius = self.lv_int(caster, &data.shard_activation_radius, idx);
        let charges = self
            .lv_int(caster, &data.shard_activation_charges, idx)
            .clamp(1, i32::from(u16::MAX)) as u16;
        let dur = self.lv_ticks(caster, &data.shard_activation_duration, idx);
        let bonus_as = self
            .lv_int(caster, &data.shard_attack_speed_bonus, idx)
            .clamp(0, i32::from(i16::MAX)) as i16;

        let allies = self.allies_in_radius(caster, origin, radius, true);
        for ally in allies {
            if !self.is_non_illusion_hero(ally) {
                continue;
            }
            let m = Modifier::new(
                ModifierKind::Stacks {
                    effect: EffectId::ELECTRIC_RAVE,
                    dispel: CoreDispel::Basic,
                    stacks: charges,
                    max_stacks: charges,
                    per_stack: StatDelta::ZERO,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::OVERLOAD)),
                Some(dur),
            );
            // Store bonus AS in cached_radius so stats.rs can apply flat +40 AS regardless of stack count.
            let m = m.with_cached_radius(Some(i32::from(bonus_as)));
            self.put_stat_modifier(ally, m);
        }
        true
    }

    /// Passive hook called after any non-toggle ability cast: grants an Overload charge if the
    /// caster owns Overload (and is not broken/illusion).
    pub(crate) fn on_ability_cast_overload(&mut self, caster: Entity, ability: AbilityId) {
        if ability == AbilityId::OVERLOAD
            || self.wears_illusion(caster)
            || self.is_passive_broken(caster, AbilityId::OVERLOAD)
            || self.carried_level(caster, AbilityId::OVERLOAD) == 0
        {
            return;
        }
        self.apply_ability_mod(
            caster,
            ModifierKind::state(EffectId::OVERLOAD, ModFlags::NONE),
            Some(caster),
            AbilityId::OVERLOAD,
            None,
        );
    }

    /// Attack-landed hook for Overload and Shard Electric Rave charges.
    pub(crate) fn on_attack_landed_overload(
        &mut self,
        attacker: Entity,
        target: Entity,
        dealt: bota_core::Damage,
    ) {
        if self.wears_illusion(attacker)
            || self.structure(target)
            || self.kind.get(target) == Some(&UnitKind::Ward)
        {
            return;
        }
        let Some(hit_pos) = self.pos(target) else {
            return;
        };

        let Some(owner) = self.spend_overload_charge(attacker) else {
            return;
        };
        let lvl = usize::from(self.carried_level(owner, AbilityId::OVERLOAD).clamp(1, 4) - 1);
        self.trigger_overload_splash(attacker, owner, hit_pos, lvl);

        // L25R talent (`overload_bounces = 2`, `overload_damage_pct = 50`): bounce Overload attack.
        let bounces = self.lv_int(owner, &STORM_SPIRIT_OVERLOAD_V.overload_bounces, lvl);
        let bounce_pct = self.lv_int(owner, &STORM_SPIRIT_OVERLOAD_V.overload_damage_pct, lvl);
        if bounces > 0 && bounce_pct > 0 && owner == attacker {
            let bounce_range = self
                .stats
                .get(attacker)
                .map_or(480, |s| s.attack_range.to_int())
                + 200;
            let mut candidates: Vec<(i64, Entity)> = self
                .enemy_area_targets(
                    attacker,
                    hit_pos,
                    crate::game::Radius::aoe(bounce_range),
                    true,
                )
                .into_iter()
                .filter(|&e| {
                    e != target
                        && !self.structure(e)
                        && self.kind.get(e) != Some(&UnitKind::Ward)
                        && self.can_see_of(attacker, e)
                })
                .filter_map(|e| Some((self.pos(e)?.distance_squared(hit_pos), e)))
                .collect();
            candidates.sort_by_key(|&(d2, e)| (d2, e.index().0));
            let bounce_phys = dealt.percent(bounce_pct).health();
            for (_, secondary) in candidates.into_iter().take(bounces as usize) {
                if bounce_phys > Fixed::ZERO {
                    self.hits.push_back(crate::game::Hit::spell_fixed(
                        Some(attacker),
                        Some(bota_proto::Inflictor::Ability(AbilityId::OVERLOAD)),
                        secondary,
                        bounce_phys,
                        DamageKind::Physical,
                        rules::NOMINAL_BP,
                    ));
                }
                if let Some(sec_pos) = self.pos(secondary) {
                    self.trigger_overload_splash(attacker, owner, sec_pos, lvl);
                }
            }
        }
    }

    fn spend_overload_charge(&mut self, attacker: Entity) -> Option<Entity> {
        // Check own Overload charge first, then Shard Electric Rave stacks.
        let mut proc_source: Option<Entity> = None;
        let has_own = self
            .modifiers
            .get(attacker)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == EffectId::OVERLOAD));
        if has_own {
            self.remove_modifiers_where(attacker, RemovalReason::Replaced, |m| {
                m.kind.effect_id() == EffectId::OVERLOAD
            });
            proc_source = Some(attacker);
        } else if let Some(mods) = self.modifiers.get_mut(attacker)
            && let Some(h) = mods
                .0
                .iter_mut()
                .find(|h| h.kind.effect_id() == EffectId::ELECTRIC_RAVE)
            && let ModifierKind::Stacks { ref mut stacks, .. } = h.kind
            && *stacks > 0
        {
            proc_source = h.source.or(Some(attacker));
            *stacks -= 1;
            if *stacks == 0 {
                self.remove_stat_modifiers_where(attacker, RemovalReason::Replaced, |m| {
                    m.kind.effect_id() == EffectId::ELECTRIC_RAVE
                });
            }
        }
        proc_source
    }

    fn trigger_overload_splash(
        &mut self,
        attacker: Entity,
        owner: Entity,
        center: Vec2,
        lvl: usize,
    ) {
        let data = &STORM_SPIRIT_OVERLOAD_V;
        let aoe = self.lv_int(owner, &data.overload_aoe, lvl);
        let dmg = self.lv_int(owner, &data.overload_damage, lvl);
        let move_slow = self.lv_int(owner, &data.overload_move_slow, lvl) as i16;
        let atk_slow = self.lv_int(owner, &data.overload_attack_slow, lvl) as i16;
        let slow_dur = self.lv_ticks(owner, &data.ability_duration, lvl).max(1);
        let amp_bp = self.outgoing_spell_amp_bp(Some(attacker), DamageKind::Magical);

        let enemies =
            self.enemy_area_targets(attacker, center, crate::game::Radius::aoe(aoe), true);
        for enemy in enemies {
            if self.structure(enemy) || self.kind.get(enemy) == Some(&UnitKind::Ward) {
                continue;
            }
            self.push_spell_hit(
                Some(attacker),
                AbilityId::OVERLOAD,
                enemy,
                dmg,
                DamageKind::Magical,
                amp_bp,
            );
            if self.kind.get(enemy) != Some(&UnitKind::Courier) {
                let slow_kind = ModifierKind::stat_mod(
                    EffectId::OVERLOAD_DEBUFF,
                    StatDelta {
                        move_speed_pct: move_slow,
                        attack_speed: atk_slow,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                );
                self.apply_ability_stat_mod(
                    enemy,
                    slow_kind,
                    Some(attacker),
                    AbilityId::OVERLOAD,
                    Some(slow_dur),
                );
            }
        }
    }

    /// R — Ball Lightning: invulnerable zip toward target point, destroying trees, draining
    /// distance-scaled mana, and dealing distance-scaled AoE Magical damage.
    pub(crate) fn cast_ball_lightning(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if !self.alive(caster) || self.is_ball_lightning_active(caster) {
            return false;
        }
        let Some(dest) = self.ball_lightning_destination(caster, target) else {
            return false;
        };
        let idx = level.min(2);
        let data = &STORM_SPIRIT_BALL_LIGHTNING_V;
        let speed = self.lv_int(caster, &data.ball_lightning_move_speed, idx);
        let speed_per_tick = (speed / rules::TICKS_PER_SECOND as i32).max(1);
        let aoe = self.lv_int(caster, &data.ball_lightning_aoe, idx);
        let mana_base = self.lv_int(caster, &data.ball_lightning_travel_cost_base, idx);
        let mana_pct_milli = self
            .lv(caster, &data.ball_lightning_travel_cost_percent, idx)
            .0;
        let dmg_per_100 = self.lv_int(caster, &data.ability_damage, idx);
        let auto_remnant_interval = self.lv_int(caster, &data.auto_remnant_interval, idx);

        self.apply_ability_stat_mod(
            caster,
            ModifierKind::state(
                EffectId::BALL_LIGHTNING,
                ModFlags::INVULNERABLE.and(ModFlags::FREE_PATHING),
            ),
            Some(caster),
            AbilityId::BALL_LIGHTNING,
            None,
        );
        self.set_order(caster, UnitOrder::Idle);
        self.forget_walk(caster);

        if let Some(&side) = self.team.get(caster)
            && let Some(pos) = self.pos(caster)
        {
            let vis_r = self.ball_lightning_vision_radius(caster, idx);
            self.add_fow_viewer(side, pos, vis_r, 2);
        }
        self.storm_spirit.zips.push(BallLightningZip {
            caster,
            target: dest,
            level: idx as u8,
            speed_per_tick,
            aoe,
            distance_traveled: 0,
            next_remnant_dist: auto_remnant_interval,
            auto_remnant_interval,
            mana_per_100_base: mana_base,
            mana_per_100_pct_milli: mana_pct_milli,
            damage_per_100: dmg_per_100,
            mana_dist_accum: 0,
            hit_targets: Vec::new(),
        });
        true
    }

    fn ball_lightning_destination(&self, caster: Entity, target: Target) -> Option<Vec2> {
        let aim = match target {
            Target::Pos(p) => clamp_to_map(p),
            Target::Unit(id) => {
                let u = self.of_wire(id).filter(|&u| {
                    self.alive(u)
                        && self.can_see_of(caster, u)
                        && self
                            .stats
                            .get(u)
                            .is_some_and(|s| !s.out_of_world && !s.invulnerable)
                })?;
                clamp_to_map(self.pos(u)?)
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        Some(aim)
    }

    fn end_ball_lightning(&mut self, caster: Entity) {
        self.storm_spirit.zips.retain(|z| z.caster != caster);
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == EffectId::BALL_LIGHTNING
        });
        if self.alive(caster)
            && let Some(pos) = self.pos(caster)
        {
            let resolved = self.resolve_landing_for(caster, pos);
            if let Some(t) = self.transform.get_mut(caster) {
                t.step_to(resolved.at);
            }
        }
        self.ensure_stats(caster);
    }

    /// Galvanized gains mana regeneration on enemy hero deaths and loses temporary charges
    /// on its owner's death.
    pub(crate) fn on_hero_death_storm_spirit(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
        assists: u16,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let data = &STORM_SPIRIT_GALVANIZED_V;
        let aoe = self.lv_int(fallen, &data.aoe, 0);
        let loss = self.lv_int(fall.root, &data.charges_per_death, 0).max(0) as u16;

        // 1. Fallen hero loses temporary Galvanized charges if they own Galvanized.
        if self.has_ability_or_innate(fall.root, AbilityId::GALVANIZED) {
            if let Some(rec) = self
                .storm_spirit
                .galvanized
                .iter_mut()
                .find(|r| r.unit == fall.root)
            {
                rec.temp = rec.temp.saturating_sub(loss);
            }
            self.sync_galvanized_modifier(fall.root);
        }

        // 2. Enemy heroes with Galvanized who killed, assisted, or stood within `aoe` gain a charge.
        let Some(fallen_pos) = self.pos(fallen) else {
            return;
        };
        let Some(fallen_team) = self.team.get(fallen).copied() else {
            return;
        };
        let beneficiaries: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                u != fallen
                    && self.alive(u)
                    && self.is_non_illusion_hero(u)
                    && !self.is_passive_broken(u, AbilityId::GALVANIZED)
                    && self.team.get(u) != Some(&fallen_team)
                    && self.has_ability_or_innate(u, AbilityId::GALVANIZED)
                    && (killer == Some(u)
                        || self
                            .seats
                            .iter()
                            .enumerate()
                            .any(|(i, s)| s.unit == Some(u) && (assists & (1u16 << i)) != 0)
                        || self.pos(u).is_some_and(|p| {
                            dist_units(p, fallen_pos) <= self.widened_of(u, aoe).to_int()
                        }))
            })
            .collect();

        for hero in beneficiaries {
            self.gain_galvanized_charge(hero);
        }
    }

    pub(crate) fn on_level_up_galvanized(&mut self, hero: Entity, level: u8) {
        let divisor = self
            .lv_int(hero, &STORM_SPIRIT_GALVANIZED_V.level_divisor, 0)
            .max(1);
        if i32::from(level) % divisor == 0
            && self.is_non_illusion_hero(hero)
            && self.has_ability_or_innate(hero, AbilityId::GALVANIZED)
        {
            self.gain_galvanized_charge(hero);
        }
    }

    fn gain_galvanized_charge(&mut self, unit: Entity) {
        if let Some(rec) = self
            .storm_spirit
            .galvanized
            .iter_mut()
            .find(|r| r.unit == unit)
        {
            rec.permanent = rec.permanent.saturating_add(1);
            rec.temp = rec.temp.saturating_add(1);
        } else {
            self.storm_spirit.galvanized.push(GalvanizedRecord {
                unit,
                permanent: 1,
                temp: 1,
            });
        }
        self.sync_galvanized_modifier(unit);
    }

    fn sync_galvanized_modifier(&mut self, unit: Entity) {
        let Some(rec) = self
            .storm_spirit
            .galvanized
            .iter()
            .find(|r| r.unit == unit)
            .copied()
        else {
            return;
        };
        let data = &STORM_SPIRIT_GALVANIZED_V;
        let perma_milli = self.lv(unit, &data.perma_mp_per_kill, 0).0;
        let temp_milli = self.lv(unit, &data.mp_per_kill, 0).0;
        let total_milli = i64::from(rec.permanent) * i64::from(perma_milli)
            + i64::from(rec.temp) * i64::from(temp_milli);
        let regen_hundredths = ((total_milli + 5) / 10).clamp(0, i64::from(i16::MAX)) as i16;

        let mut m = Modifier::new(
            ModifierKind::stat_mod(
                EffectId::GALVANIZED,
                StatDelta {
                    mana_regen_hundredths: regen_hundredths,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(unit),
            Some(Inflictor::Ability(AbilityId::GALVANIZED)),
            None,
        );
        m.set_breakable(false);
        self.put_stat_modifier(unit, m);
    }

    /// Per-tick update for Storm Spirit's Static Remnants, Electric Vortex pulls, and Ball Lightning zips.
    pub(crate) fn tick_storm_spirit(&mut self) {
        self.tick_static_remnants();
        self.tick_electric_vortex();
        self.tick_ball_lightning();
    }

    fn static_remnant_vision_radius(&self, caster: Entity) -> i32 {
        let lvl = usize::from(
            self.carried_level(caster, AbilityId::STATIC_REMNANT)
                .saturating_sub(1),
        )
        .min(3);
        let data = &STORM_SPIRIT_STATIC_REMNANT_V;
        let base = if bota_core::time_of_day(self.tick, self.schedule()).night {
            self.lv_int(caster, &data.static_remnant_vision_radius_night, lvl)
        } else {
            self.lv_int(caster, &data.static_remnant_vision_radius_day, lvl)
        };
        self.widened_of(caster, base).to_int().max(1)
    }

    fn ball_lightning_vision_radius(&self, caster: Entity, idx: usize) -> i32 {
        let base = self.lv_int(
            caster,
            &STORM_SPIRIT_BALL_LIGHTNING_V.ball_lightning_vision_radius,
            idx,
        );
        self.widened_of(caster, base).to_int().max(1)
    }

    fn tick_static_remnants(&mut self) {
        if !self.storm_spirit.remnants.is_empty() {
            let mut to_explode = Vec::new();
            let mut remnants = std::mem::take(&mut self.storm_spirit.remnants);
            let mut viewers = Vec::new();
            remnants.retain_mut(|r| {
                if r.arm_ticks_left > 0 {
                    r.arm_ticks_left -= 1;
                }
                r.ticks_left = r.ticks_left.saturating_sub(1);
                if r.arm_ticks_left == 0 {
                    r.pos = move_towards(r.pos, r.destination, r.speed_per_tick);
                    let triggered = self
                        .enemy_area_targets(
                            r.owner,
                            r.pos,
                            crate::game::Radius::aoe(r.trigger_radius),
                            true,
                        )
                        .into_iter()
                        .any(|e| {
                            !self.structure(e)
                                && self.kind.get(e) != Some(&UnitKind::Ward)
                                && !self.stats.get(e).is_some_and(|s| s.invulnerable)
                        });
                    if triggered {
                        to_explode.push(*r);
                        return false;
                    }
                }
                if r.ticks_left == 0 {
                    to_explode.push(*r);
                    return false;
                }
                if let Some(&side) = self.team.get(r.owner) {
                    viewers.push((side, r.owner, r.pos));
                }
                true
            });
            self.storm_spirit.remnants = remnants;
            for (side, owner, pos) in viewers {
                let vis_r = self.static_remnant_vision_radius(owner);
                self.add_fow_viewer(side, pos, vis_r, 1);
            }
            for r in to_explode {
                self.explode_static_remnant(r);
            }
        }
    }

    fn tick_ball_lightning(&mut self) {
        if !self.storm_spirit.zips.is_empty() {
            let zips = std::mem::take(&mut self.storm_spirit.zips);
            let mut kept = Vec::with_capacity(zips.len());
            let mut finished = Vec::new();
            for mut zip in zips {
                if !self.alive(zip.caster) {
                    finished.push(zip.caster);
                    continue;
                }
                let Some(from) = self.pos(zip.caster) else {
                    finished.push(zip.caster);
                    continue;
                };
                let rem = dist_units(from, zip.target);
                let step = zip.speed_per_tick.min(rem);
                let next = if rem <= zip.speed_per_tick {
                    zip.target
                } else {
                    clamp_to_map(move_towards(from, zip.target, rules::units(step)))
                };
                if let Some(t) = self.transform.get_mut(zip.caster) {
                    t.step_to(next);
                }
                if let Some(&side) = self.team.get(zip.caster) {
                    let vis_r =
                        self.ball_lightning_vision_radius(zip.caster, usize::from(zip.level));
                    self.add_fow_viewer(side, next, vis_r, 1);
                }
                let tree_radius = self.widened_of(zip.caster, zip.aoe).to_int();
                self.fell_trees_along(from, next, tree_radius, zip.caster);

                zip.distance_traveled = zip.distance_traveled.saturating_add(step);
                zip.mana_dist_accum = zip.mana_dist_accum.saturating_add(step);

                let out_of_mana = self.drain_ball_lightning_mana(&mut zip);

                // Auto-remnant talent (L25L: every 450u travelled).
                if zip.auto_remnant_interval > 0 && zip.distance_traveled >= zip.next_remnant_dist {
                    zip.next_remnant_dist = zip
                        .next_remnant_dist
                        .saturating_add(zip.auto_remnant_interval);
                    let rem_lvl = self.carried_level(zip.caster, AbilityId::STATIC_REMNANT);
                    if rem_lvl > 0 {
                        self.spawn_static_remnant(zip.caster, next, next, usize::from(rem_lvl - 1));
                    }
                }

                self.damage_ball_lightning_contacts(&mut zip, next);
                if out_of_mana || next == zip.target {
                    finished.push(zip.caster);
                } else {
                    kept.push(zip);
                }
            }
            self.storm_spirit.zips = kept;
            for caster in finished {
                self.end_ball_lightning(caster);
            }
        }
    }

    fn drain_ball_lightning_mana(&mut self, zip: &mut BallLightningZip) -> bool {
        // Drain travel mana per 100 units.
        let mut out_of_mana = false;
        if zip.mana_dist_accum >= 100 {
            let hundreds = zip.mana_dist_accum / 100;
            zip.mana_dist_accum %= 100;
            let max_mp = self
                .stats
                .get(zip.caster)
                .map_or(0, |s| s.max_mana.to_int());
            let per_100 = zip.mana_per_100_base
                + (i64::from(max_mp) * i64::from(zip.mana_per_100_pct_milli) / 100_000) as i32;
            let drain = Fixed::from_int(per_100.saturating_mul(hundreds));
            out_of_mana = self
                .mana
                .get(zip.caster)
                .is_some_and(|pool| pool.mana <= drain);
            self.spend_mana(zip.caster, drain);
        }
        out_of_mana
    }

    fn damage_ball_lightning_contacts(&mut self, zip: &mut BallLightningZip, next: Vec2) {
        // Damage newly contacted enemies once per zip, scaled by total distance travelled.
        let dmg = (i64::from(zip.damage_per_100) * i64::from(zip.distance_traveled) / 100) as i32;
        if dmg > 0 {
            let amp_bp = self.outgoing_spell_amp_bp(Some(zip.caster), DamageKind::Magical);
            let enemies =
                self.enemy_area_targets(zip.caster, next, crate::game::Radius::aoe(zip.aoe), true);
            for enemy in enemies {
                if zip.hit_targets.contains(&enemy)
                    || self.structure(enemy)
                    || self.kind.get(enemy) == Some(&UnitKind::Ward)
                {
                    continue;
                }
                zip.hit_targets.push(enemy);
                self.push_spell_hit(
                    Some(zip.caster),
                    AbilityId::BALL_LIGHTNING,
                    enemy,
                    dmg,
                    DamageKind::Magical,
                    amp_bp,
                );
            }
        }
    }

    fn tick_electric_vortex(&mut self) {
        let mut pulls = std::mem::take(&mut self.storm_spirit.pulls);
        pulls.retain_mut(|pull| self.advance_electric_vortex(pull));
        self.storm_spirit.pulls = pulls;
    }

    fn advance_electric_vortex(&mut self, pull: &mut ElectricVortexPull) -> bool {
        let Some(pos) = self.pos(pull.target).filter(|_| self.alive(pull.target)) else {
            return false;
        };
        let active = self.modifiers.get(pull.target).is_some_and(|mods| {
            mods.active()
                .any(|held| held.kind.effect_id() == EffectId::ELECTRIC_VORTEX_PULL)
        });
        let distance = dist_units(pos, pull.anchor);
        let in_tether = distance > 0 && distance <= pull.tether_range;
        if active && in_tether && self.is_debuff_immune(pull.target) {
            return true;
        }
        let mut next = pos;
        if active && in_tether {
            let step = pull.step_per_tick.min(pull.remaining_dist).min(distance);
            next = clamp_to_map(move_towards(pos, pull.anchor, rules::units(step)));
            pull.remaining_dist -= step;
            pull.moved = true;
        }
        let continues = active && in_tether && pull.remaining_dist > 0 && next != pull.anchor;
        self.place_vortex_target(pull.target, next, !continues && pull.moved);
        continues
    }

    fn place_vortex_target(&mut self, target: Entity, next: Vec2, landing: bool) {
        let next = if landing {
            self.resolve_landing_for(target, next).at
        } else {
            next
        };
        if let Some(transform) = self.transform.get_mut(target) {
            transform.step_to(next);
        }
    }

    /// Cleans up Storm Spirit state on death, reincarnation, or `ResetHero` (`full = true`).
    pub(crate) fn teardown_storm_spirit(&mut self, entity: Entity, full: bool) {
        if self.is_ball_lightning_active(entity) {
            self.end_ball_lightning(entity);
        }
        let mut pulls = std::mem::take(&mut self.storm_spirit.pulls);
        pulls.retain(|pull| {
            if pull.target == entity {
                return false;
            }
            if pull.caster != entity {
                return true;
            }
            if pull.moved
                && let Some(pos) = self.pos(pull.target).filter(|_| self.alive(pull.target))
            {
                self.place_vortex_target(pull.target, pos, true);
            }
            false
        });
        self.storm_spirit.pulls = pulls;
        if full {
            self.storm_spirit.remnants.retain(|r| r.owner != entity);
            self.storm_spirit.galvanized.retain(|g| g.unit != entity);
        }
    }
}
