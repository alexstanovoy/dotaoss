//! Phoenix (`npc_dota_hero_phoenix`) — Dota 7.42:
//! - Q — Icarus Dive (`phoenix_icarus_dive`) + Stop (`phoenix_icarus_dive_stop`)
//! - W — Fire Spirits (`phoenix_fire_spirits`) + Launch (`phoenix_launch_fire_spirit`)
//! - E — Sun Ray (`phoenix_sun_ray`) + Stop (`phoenix_sun_ray_stop`) + Toggle Move (`phoenix_sun_ray_toggle_move`)
//! - R — Supernova (`phoenix_supernova`, Scepter ally pull + extra hits, Shard Sun Ray during Supernova)
//! - Innate — Dying Light (`phoenix_dying_light`, breakable missing-HP aura)

use dotaoss_core::heroes::phoenix::PHOENIX_SUN_UNIT;
use dotaoss_core::heroes::phoenix::data::PHOENIX_SUN_RAY;
use dotaoss_core::{
    Control, ModFlags, ModifierKind as Mk, facing_towards, move_towards, point_ahead, rules as r,
    turn_towards,
};
use dotaoss_proto::RelocationCause;
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{Dispel, DispelPower, RemovalReason, UnitOrder, World};
use dotaoss_core::heroes::phoenix::data::{
    PHOENIX_DYING_LIGHT_V, PHOENIX_FIRE_SPIRITS_V, PHOENIX_ICARUS_DIVE_V,
    PHOENIX_LAUNCH_FIRE_SPIRIT_V, PHOENIX_SUN_RAY_V, PHOENIX_SUPERNOVA_V,
};

const MAX_DIVE_HITS: usize = 256;
const PERCENT_MILLI: i64 = 100_000;
const MAX_PHOENIX_DIVES: usize = 16;
const MAX_PHOENIX_SPIRIT_BUFFS: usize = 16;
const MAX_PHOENIX_SPIRIT_PROJS: usize = 64;
const MAX_PHOENIX_RAYS: usize = 16;
const MAX_PHOENIX_NOVAS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct IcarusDiveState {
    pub caster: Entity,
    pub lvl: usize,
    pub origin: Vec2,
    pub axis: Vec2,
    pub perp: Vec2,
    pub elapsed: u16,
    pub total: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
    pub hit: Vec<Entity>,
}

impl StateHash for IcarusDiveState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.origin.state_hash(fnv);
        self.axis.state_hash(fnv);
        self.perp.state_hash(fnv);
        self.elapsed.state_hash(fnv);
        self.total.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
        self.hit.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct FireSpiritBuff {
    pub caster: Entity,
    pub lvl: usize,
    pub charges: u8,
    pub ticks_left: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl StateHash for FireSpiritBuff {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.charges.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct FireSpiritProjectile {
    pub caster: Entity,
    pub body: Option<Entity>,
    pub lvl: usize,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
}

impl StateHash for FireSpiritProjectile {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        if let Some(body) = self.body {
            0x32u8.state_hash(fnv);
            body.state_hash(fnv);
        }
        (self.lvl as u8).state_hash(fnv);
        self.pos.state_hash(fnv);
        self.target.state_hash(fnv);
        self.speed_per_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct SunRayState {
    pub caster: Entity,
    pub lvl: usize,
    pub facing: Angle,
    pub moving: bool,
    pub moved: bool,
    pub elapsed: u16,
    pub total: u16,
    pub tick_acc: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl StateHash for SunRayState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.facing.state_hash(fnv);
        self.moving.state_hash(fnv);
        self.moved.state_hash(fnv);
        self.elapsed.state_hash(fnv);
        self.total.state_hash(fnv);
        self.tick_acc.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct SupernovaState {
    pub caster: Entity,
    pub ally: Option<Entity>,
    pub sun: Entity,
    pub lvl: usize,
    pub ticks_left: u16,
    pub pulse_acc: u16,
    pub pos: Vec2,
    pub dying_light: Option<DyingLightSnapshot>,
    pub killer: Option<Entity>,
    pub mana_restored: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DyingLightSnapshot {
    pub missing_hp: Fixed,
    pub regen_per_tick: Fixed,
    pub since: u32,
}

impl StateHash for SupernovaState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.ally.state_hash(fnv);
        self.sun.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.pulse_acc.state_hash(fnv);
        self.pos.state_hash(fnv);
        self.dying_light.state_hash(fnv);
        self.killer.state_hash(fnv);
    }
}

/// Match-scoped Phoenix runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x31)]
pub struct PhoenixState {
    pub dives: Vec<IcarusDiveState>,
    pub spirits: Vec<FireSpiritBuff>,
    pub projectiles: Vec<FireSpiritProjectile>,
    pub rays: Vec<SunRayState>,
    pub novas: Vec<SupernovaState>,
    pub supernova_day_until: u32,
}

impl PhoenixState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            dives,
            spirits,
            projectiles,
            rays,
            novas,
            supernova_day_until,
        } = self;
        dives.is_empty()
            && spirits.is_empty()
            && projectiles.is_empty()
            && rays.is_empty()
            && novas.is_empty()
            && *supernova_day_until == 0
    }
}

/// Computes percentages in thousandths of one percent without rounding HP to whole units.
fn scale_hp(hp: Fixed, pct_milli: i32, ticks: u32, period: u32) -> Fixed {
    Fixed {
        raw: (i64::from(hp.raw) * i64::from(pct_milli) * i64::from(ticks)
            / (PERCENT_MILLI * i64::from(period))) as i32,
    }
}

impl World {
    /// Swaps `parent` -> `sub` in-place in `u`'s AbilityBook, returning the saved cooldown end tick.
    pub(crate) fn swap_ability_slot_in(&mut self, u: Entity, parent: Ab, sub: Ab) -> u32 {
        let now = self.tick;
        if let Some(book) = self.abilities.get_mut(u)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == parent)
        {
            let cd_end = now.saturating_add(slot.cooldown);
            slot.id = sub;
            slot.cooldown = 0;
            return cd_end;
        }
        now
    }

    /// Restores `sub` -> `parent` in-place in `u`'s AbilityBook with its remaining cooldown.
    pub(crate) fn swap_ability_slot_out(&mut self, u: Entity, sub: Ab, parent: Ab, cd_end: u32) {
        let rem = cd_end.saturating_sub(self.tick);
        if let Some(book) = self.abilities.get_mut(u)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == sub)
        {
            slot.id = parent;
            slot.cooldown = rem;
        }
    }

    pub(crate) fn is_phoenix_diving(&self, u: Entity) -> bool {
        self.phoenix.dives.iter().any(|d| d.caster == u)
    }

    pub(crate) fn has_phoenix_fire_spirits(&self, u: Entity) -> bool {
        self.phoenix
            .spirits
            .iter()
            .any(|s| s.caster == u && s.charges > 0)
    }

    pub(crate) fn is_phoenix_sun_raying(&self, u: Entity) -> bool {
        self.phoenix.rays.iter().any(|r| r.caster == u)
    }

    pub(crate) fn is_phoenix_in_supernova(&self, u: Entity) -> bool {
        self.phoenix.novas.iter().any(|n| n.caster == u)
    }

    pub(crate) fn can_cast_sun_ray_in_supernova(&self, u: Entity) -> bool {
        self.is_phoenix_in_supernova(u) && self.has_shard(u)
    }

    /// Q — Icarus Dive: elliptical arc flight burning and slowing enemies along the path.
    pub(crate) fn cast_icarus_dive(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        if self.is_phoenix_diving(u) || self.is_phoenix_in_supernova(u) {
            return false;
        }
        // The point only gives the direction, however far it is.
        let Some((from, to, _side)) = self.validate_point_cast(u, Ab::ICARUS_DIVE, target, Some(0))
        else {
            return false;
        };
        let d = &PHOENIX_ICARUS_DIVE_V;
        self.pay_current_hp_pct(
            u,
            Inflictor::Ability(Ab::ICARUS_DIVE),
            (self.lv(u, &d.hp_cost_perc, lvl).0, PERCENT_MILLI as i32),
            true,
        );
        let dash_len = self.lv_int(u, &d.dash_length, lvl).max(1);
        let dash_width = self.lv_aoe(u, &d.dash_width, lvl).max(1);
        let dur = self.lv_ticks(u, &d.dive_duration, lvl).max(2) as u16;
        let facing = if to == from {
            self.facing_of(u)
        } else {
            facing_towards(from, to)
        };
        let axis = point_ahead(Vec2::ZERO, facing, Fixed::from_int(dash_len));
        let perp_angle = Angle {
            brads: facing.brads.wrapping_add(16384),
        };
        let perp = point_ahead(Vec2::ZERO, perp_angle, Fixed::from_int(dash_width / 2));
        if self.phoenix.dives.len() >= MAX_PHOENIX_DIVES {
            self.end_icarus_dive(self.phoenix.dives[0].caster);
        }
        self.phoenix.dives.push(IcarusDiveState {
            caster: u,
            lvl,
            origin: from,
            axis,
            perp,
            elapsed: 0,
            total: dur,
            swapped: false,
            cd_end_tick: 0,
            hit: Vec::new(),
        });
        let dive_mod = Mk::state(Ef::ICARUS_DIVE, ModFlags::NONE);
        self.apply_ability_mod(
            u,
            dive_mod,
            Some(u),
            Ab::ICARUS_DIVE,
            Some(u32::from(dur) + 2),
        );
        self.forget_walk(u);
        self.ensure_stats(u);
        true
    }

    /// Stop Icarus Dive immediately at the current position.
    pub(crate) fn cast_icarus_dive_stop(&self, u: Entity) -> bool {
        self.is_phoenix_diving(u)
    }

    fn end_icarus_dive(&mut self, u: Entity) {
        let cd_end = self
            .phoenix
            .dives
            .iter()
            .find(|d| d.caster == u)
            .map(|d| d.cd_end_tick);
        self.phoenix.dives.retain(|d| d.caster != u);
        if let Some(cd) = cd_end {
            self.swap_ability_slot_out(u, Ab::ICARUS_DIVE_STOP, Ab::ICARUS_DIVE, cd);
        }
        self.remove_stat_modifiers_where(u, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::ICARUS_DIVE
        });
        if let Some(pos) = self.pos(u) {
            self.land_forced_move(u, pos);
        }
    }

    /// W — Fire Spirits: summons 5 launchable spirits at a % current HP cost.
    pub(crate) fn cast_fire_spirits(&mut self, u: Entity, lvl: usize) -> bool {
        if self.is_phoenix_in_supernova(u) {
            return false;
        }
        let d = &PHOENIX_FIRE_SPIRITS_V;
        self.pay_current_hp_pct(
            u,
            Inflictor::Ability(Ab::FIRE_SPIRITS),
            (self.lv(u, &d.hp_cost_perc, lvl).0, PERCENT_MILLI as i32),
            true,
        );
        let count = self.lv_int(u, &d.spirit_count, lvl).clamp(1, 10) as u8;
        let dur = self.lv_ticks(u, &d.spirit_duration, lvl).max(1) as u16;
        self.end_fire_spirits(u, RemovalReason::Replaced);
        if self.phoenix.spirits.len() >= MAX_PHOENIX_SPIRIT_BUFFS {
            self.end_fire_spirits(self.phoenix.spirits[0].caster, RemovalReason::Replaced);
        }
        self.phoenix.spirits.push(FireSpiritBuff {
            caster: u,
            lvl,
            charges: count,
            ticks_left: dur,
            swapped: false,
            cd_end_tick: 0,
        });
        let counter = Mk::Counter {
            effect: Ef::FIRE_SPIRIT_COUNT,
            count: u32::from(count),
        };
        self.apply_ability_mod(u, counter, Some(u), Ab::FIRE_SPIRITS, Some(u32::from(dur)));
        true
    }

    /// Launch Fire Spirit sub-ability: fires one spirit projectile at a target point.
    pub(crate) fn cast_launch_fire_spirit(
        &mut self,
        u: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(idx) = self
            .phoenix
            .spirits
            .iter()
            .position(|s| s.caster == u && s.charges > 0)
        else {
            return false;
        };
        let Some((from, to, side)) =
            self.validate_point_cast(u, Ab::LAUNCH_FIRE_SPIRIT, target, None)
        else {
            return false;
        };
        let speed = self
            .lv_int(u, &PHOENIX_LAUNCH_FIRE_SPIRIT_V.spirit_speed, lvl)
            .max(1);
        let speed_per_tick = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
        let buff_lvl = self.phoenix.spirits[idx].lvl;
        let rem_ticks = self.phoenix.spirits[idx].ticks_left;
        self.phoenix.spirits[idx].charges -= 1;
        let left = self.phoenix.spirits[idx].charges;
        if left > 0 {
            let counter = Mk::Counter {
                effect: Ef::FIRE_SPIRIT_COUNT,
                count: u32::from(left),
            };
            self.apply_ability_mod(
                u,
                counter,
                Some(u),
                Ab::FIRE_SPIRITS,
                Some(u32::from(rem_ticks)),
            );
        }
        if self.phoenix.projectiles.len() >= MAX_PHOENIX_SPIRIT_PROJS {
            let evicted = self.phoenix.projectiles.remove(0);
            self.finish_fire_spirit_flight(&evicted, dotaoss_proto::FlightEnd::Expired);
        }
        let facing = if to == from {
            self.facing_of(u)
        } else {
            facing_towards(from, to)
        };
        let body = Some(self.launch_linear_flight(
            u,
            Ab::LAUNCH_FIRE_SPIRIT,
            from,
            facing,
            side,
            Fixed::from_int(speed),
        ));
        self.phoenix.projectiles.push(FireSpiritProjectile {
            caster: u,
            body,
            lvl: buff_lvl,
            pos: from,
            target: to,
            speed_per_tick,
        });
        true
    }

    fn finish_fire_spirit_flight(
        &mut self,
        proj: &FireSpiritProjectile,
        reason: dotaoss_proto::FlightEnd,
    ) {
        if let Some(body) = proj.body {
            self.finish_linear_flight(body, proj.pos, None, reason);
        }
    }

    fn end_fire_spirits(&mut self, unit: Entity, reason: RemovalReason) {
        let Some(index) = self
            .phoenix
            .spirits
            .iter()
            .position(|state| state.caster == unit)
        else {
            return;
        };
        let state = self.phoenix.spirits.remove(index);
        self.swap_ability_slot_out(
            unit,
            Ab::LAUNCH_FIRE_SPIRIT,
            Ab::FIRE_SPIRITS,
            state.cd_end_tick,
        );
        self.remove_modifiers_where(unit, reason, |held| {
            held.kind.effect_id() == Ef::FIRE_SPIRIT_COUNT
        });
    }

    pub(crate) fn finish_phoenix_slot_cast(&mut self, unit: Entity, ability: Ab) {
        match ability {
            Ab::ICARUS_DIVE_STOP => self.end_icarus_dive(unit),
            Ab::SUN_RAY_STOP => self.end_sun_ray(unit),
            Ab::LAUNCH_FIRE_SPIRIT if !self.has_phoenix_fire_spirits(unit) => {
                self.end_fire_spirits(unit, RemovalReason::Consumed);
            }
            _ => {}
        }
    }

    /// E — Sun Ray: projects a turning beam dealing ramping Magical damage to enemies and healing allies.
    pub(crate) fn cast_sun_ray(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        if self.is_phoenix_sun_raying(u) || (self.is_phoenix_in_supernova(u) && !self.has_shard(u))
        {
            return false;
        }
        let Some((from, to, _side)) = self.validate_point_cast(u, Ab::SUN_RAY, target, None) else {
            return false;
        };
        let dur = self
            .lv_ticks(u, &PHOENIX_SUN_RAY_V.ability_duration, lvl)
            .max(1) as u16;
        let facing = if to == from {
            self.facing_of(u)
        } else {
            facing_towards(from, to)
        };
        if let Some(tr) = self.transform.get_mut(u) {
            tr.facing = facing;
        }
        if self.phoenix.rays.len() >= MAX_PHOENIX_RAYS {
            self.end_sun_ray(self.phoenix.rays[0].caster);
        }
        self.phoenix.rays.push(SunRayState {
            caster: u,
            lvl,
            facing,
            moving: false,
            moved: false,
            elapsed: 0,
            total: dur,
            tick_acc: 0,
            swapped: false,
            cd_end_tick: 0,
        });
        let ray_mod = Mk::state(Ef::SUN_RAY, ModFlags::NONE);
        self.apply_ability_stat_mod(u, ray_mod, Some(u), Ab::SUN_RAY, Some(u32::from(dur) + 2));
        true
    }

    /// Sun Ray Toggle Movement sub-ability.
    pub(crate) fn cast_sun_ray_toggle_move(&mut self, u: Entity) -> bool {
        if self.drafted_kits.enabled
            || self.rooted(u)
            || self.carried_level(u, Ab::SUN_RAY_TOGGLE_MOVE) == 0
        {
            return false;
        }
        let Some(ray) = self.phoenix.rays.iter_mut().find(|r| r.caster == u) else {
            return false;
        };
        ray.moving = !ray.moving;
        true
    }

    /// Stop Sun Ray immediately.
    pub(crate) fn cast_sun_ray_stop(&self, u: Entity) -> bool {
        self.is_phoenix_sun_raying(u)
    }

    fn end_sun_ray(&mut self, u: Entity) {
        let Some(index) = self.phoenix.rays.iter().position(|ray| ray.caster == u) else {
            return;
        };
        let ray = self.phoenix.rays.remove(index);
        self.swap_ability_slot_out(u, Ab::SUN_RAY_STOP, Ab::SUN_RAY, ray.cd_end_tick);
        self.remove_stat_modifiers_where(u, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::SUN_RAY
        });
        if ray.moved
            && !self.is_phoenix_in_supernova(u)
            && let Some(pos) = self.pos(u)
        {
            self.land_forced_move(u, pos);
        }
    }

    pub(crate) fn supernova_ally_target(&self, caster: Entity, target: Entity) -> bool {
        self.has_scepter(caster)
            && self.alive(target)
            && self.is_non_illusion_hero(target)
            && self.team.get(caster) == self.team.get(target)
            && self.can_see_of(caster, target)
            && !self.is_out_of_world(target)
            && !self.in_duel(target)
            && !self.is_swallowed(target)
            && !self.is_infesting(target)
            && !self.is_cart_passenger(target)
            && !self
                .stats
                .get(target)
                .is_some_and(|stats| stats.invulnerable)
            && (target == caster || !self.blocks_ally_targeting(target))
    }

    fn resolve_supernova_ally(
        &self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<Option<Entity>> {
        let id = match target {
            Target::None => return Some(None),
            Target::Unit(id) => id,
            _ => return None,
        };
        let ally = self.of_wire(id)?;
        if !self.supernova_ally_target(caster, ally) {
            return None;
        }
        let range = self.ability_cast_range(caster, Ab::SUPERNOVA, (lvl + 1) as u8, true);
        let in_range = ally == caster
            || self.within_reach(
                caster,
                ally,
                r::units(self.reach_of(caster, range) + r::CAST_RANGE_MOTION_BUFFER),
            );
        in_range.then_some((ally != caster).then_some(ally))
    }

    pub(crate) fn is_supernova_passenger(&self, unit: Entity) -> bool {
        self.phoenix
            .novas
            .iter()
            .any(|nova| nova.caster == unit || nova.ally == Some(unit))
    }

    /// The body seen in the place of a unit hidden inside it: the egg of a Supernova, for the
    /// Phoenix and the ally it holds.
    pub(super) fn stands_in_for(&self, unit: Entity) -> Option<Entity> {
        self.phoenix
            .novas
            .iter()
            .find(|nova| nova.caster == unit || nova.ally == Some(unit))
            .map(|nova| nova.sun)
    }

    pub(crate) fn supernova_allows_cast(&self, unit: Entity, ability: Ab) -> bool {
        self.can_cast_sun_ray_in_supernova(unit)
            && matches!(
                ability,
                Ab::SUN_RAY | Ab::SUN_RAY_STOP | Ab::SUN_RAY_TOGGLE_MOVE
            )
    }

    fn dying_light_snapshot(&self, caster: Entity) -> Option<DyingLightSnapshot> {
        if !self.passive_active(caster, Ab::DYING_LIGHT)
            || !self.has_ability_or_innate(caster, Ab::DYING_LIGHT)
        {
            return None;
        }
        let stats = self.stats.get(caster)?;
        let health = self.health.get(caster)?;
        Some(DyingLightSnapshot {
            missing_hp: (stats.max_hp - health.hp).max(Fixed::ZERO),
            regen_per_tick: stats.hp_regen,
            since: self.tick,
        })
    }

    fn hide_in_supernova(&mut self, p: Entity, caster: Entity, pos: Vec2, dur: u32) {
        let hiding = Mk::state(Ef::SUPERNOVA_HIDING, ModFlags::NONE);
        self.dispel(p, Dispel::Debuffs, DispelPower::Strong);
        if self.is_phoenix_diving(p) {
            self.end_icarus_dive(p);
        }
        if self.is_phoenix_sun_raying(p) && (p != caster || !self.has_shard(p)) {
            self.end_sun_ray(p);
        }
        self.handoff_forced_motion_to_owner(p);
        self.cancel_action(p);
        self.order_cast_off(p);
        self.set_order(p, UnitOrder::Idle);
        self.forget_walk(p);
        let cause = if p == caster {
            RelocationCause::Blink
        } else {
            RelocationCause::Forced
        };
        self.place_unit(p, pos, cause);
        self.apply_ability_stat_mod(p, hiding, Some(caster), Ab::SUPERNOVA, Some(dur));
    }

    /// R — Supernova: transforms Phoenix (and optionally a Scepter ally) into a hit-count Sun.
    pub(crate) fn cast_supernova(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        if self.is_supernova_passenger(u) {
            return false;
        }
        let Some(ally) = self.resolve_supernova_ally(u, lvl, target) else {
            return false;
        };
        if self.is_phoenix_diving(u) {
            self.end_icarus_dive(u);
        }
        let Some(pos) = self.pos(u) else {
            return false;
        };
        let dying_light = self.dying_light_snapshot(u);
        if self.phoenix.novas.len() >= MAX_PHOENIX_NOVAS {
            let evicted = self.phoenix.novas.remove(0);
            self.release_supernova(evicted);
        }
        let dur = self
            .lv_ticks(u, &PHOENIX_SUPERNOVA_V.ability_duration, lvl)
            .max(1) as u16;
        let max_hits = if self.has_scepter(u) {
            &PHOENIX_SUPERNOVA_V.max_hero_attacks_scepter
        } else {
            &PHOENIX_SUPERNOVA_V.max_hero_attacks
        };
        let hits = self.lv_int(u, max_hits, lvl).max(1) as u16;
        let life = u32::from(dur) + 5;
        let sun = self.spawn_timed_summon(
            u,
            Ab::SUPERNOVA,
            &PHOENIX_SUN_UNIT,
            pos,
            life,
            Some(hits),
            4,
        );
        let sun_mod = Mk::state(Ef::PHOENIX_SUN, ModFlags::NONE);
        self.apply_ability_mod(sun, sun_mod, Some(u), Ab::SUPERNOVA, Some(life));
        self.hide_in_supernova(u, u, pos, life);
        if let Some(a) = ally {
            self.hide_in_supernova(a, u, pos, life);
        }
        self.phoenix.supernova_day_until = self
            .phoenix
            .supernova_day_until
            .max(self.tick.saturating_add(u32::from(dur)));
        self.phoenix.novas.push(SupernovaState {
            caster: u,
            ally,
            sun,
            lvl,
            ticks_left: dur,
            pulse_acc: 0,
            pos,
            dying_light,
            killer: None,
            mana_restored: false,
        });
        true
    }

    pub(crate) fn anchor_supernova_passengers(&mut self) {
        for nova in &self.phoenix.novas {
            for passenger in [Some(nova.caster), nova.ally].into_iter().flatten() {
                if let Some(transform) = self.transform.get_mut(passenger) {
                    transform.step_to(nova.pos);
                }
            }
        }
    }

    #[inline(never)]
    pub(crate) fn tick_phoenix(&mut self) {
        if self.phoenix.supernova_day_until != 0 && self.tick >= self.phoenix.supernova_day_until {
            self.phoenix.supernova_day_until = 0;
        }
        self.anchor_supernova_passengers();
        self.tick_phoenix_dying_light();
        self.tick_phoenix_dives();
        self.tick_phoenix_spirits();
        self.tick_phoenix_rays();
        self.tick_phoenix_novas();
    }

    fn tick_phoenix_dying_light(&mut self) {
        let interval = PHOENIX_DYING_LIGHT_V
            .tick_interval
            .at(0)
            .secs()
            .ticks()
            .max(1);
        if !beats(self.tick, period_of(interval)) {
            return;
        }
        for caster in self.kit_carrying_heroes() {
            if !self.alive(caster) {
                continue;
            }
            let snapshot = match self.phoenix.novas.iter().find(|nova| nova.caster == caster) {
                Some(nova) => nova.dying_light,
                None if !self.is_out_of_world(caster) => self.dying_light_snapshot(caster),
                None => None,
            };
            if let Some(snapshot) = snapshot {
                self.pulse_dying_light(caster, snapshot, interval);
            }
        }
    }

    fn push_fractional_spell_hit(
        &mut self,
        caster: Entity,
        ability: Ab,
        target: Entity,
        amount: Fixed,
    ) {
        let hit = crate::game::Hit::spell_damage(
            Some(caster),
            Some(dotaoss_proto::Inflictor::Ability(ability)),
            target,
            amount,
            Dk::Magical,
        );
        self.hits.push_back(hit);
    }

    fn pulse_dying_light(&mut self, caster: Entity, snapshot: DyingLightSnapshot, interval: u32) {
        let Some(pos) = self.pos(caster) else { return };
        let elapsed = self.tick.saturating_sub(snapshot.since);
        let regen = i64::from(snapshot.regen_per_tick.raw) * i64::from(elapsed);
        let missing = Fixed {
            raw: (i64::from(snapshot.missing_hp.raw) - regen).clamp(0, i64::from(i32::MAX)) as i32,
        };
        if missing == Fixed::ZERO {
            return;
        }
        let data = &PHOENIX_DYING_LIGHT_V;
        let radius = self.lv_int(caster, &data.radius, 0);
        let percent = self.lv(caster, &data.damage_pct, 0).0;
        let damage = scale_hp(missing, percent, interval, r::TICKS_PER_SECOND);
        for victim in self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true) {
            let debuff = Mk::state(Ef::DYING_LIGHT_DEBUFF, ModFlags::NONE);
            self.apply_ability_mod(
                victim,
                debuff,
                Some(caster),
                Ab::DYING_LIGHT,
                Some(interval + 1),
            );
            if damage > Fixed::ZERO {
                self.push_fractional_spell_hit(caster, Ab::DYING_LIGHT, victim, damage);
            }
        }
    }

    fn apply_icarus_dive_burns(&mut self, i: usize, caster: Entity, lvl: usize, pos: Vec2) {
        let d = &PHOENIX_ICARUS_DIVE_V;
        let hit_r = self.lv_int(caster, &d.hit_radius, lvl);
        let burn_dur = self.lv_ticks(caster, &d.burn_duration, lvl);
        let dps = self.lv_int(caster, &d.damage_per_second, lvl);
        let tick_iv = self.lv_ticks(caster, &d.burn_tick_interval, lvl).max(1) as u16;
        let per_beat = (dps * i32::from(tick_iv)) / (r::TICKS_PER_SECOND as i32);
        let enemies = self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(hit_r), true);
        for v in enemies {
            if self.phoenix.dives[i].hit.len() >= MAX_DIVE_HITS
                || self.phoenix.dives[i].hit.contains(&v)
            {
                continue;
            }
            self.phoenix.dives[i].hit.push(v);
            let burn = Mk::periodic(
                Ef::ICARUS_DIVE_BURN,
                period_of(tick_iv),
                per_beat.max(1),
                Dk::Magical,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::of(
                    self.laid_stat(Ef::ICARUS_DIVE_BURN, caster, lvl).delta,
                ),
                ModFlags::NONE,
            );
            self.apply_ability_mod(v, burn, Some(caster), Ab::ICARUS_DIVE, Some(burn_dur));
        }
    }

    fn tick_phoenix_dives(&mut self) {
        if self.phoenix.dives.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        for i in 0..self.phoenix.dives.len() {
            if !self.phoenix.dives[i].swapped {
                let c = self.phoenix.dives[i].caster;
                let cd = self.swap_ability_slot_in(c, Ab::ICARUS_DIVE, Ab::ICARUS_DIVE_STOP);
                self.phoenix.dives[i].swapped = true;
                self.phoenix.dives[i].cd_end_tick = cd;
            }
            let (caster, lvl, origin, axis, perp, elapsed, total) = {
                let d = &mut self.phoenix.dives[i];
                d.elapsed = d.elapsed.saturating_add(1);
                (
                    d.caster, d.lvl, d.origin, d.axis, d.perp, d.elapsed, d.total,
                )
            };
            if !self.alive(caster) || self.controlled(caster, Control::Stun) {
                finished.push(caster);
                continue;
            }
            let brads = ((u32::from(elapsed) * 65536) / u32::from(total.max(1))) as u16;
            let trig = point_ahead(Vec2::ZERO, Angle { brads }, Fixed::from_int(1000));
            let f_num = 1000 - trig.x.to_int();
            let s_num = trig.y.to_int();
            let nx = origin.x.to_int()
                + (axis.x.to_int() * f_num) / 2000
                + (perp.x.to_int() * s_num) / 1000;
            let ny = origin.y.to_int()
                + (axis.y.to_int() * f_num) / 2000
                + (perp.y.to_int() * s_num) / 1000;
            let next_pos = Vec2::from_ints(nx, ny);
            let prev_pos = self.pos(caster).unwrap_or(origin);
            if let Some(tr) = self.transform.get_mut(caster) {
                tr.step_to(next_pos);
                if next_pos != prev_pos {
                    tr.facing = facing_towards(prev_pos, next_pos);
                }
            }
            let hit_r = self.lv_int(caster, &PHOENIX_ICARUS_DIVE_V.hit_radius, lvl);
            self.fell_trees_along(prev_pos, next_pos, hit_r, caster);
            self.apply_icarus_dive_burns(i, caster, lvl, next_pos);
            if elapsed >= total {
                finished.push(caster);
            }
        }
        for caster in finished {
            self.end_icarus_dive(caster);
        }
    }

    fn explode_fire_spirit(&mut self, p: FireSpiritProjectile) {
        let d = &PHOENIX_LAUNCH_FIRE_SPIRIT_V;
        let radius = self.lv_int(p.caster, &d.radius, p.lvl);
        if let Some(side) = self.team.get(p.caster).copied() {
            self.add_fow_viewer(side, p.target, radius, r::TICKS_PER_SECOND);
        }
        let dur = self.lv_ticks(p.caster, &d.duration, p.lvl);
        let dps = self.lv_int(p.caster, &d.damage_per_second, p.lvl);
        let tick_iv = self.lv_ticks(p.caster, &d.tick_interval, p.lvl).max(1) as u16;
        let per_beat = (dps * i32::from(tick_iv)) / (r::TICKS_PER_SECOND as i32);
        let enemies =
            self.enemy_area_targets(p.caster, p.target, crate::game::Radius::aoe(radius), true);
        for v in enemies {
            let burn = Mk::periodic(
                Ef::FIRE_SPIRIT_BURN,
                period_of(tick_iv),
                per_beat.max(1),
                Dk::Magical,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::of(
                    self.laid_stat(Ef::FIRE_SPIRIT_BURN, p.caster, p.lvl).delta,
                ),
                ModFlags::NONE,
            );
            self.apply_ability_mod(v, burn, Some(p.caster), Ab::LAUNCH_FIRE_SPIRIT, Some(dur));
        }
    }

    fn tick_phoenix_spirits(&mut self) {
        if self.phoenix.spirits.is_empty() && self.phoenix.projectiles.is_empty() {
            return;
        }
        for i in 0..self.phoenix.spirits.len() {
            if !self.phoenix.spirits[i].swapped {
                let c = self.phoenix.spirits[i].caster;
                let cd = self.swap_ability_slot_in(c, Ab::FIRE_SPIRITS, Ab::LAUNCH_FIRE_SPIRIT);
                self.phoenix.spirits[i].swapped = true;
                self.phoenix.spirits[i].cd_end_tick = cd;
            }
        }
        let mut expired = Vec::new();
        for i in 0..self.phoenix.spirits.len() {
            self.phoenix.spirits[i].ticks_left =
                self.phoenix.spirits[i].ticks_left.saturating_sub(1);
            let c = self.phoenix.spirits[i].caster;
            if self.phoenix.spirits[i].ticks_left == 0 || !self.alive(c) {
                expired.push(c);
            }
        }
        for caster in expired {
            self.end_fire_spirits(caster, RemovalReason::Expired);
        }
        let mut landed = Vec::new();
        let mut i = 0;
        while i < self.phoenix.projectiles.len() {
            let next = {
                let p = &mut self.phoenix.projectiles[i];
                p.pos = move_towards(p.pos, p.target, p.speed_per_tick);
                (p.pos, p.target, p.body)
            };
            if let Some(body) = next.2 {
                self.move_linear_flight(body, next.0);
            }
            if next.0 == next.1 {
                landed.push(self.phoenix.projectiles.swap_remove(i));
            } else {
                i += 1;
            }
        }
        for p in landed {
            self.finish_fire_spirit_flight(&p, dotaoss_proto::FlightEnd::Impact);
            self.explode_fire_spirit(p);
        }
    }

    fn collect_sun_ray_targets(
        &self,
        caster: Entity,
        origin: Vec2,
        end: Vec2,
        radius: Fixed,
    ) -> Vec<(Entity, bool, Fixed)> {
        let my_team = self.team.get(caster).copied();
        self.entities
            .iter()
            .filter_map(|e| {
                if e == caster || !self.alive(e) || self.is_out_of_world(e) {
                    return None;
                }
                let kind = self.kind.get(e).copied()?;
                if dotaoss_core::kind_def(kind).structure
                    || kind == UnitKind::Ward
                    || kind == UnitKind::Courier
                {
                    return None;
                }
                let ep = self.pos(e)?;
                if dotaoss_core::segment_distance_squared(ep, origin, end) > radius.squared_raw() {
                    return None;
                }
                let is_ally = self.team.get(e).copied() == my_team;
                let max_hp = self.stats.get(e).map_or(Fixed::ZERO, |s| s.max_hp);
                Some((e, is_ally, max_hp))
            })
            .collect()
    }

    fn sun_ray_dose(&self, ray: SunRayState, ally: bool, max_hp: Fixed, interval: u32) -> Fixed {
        let (base, pct) = if ally {
            (
                &PHOENIX_SUN_RAY_V.base_heal,
                &PHOENIX_SUN_RAY_V.hp_perc_heal,
            )
        } else {
            (
                &PHOENIX_SUN_RAY_V.base_damage,
                &PHOENIX_SUN_RAY_V.hp_perc_damage,
            )
        };
        let base = self.lv_int(ray.caster, base, ray.lvl);
        let pct = self.lv(ray.caster, pct, ray.lvl).0;
        let raw_per_second = i64::from(Fixed::from_int(base).raw) * PERCENT_MILLI
            + i64::from(max_hp.raw) * i64::from(pct);
        let total = i64::from(ray.total.max(1));
        let raw = raw_per_second * i64::from(interval) * (total + i64::from(ray.elapsed))
            / (PERCENT_MILLI * i64::from(r::TICKS_PER_SECOND) * total);
        Fixed { raw: raw as i32 }
    }

    fn pulse_sun_ray_beam(&mut self, ray: SunRayState, in_nova: bool, interval: u32) {
        let Some(origin) = self.pos(ray.caster) else {
            return;
        };
        if !in_nova {
            let percent = self
                .lv(
                    ray.caster,
                    &PHOENIX_SUN_RAY_V.hp_cost_perc_per_second,
                    ray.lvl,
                )
                .0;
            self.pay_current_hp_pct(
                ray.caster,
                Inflictor::Ability(Ab::SUN_RAY),
                (
                    percent * interval as i32,
                    PERCENT_MILLI as i32 * r::TICKS_PER_SECOND as i32,
                ),
                true,
            );
        }
        let beam_len = PHOENIX_SUN_RAY.cast_range.first().copied().unwrap_or(1200);
        let radius = self.ability_reach(
            ray.caster,
            Ab::SUN_RAY,
            self.lv_int(ray.caster, &PHOENIX_SUN_RAY_V.radius, ray.lvl),
        );
        let end = point_ahead(origin, ray.facing, Fixed::from_int(beam_len));
        for (target, ally, max_hp) in self.collect_sun_ray_targets(ray.caster, origin, end, radius)
        {
            let amount = self.sun_ray_dose(ray, ally, max_hp, interval);
            if ally {
                self.heal_from_ability(ray.caster, target, Ab::SUN_RAY, amount);
            } else if amount > Fixed::ZERO {
                self.push_fractional_spell_hit(ray.caster, Ab::SUN_RAY, target, amount);
            }
        }
    }

    fn steer_and_move_sun_ray(&mut self, i: usize, ray: SunRayState, in_nova: bool) -> Angle {
        let d = &PHOENIX_SUN_RAY_V;
        let mut cur_facing = ray.facing;
        if let Some(UnitOrder::Move { pos: aim }) = self.orders.get(ray.caster).map(|o| o.current)
            && let Some(pos) = self.pos(ray.caster)
            && aim != pos
        {
            let turn_deg = self.lv_int(ray.caster, &d.turn_rate, ray.lvl).max(1);
            let rate = ((turn_deg * 65536) / (360 * r::TICKS_PER_SECOND as i32)).max(1) as u16;
            cur_facing = turn_towards(cur_facing, facing_towards(pos, aim), rate);
            self.phoenix.rays[i].facing = cur_facing;
            if let Some(tr) = self.transform.get_mut(ray.caster) {
                tr.facing = cur_facing;
            }
        }
        if ray.moving
            && !self.drafted_kits.enabled
            && !in_nova
            && !self.rooted(ray.caster)
            && self.carried_level(ray.caster, Ab::SUN_RAY_TOGGLE_MOVE) > 0
        {
            let speed = self
                .lv_int(ray.caster, &d.forward_move_speed, ray.lvl)
                .max(1);
            let step = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
            if let Some(pos) = self.pos(ray.caster) {
                let next = dotaoss_core::clamp_to_map(point_ahead(pos, cur_facing, step));
                if let Some(tr) = self.transform.get_mut(ray.caster) {
                    tr.step_to(next);
                    self.phoenix.rays[i].moved |= next != pos;
                }
                self.forget_walk(ray.caster);
            }
        }
        cur_facing
    }

    fn tick_phoenix_rays(&mut self) {
        if self.phoenix.rays.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        for i in 0..self.phoenix.rays.len() {
            if !self.phoenix.rays[i].swapped {
                let c = self.phoenix.rays[i].caster;
                let cd = self.swap_ability_slot_in(c, Ab::SUN_RAY, Ab::SUN_RAY_STOP);
                self.phoenix.rays[i].swapped = true;
                self.phoenix.rays[i].cd_end_tick = cd;
            }
            let state = self.phoenix.rays[i];
            let interval = self
                .lv_ticks(state.caster, &PHOENIX_SUN_RAY_V.tick_interval, state.lvl)
                .max(1);
            let (ray, fire_beat) = {
                let r = &mut self.phoenix.rays[i];
                r.elapsed = r.elapsed.saturating_add(1);
                r.tick_acc = r.tick_acc.saturating_add(1);
                let fire = u32::from(r.tick_acc) >= interval;
                if fire {
                    r.tick_acc = 0;
                }
                (*r, fire)
            };
            let in_nova = self.is_phoenix_in_supernova(ray.caster);
            if !self.alive(ray.caster)
                || self.is_cycloned(ray.caster)
                || (!in_nova
                    && (self.controlled(ray.caster, Control::Stun)
                        || self.silenced(ray.caster)
                        || self.hexed(ray.caster)))
            {
                finished.push(ray.caster);
                continue;
            }
            let cur_facing = self.steer_and_move_sun_ray(i, ray, in_nova);
            if fire_beat {
                let mut cur = ray;
                cur.facing = cur_facing;
                self.pulse_sun_ray_beam(cur, in_nova, interval);
            }
            if ray.elapsed >= ray.total {
                finished.push(ray.caster);
            }
        }
        for caster in finished {
            self.end_sun_ray(caster);
        }
    }

    fn pulse_supernova_burn(&mut self, nova: SupernovaState, tick_iv: u16) {
        let d = &PHOENIX_SUPERNOVA_V;
        let radius = self.lv_int(nova.caster, &d.aura_radius, nova.lvl);
        let dps = self.lv_int(nova.caster, &d.damage_per_sec, nova.lvl);
        let beat_dmg = (dps * i32::from(tick_iv)) / (r::TICKS_PER_SECOND as i32);
        let enemies = self.enemy_area_targets(
            nova.caster,
            nova.pos,
            crate::game::Radius::aoe(radius),
            true,
        );
        for v in enemies {
            let debuff = Mk::state(Ef::PHOENIX_SUN_DEBUFF, ModFlags::NONE);
            self.apply_ability_mod(v, debuff, Some(nova.caster), Ab::SUPERNOVA, Some(15));
            if beat_dmg > 0 {
                self.push_spell_hit(Some(nova.caster), Ab::SUPERNOVA, v, beat_dmg, Dk::Magical);
            }
        }
    }

    fn tick_phoenix_novas(&mut self) {
        if self.phoenix.novas.is_empty() {
            return;
        }
        let d = &PHOENIX_SUPERNOVA_V;
        let mut resolved = Vec::new();
        let mut i = 0;
        while i < self.phoenix.novas.len() {
            let nova = self.phoenix.novas[i];
            if !self.alive(nova.sun) {
                resolved.push((self.phoenix.novas.remove(i), false));
                continue;
            }
            if !nova.mana_restored {
                self.phoenix.novas[i].mana_restored = true;
                // Dota 7.42a build 6997: Supernova restores full mana upon entering the Egg.
                if let (Some(stats), Some(mana)) =
                    (self.stats.get(nova.caster), self.mana.get_mut(nova.caster))
                {
                    mana.mana = stats.max_mana;
                }
            }
            self.phoenix.novas[i].ticks_left = nova.ticks_left.saturating_sub(1);
            self.phoenix.novas[i].pulse_acc = nova.pulse_acc.saturating_add(1);
            let tick_iv = self
                .lv_ticks(nova.caster, &d.tick_interval, nova.lvl)
                .max(1) as u16;
            if self.phoenix.novas[i].pulse_acc >= tick_iv {
                self.phoenix.novas[i].pulse_acc = 0;
                self.pulse_supernova_burn(nova, tick_iv);
            }
            if self.phoenix.novas[i].ticks_left == 0 {
                resolved.push((self.phoenix.novas.remove(i), true));
            } else {
                i += 1;
            }
        }
        for (nova, survived) in resolved {
            self.finish_supernova(nova, survived);
        }
    }

    pub(crate) fn remember_supernova_killer(&mut self, sun: Entity, killer: Option<Entity>) {
        if let Some(nova) = self.phoenix.novas.iter_mut().find(|nova| nova.sun == sun) {
            nova.killer = killer;
        }
    }

    fn release_supernova(&mut self, nova: SupernovaState) {
        if self.alive(nova.sun) {
            self.despawn(nova.sun);
        }
        for passenger in [Some(nova.caster), nova.ally].into_iter().flatten() {
            self.release_supernova_passenger(passenger, nova.pos);
        }
    }

    fn release_supernova_passenger(&mut self, passenger: Entity, pos: Vec2) {
        self.remove_modifiers_where(passenger, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::SUPERNOVA_HIDING
        });
        self.land_forced_move(passenger, pos);
        self.ensure_stats(passenger);
        self.settle_free_pathing_end(passenger, None);
    }

    fn finish_supernova(&mut self, nova: SupernovaState, survived: bool) {
        self.release_supernova(nova);
        if !survived {
            for passenger in [Some(nova.caster), nova.ally].into_iter().flatten() {
                self.kill_by_hp_removal_from(nova.killer, passenger, None);
            }
            return;
        }
        for passenger in [Some(nova.caster), nova.ally].into_iter().flatten() {
            self.rebirth_supernova_passenger(passenger);
        }
        let data = &PHOENIX_SUPERNOVA_V;
        let radius = self.lv_int(nova.caster, &data.aura_radius, nova.lvl);
        let stun_ticks = self.lv_ticks(nova.caster, &data.stun_duration, nova.lvl);
        for victim in self.enemy_area_targets(
            nova.caster,
            nova.pos,
            crate::game::Radius::aoe(radius),
            true,
        ) {
            self.apply_ability_mod(
                victim,
                Mk::Stunned,
                Some(nova.caster),
                Ab::SUPERNOVA,
                Some(stun_ticks),
            );
        }
    }

    fn rebirth_supernova_passenger(&mut self, passenger: Entity) {
        if !self.alive(passenger) {
            return;
        }
        if let (Some(stats), Some(health)) =
            (self.stats.get(passenger), self.health.get_mut(passenger))
        {
            health.hp = stats.max_hp;
        }
        if let (Some(stats), Some(mana)) = (self.stats.get(passenger), self.mana.get_mut(passenger))
        {
            mana.mana = stats.max_mana;
        }
        // The rebirth ends cooldowns and gives no charge back.
        if let Some(book) = self.abilities.get_mut(passenger) {
            for slot in &mut book.slots {
                let ultimate = dotaoss_core::ability_def(dotaoss_core::learn_group(slot.id))
                    .is_none_or(|def| def.ultimate);
                if slot.id != Ab::CEASELESS_DIRGE && !ultimate {
                    slot.cooldown = 0;
                }
            }
        }
        for spirit in self
            .phoenix
            .spirits
            .iter_mut()
            .filter(|state| state.caster == passenger)
        {
            spirit.cd_end_tick = 0;
        }
        for ray in self
            .phoenix
            .rays
            .iter_mut()
            .filter(|state| state.caster == passenger)
        {
            ray.cd_end_tick = 0;
        }
        self.refresh_rollup_cooldown(passenger);
    }

    /// Cleans up all Phoenix runtime state for `entity` on death, reincarnation, or `ResetHero`.
    #[inline(never)]
    pub(crate) fn teardown_phoenix(&mut self, entity: Entity, full: bool) {
        if let Some(d) = self.phoenix.dives.iter().find(|d| d.caster == entity) {
            let cd = d.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::ICARUS_DIVE_STOP, Ab::ICARUS_DIVE, cd);
        }
        if let Some(s) = self.phoenix.spirits.iter().find(|s| s.caster == entity) {
            let cd = s.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::LAUNCH_FIRE_SPIRIT, Ab::FIRE_SPIRITS, cd);
        }
        if let Some(r) = self.phoenix.rays.iter().find(|r| r.caster == entity) {
            let cd = r.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::SUN_RAY_STOP, Ab::SUN_RAY, cd);
        }
        self.phoenix.dives.retain(|d| d.caster != entity);
        self.phoenix.spirits.retain(|s| s.caster != entity);
        let mut dropped_projs = Vec::new();
        let mut p_idx = 0;
        while p_idx < self.phoenix.projectiles.len() {
            if self.phoenix.projectiles[p_idx].caster == entity {
                dropped_projs.push(self.phoenix.projectiles.swap_remove(p_idx));
            } else {
                p_idx += 1;
            }
        }
        for proj in dropped_projs {
            self.finish_fire_spirit_flight(&proj, dotaoss_proto::FlightEnd::Expired);
        }
        self.phoenix.rays.retain(|r| r.caster != entity);
        let mut orphaned = Vec::new();
        let mut index = 0;
        while index < self.phoenix.novas.len() {
            let nova = &mut self.phoenix.novas[index];
            if nova.caster == entity {
                orphaned.push(self.phoenix.novas.remove(index));
                continue;
            }
            if nova.ally == Some(entity) {
                nova.ally = None;
            }
            index += 1;
        }
        for nova in orphaned {
            if self.alive(nova.sun) {
                self.despawn(nova.sun);
            }
            if let Some(ally) = nova.ally {
                self.release_supernova_passenger(ally, nova.pos);
            }
        }
        if full && self.phoenix.novas.is_empty() && self.has_ability_slot(entity, Ab::SUPERNOVA) {
            self.phoenix.supernova_day_until = 0;
        }
    }
}

/// Whether `modifiers` holds an active Phoenix Sun Ray, which sets move speed to `0` in 7.42a.
pub(super) fn sun_ray_locks_move_speed(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::SUN_RAY))
}
