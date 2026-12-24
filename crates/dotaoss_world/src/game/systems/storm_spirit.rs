//! Storm Spirit (`npc_dota_hero_storm_spirit`) abilities: Static Remnant, Electric Vortex,
//! Overload (plus Aghanim's Shard Electric Rave), Ball Lightning, and Galvanized (innate).

use dotaoss_core::heroes::storm_spirit::OVERLOAD_BOUNCE_RANGE_BONUS;
use dotaoss_core::heroes::storm_spirit::data::{
    NPC_DOTA_HERO_STORM_SPIRIT, STORM_SPIRIT_STATIC_REMNANT,
};
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, facing_towards,
    isqrt64, move_towards, per_tick, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, FlightEnd, Inflictor, Target, UnitKind, Vec2,
};

use super::hitting::DamageBasis;
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{Landed, Modifier, RemovalReason, UnitOrder, World};
use dotaoss_core::heroes::storm_spirit::data::{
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

/// An Overload attack on its way from one victim to the next.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OverloadBounce {
    pub attacker: Entity,
    pub body: Entity,
    pub target: Entity,
    pub at: Vec2,
    pub speed_per_tick: Fixed,
    /// The attack damage it deals where it lands, before armor.
    pub damage: Fixed,
    pub level: u8,
    /// The bounces that follow this one.
    pub bounces_left: u8,
    /// Whom the attack has struck, the last of them last.
    pub struck: Vec<Entity>,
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
    pub overload_bounces: Vec<OverloadBounce>,
}

impl StormSpiritState {
    pub fn is_idle(&self) -> bool {
        let Self {
            remnants,
            zips,
            pulls,
            galvanized,
            overload_bounces,
        } = self;
        remnants.is_empty()
            && zips.is_empty()
            && pulls.is_empty()
            && galvanized.is_empty()
            && overload_bounces.is_empty()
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
        if !self.overload_bounces.is_empty() {
            fnv.u8(0x9a);
            self.overload_bounces.state_hash(fnv);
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
            let vortex_kind = ModifierKind::Marker {
                effect: EffectId::ELECTRIC_VORTEX_PULL,
            };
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
                .and_then(|held| held.ticks_left.get())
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
            let m = Modifier::from_delta(
                ModifierKind::stacks_mod(
                    EffectId::ELECTRIC_RAVE,
                    CoreDispel::Basic,
                    charges,
                    charges,
                    StatDelta::ZERO,
                ),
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
            || !self.passive_active(caster, AbilityId::OVERLOAD)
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
    pub(crate) fn on_attack_landed_overload(&mut self, blow: &Landed) {
        let Some(attacker) = blow.source else {
            return;
        };
        let target = blow.target;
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

        // L25R talent (`overload_bounces = 2`, `overload_damage_pct = 50`): the attack bounces on.
        let data = &STORM_SPIRIT_OVERLOAD_V;
        let bounces = self.lv_int(owner, &data.overload_bounces, lvl).clamp(0, 32) as u8;
        if owner == attacker && bounces > 0 {
            // Every bounce deals the same share of what the first target took.
            let share = self.lv_int(owner, &data.overload_damage_pct, lvl);
            let taken = blow.amount(DamageBasis::AfterMitigation);
            let speed = self
                .stats
                .get(attacker)
                .and_then(|stats| stats.projectile_speed)
                .unwrap_or(rules::units(NPC_DOTA_HERO_STORM_SPIRIT.projectile_speed));
            self.bounce_overload(OverloadBounce {
                attacker,
                body: attacker,
                target,
                at: hit_pos,
                speed_per_tick: per_tick(speed),
                damage: taken.percent(share).health(),
                level: lvl as u8,
                bounces_left: bounces,
                struck: vec![target],
            });
        }
    }

    /// Sends an Overload that has just struck on to the nearest enemy, to one it has not struck yet
    /// if there is any and never to the one it leaves.
    fn bounce_overload(&mut self, mut bounce: OverloadBounce) {
        let attacker = bounce.attacker;
        let (Some(&last), Some(&team), Some(stats)) = (
            bounce.struck.last(),
            self.team.get(attacker),
            self.stats.get(attacker),
        ) else {
            return;
        };
        if bounce.bounces_left == 0 || bounce.damage <= Fixed::ZERO {
            return;
        }
        let range = stats.attack_range.to_int() + OVERLOAD_BOUNCE_RANGE_BONUS;
        let from = self.pos(last).unwrap_or(bounce.at);
        let next = self
            .enemy_area_targets(attacker, from, crate::game::Radius::aoe(range), true)
            .into_iter()
            .filter(|&unit| {
                unit != last
                    && !self.structure(unit)
                    && self.kind.get(unit) != Some(&UnitKind::Ward)
                    && self.can_see_of(attacker, unit)
            })
            .filter_map(|unit| Some((self.pos(unit)?, unit)))
            .min_by_key(|&(pos, unit)| {
                let again = bounce.struck.contains(&unit);
                (again, pos.distance_squared(from), unit.index().0)
            });
        let Some((aim, target)) = next else {
            return;
        };
        bounce.body = self.launch_linear_flight(
            attacker,
            AbilityId::OVERLOAD,
            from,
            facing_towards(from, aim),
            team,
            bounce.speed_per_tick * Fixed::from_int(rules::TICKS_PER_SECOND as i32),
        );
        bounce.at = from;
        bounce.target = target;
        bounce.bounces_left -= 1;
        self.storm_spirit.overload_bounces.push(bounce);
    }

    fn tick_overload_bounces(&mut self) {
        let flying = std::mem::take(&mut self.storm_spirit.overload_bounces);
        for mut bounce in flying {
            let Some(aim) = self
                .pos(bounce.target)
                .filter(|_| self.alive(bounce.target))
            else {
                self.finish_linear_flight(bounce.body, bounce.at, None, FlightEnd::Expired);
                continue;
            };
            bounce.at = move_towards(bounce.at, aim, bounce.speed_per_tick);
            if !bounce.at.within(aim, self.area_bound(bounce.target)) {
                self.move_linear_flight(bounce.body, bounce.at);
                self.storm_spirit.overload_bounces.push(bounce);
                continue;
            }
            let hit = Some(bounce.target);
            self.finish_linear_flight(bounce.body, bounce.at, hit, FlightEnd::Impact);
            self.land_overload_bounce(bounce);
        }
    }

    fn land_overload_bounce(&mut self, mut bounce: OverloadBounce) {
        let (attacker, target) = (bounce.attacker, bounce.target);
        self.hits.push_back(
            crate::game::Hit::spell_damage(
                Some(attacker),
                Some(Inflictor::Ability(AbilityId::OVERLOAD)),
                target,
                bounce.damage,
                DamageKind::Physical,
            )
            .unamplified(),
        );
        if let Some(at) = self.pos(target) {
            self.trigger_overload_splash(attacker, attacker, at, usize::from(bounce.level));
        }
        bounce.struck.push(target);
        self.bounce_overload(bounce);
    }

    fn end_overload_bounces_of(&mut self, attacker: Entity) {
        let mut flying = std::mem::take(&mut self.storm_spirit.overload_bounces);
        flying.retain(|bounce| {
            let ends = bounce.attacker == attacker;
            if ends {
                self.finish_linear_flight(bounce.body, bounce.at, None, FlightEnd::Expired);
            }
            !ends
        });
        self.storm_spirit.overload_bounces = flying;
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
        let slow = self.laid_stat(EffectId::OVERLOAD_DEBUFF, owner, lvl).delta;
        let slow_dur = self.lv_ticks(owner, &data.ability_duration, lvl).max(1);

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
            );
            if self.kind.get(enemy) != Some(&UnitKind::Courier) {
                let slow_kind =
                    ModifierKind::stat_mod(EffectId::OVERLOAD_DEBUFF, slow, ModFlags::NONE);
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
            ModifierKind::state(EffectId::BALL_LIGHTNING, ModFlags::FREE_PATHING),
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
    #[inline(never)]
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
                    && self.passive_active(u, AbilityId::GALVANIZED)
                    && self.team.get(u) != Some(&fallen_team)
                    && self.has_ability_or_innate(u, AbilityId::GALVANIZED)
                    && (killer == Some(u)
                        || self
                            .seats
                            .iter()
                            .enumerate()
                            .any(|(i, s)| s.unit == Some(u) && (assists & (1u16 << i)) != 0)
                        || self.pos(u).is_some_and(|p| {
                            dist_units(p, fallen_pos)
                                <= self.ability_reach(u, AbilityId::GALVANIZED, aoe).to_int()
                        }))
            })
            .collect();

        for hero in beneficiaries {
            self.gain_galvanized_charge(hero, true);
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
            // Dota 7.42a build 6997: level milestones grant only a temporary charge, not a
            // permanent kill charge.
            self.gain_galvanized_charge(hero, false);
        }
    }

    /// Galvanized is worn from the start, before it has earned a charge.
    fn lay_galvanized(&mut self) {
        let holders = self.snapshot_carrier(Carrier::Ability(AbilityId::GALVANIZED), false);
        for &unit in &holders {
            if !self.is_non_illusion_hero(unit)
                || self.storm_spirit.galvanized.iter().any(|g| g.unit == unit)
            {
                continue;
            }
            self.storm_spirit.galvanized.push(GalvanizedRecord {
                unit,
                permanent: 0,
                temp: 0,
            });
            self.sync_galvanized_modifier(unit);
        }
        self.recycle_entity_snapshot(holders);
    }

    fn gain_galvanized_charge(&mut self, unit: Entity, permanent: bool) {
        let perm = u16::from(permanent);
        if let Some(rec) = self
            .storm_spirit
            .galvanized
            .iter_mut()
            .find(|r| r.unit == unit)
        {
            rec.permanent = rec.permanent.saturating_add(perm);
            rec.temp = rec.temp.saturating_add(1);
        } else {
            self.storm_spirit.galvanized.push(GalvanizedRecord {
                unit,
                permanent: perm,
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
        let regen = {
            let kept = [i32::from(rec.permanent), i32::from(rec.temp)];
            let values = self.caster_values(unit);
            let laying = Laying::new(0, &values).with_kept(&kept);
            Self::effect_stat(EffectId::GALVANIZED, &laying).delta
        };

        let mut m = Modifier::from_delta(
            ModifierKind::stat_mod(EffectId::GALVANIZED, regen, ModFlags::NONE),
            Some(unit),
            Some(Inflictor::Ability(AbilityId::GALVANIZED)),
            None,
        );
        m.set_breakable(false);
        self.put_stat_modifier(unit, m);
    }

    /// Per-tick update for Storm Spirit's Static Remnants, Electric Vortex pulls, and Ball Lightning zips.
    #[inline(never)]
    pub(crate) fn tick_storm_spirit(&mut self) {
        self.lay_galvanized();
        self.tick_static_remnants();
        self.tick_overload_bounces();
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
        let base = if dotaoss_core::time_of_day(self.tick, self.schedule()).night {
            self.lv_int(caster, &data.static_remnant_vision_radius_night, lvl)
        } else {
            self.lv_int(caster, &data.static_remnant_vision_radius_day, lvl)
        };
        self.ability_reach(caster, AbilityId::STATIC_REMNANT, base)
            .to_int()
            .max(1)
    }

    fn ball_lightning_vision_radius(&self, caster: Entity, idx: usize) -> i32 {
        let base = self.lv_int(
            caster,
            &STORM_SPIRIT_BALL_LIGHTNING_V.ball_lightning_vision_radius,
            idx,
        );
        self.ability_reach(caster, AbilityId::BALL_LIGHTNING, base)
            .to_int()
            .max(1)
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
                let tree_radius = self
                    .ability_reach(zip.caster, AbilityId::BALL_LIGHTNING, zip.aoe)
                    .to_int();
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

                self.damage_ball_lightning_contacts(&mut zip, next, step);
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

    /// Damages newly contacted enemies once per zip, scaled by the distance it had travelled before
    /// the `step` that reached them.
    fn damage_ball_lightning_contacts(
        &mut self,
        zip: &mut BallLightningZip,
        next: Vec2,
        step: i32,
    ) {
        let travelled = i64::from(zip.distance_traveled - step);
        let dmg = (i64::from(zip.damage_per_100) * travelled / 100) as i32;
        if dmg > 0 {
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
    #[inline(never)]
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
            self.end_overload_bounces_of(entity);
        }
    }
}
