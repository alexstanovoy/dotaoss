//! Ancient Apparition (`npc_dota_hero_ancient_apparition`) abilities:
//! Cold Feet, Ice Vortex, Chilling Touch, Bone Chill (innate), Ice Blast, and Ice Blast Release.

use bota_core::heroes::ancient_apparition::data::{
    ANCIENT_APPARITION_BONE_CHILL, ANCIENT_APPARITION_CHILLING_TOUCH, ANCIENT_APPARITION_COLD_FEET,
    ANCIENT_APPARITION_ICE_BLAST, ANCIENT_APPARITION_ICE_VORTEX,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64, kind_def,
    move_towards, per_tick, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{AbilityBook, Hit, HitEffect, Landed, Modifier, RemovalReason, World};

use super::cast_helpers::unit_dir_or_facing;

const MAX_ICE_VORTICES: usize = 16;
const MAX_ICE_BLASTS: usize = 16;
const COLD_FEET_TICK_INTERVAL: u32 = 15; // 0.5s
const ICE_VORTEX_TICK_INTERVAL: u16 = 15; // 0.5s
const ICE_VORTEX_LINGER_TICKS: u32 = 15; // 0.5s
const ICE_BLAST_DOT_INTERVAL: u32 = 30; // 1.0s
const BONE_CHILL_MAX_STACKS: u16 = 200;

/// Active Ice Blast tracer travelling globally until released or hitting the map edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IceBlastTracer {
    pub owner: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub ticks_traveled: u32,
    pub radius_min: i32,
    pub radius_grow: i32,
    pub radius_max: i32,
    pub path_radius: i32,
    pub frostbite_ticks: u32,
    pub kill_pct: u8,
    pub dps: u16,
    pub impact_dmg: i32,
    pub shard_stun_ticks: u32,
    pub sight_radius: i32,
    pub damage_amp_bp: i32,
}

state_hash!(IceBlastTracer {
    owner,
    team,
    origin,
    pos,
    dir,
    speed_per_tick,
    ticks_traveled,
    radius_min,
    radius_grow,
    radius_max,
    path_radius,
    frostbite_ticks,
    kill_pct,
    dps,
    impact_dmg,
    shard_stun_ticks,
    sight_radius,
    damage_amp_bp
});

/// Released Ice Blast hail projectile flying from launch origin to the tracer's release position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IceBlastHail {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub explosion_radius: i32,
    pub path_radius: i32,
    pub frostbite_ticks: u32,
    pub kill_pct: u8,
    pub dps: u16,
    pub impact_dmg: i32,
    pub shard_stun_ticks: u32,
    pub sight_radius: i32,
    pub damage_amp_bp: i32,
    pub path_hit: Vec<Entity>,
}

state_hash!(IceBlastHail {
    owner,
    team,
    pos,
    target_pos,
    speed_per_tick,
    explosion_radius,
    path_radius,
    frostbite_ticks,
    kill_pct,
    dps,
    impact_dmg,
    shard_stun_ticks,
    sight_radius,
    damage_amp_bp,
    path_hit
});

/// Active Ice Vortex ground zone slowing, dragging, damaging, and reducing enemy Magic Resistance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IceVortexZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub drag_speed_per_tick: Fixed,
    pub slow_pct: i16,
    pub mr_pct: i16,
    pub vision_radius: i32,
    pub dps: i32,
    pub remaining_ticks: u32,
    pub next_dmg_in: u16,
    pub damage_amp_bp: i32,
}

state_hash!(IceVortexZone {
    owner,
    team,
    center,
    radius,
    drag_speed_per_tick,
    slow_pct,
    mr_pct,
    vision_radius,
    dps,
    remaining_ticks,
    next_dmg_in,
    damage_amp_bp
});

/// Match-scoped Ancient Apparition runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AncientApparitionState {
    pub tracers: Vec<IceBlastTracer>,
    pub hails: Vec<IceBlastHail>,
    pub vortices: Vec<IceVortexZone>,
}

impl StateHash for AncientApparitionState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.tracers.is_empty() || !self.hails.is_empty() || !self.vortices.is_empty() {
            fnv.u8(0x8c);
            self.tracers.state_hash(fnv);
            self.hails.state_hash(fnv);
            self.vortices.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for AncientApparitionState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        let owner = Entity::high();
        let team = Team::high();
        let origin = Vec2::high();
        let pos = origin + Vec2::from_ints(50, 0);
        Self {
            tracers: vec![IceBlastTracer {
                owner,
                team,
                origin,
                pos,
                dir: Vec2::from_ints(1, 0),
                speed_per_tick: Fixed::from_int(50),
                ticks_traveled: 1,
                radius_min: 300,
                radius_grow: 50,
                radius_max: 1000,
                path_radius: 300,
                frostbite_ticks: 300,
                kill_pct: 12,
                dps: 12,
                impact_dmg: 200,
                shard_stun_ticks: 27,
                sight_radius: 500,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            hails: vec![IceBlastHail {
                owner,
                team,
                pos: origin,
                target_pos: pos,
                speed_per_tick: Fixed::from_int(50),
                explosion_radius: 302,
                path_radius: 300,
                frostbite_ticks: 300,
                kill_pct: 12,
                dps: 12,
                impact_dmg: 200,
                shard_stun_ticks: 27,
                sight_radius: 500,
                damage_amp_bp: rules::NOMINAL_BP,
                path_hit: vec![Entity::low()],
            }],
            vortices: vec![IceVortexZone {
                owner,
                team,
                center: pos,
                radius: 275,
                drag_speed_per_tick: Fixed::ONE,
                slow_pct: -25,
                mr_pct: -20,
                vision_radius: 260,
                dps: 40,
                remaining_ticks: 180,
                next_dmg_in: 15,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
        }
    }
}

pub(super) fn chilling_touch_bonus_range(book: Option<&AbilityBook>, level: u8) -> i32 {
    let value = ANCIENT_APPARITION_CHILLING_TOUCH.value("attack_range_bonus");
    let index = usize::from(level.saturating_sub(1));
    book.map_or_else(|| value.at(index), |book| book.talented(value, index))
        .int()
}

pub(super) fn chilling_touch_autocast_ready(
    book: &AbilityBook,
    mana: Fixed,
    mana_cost_rate: i32,
) -> Option<(u8, i32)> {
    let ability = Ab::CHILLING_TOUCH;
    let slot = book.slots.iter().find(|s| s.id == ability)?;
    if slot.level == 0 || !slot.auto_cast || slot.cooldown > 0 {
        return None;
    }
    let base = bota_core::ability_mana_cost(ability, slot.level);
    let cost = bota_core::cost_after(base, mana_cost_rate);
    (mana.to_int() >= cost).then_some((slot.level, cost))
}

#[derive(Default)]
struct DebuffTicks {
    broken_cold_feet: Vec<Entity>,
    freezes: Vec<(Entity, Option<Entity>, u32)>,
    dot_hits: Vec<Hit>,
    shatter_checks: Vec<Entity>,
}

impl World {
    /// Whether `unit` currently has an active Ice Blast tracer in flight.
    pub(crate) fn has_ice_blast_tracer(&self, unit: Entity) -> bool {
        self.ancient_apparition
            .tracers
            .iter()
            .any(|t| t.owner == unit)
    }

    /// Q — Cold Feet: applies a 4s Magical DoT + slow (+ L20L leash) debuff that freezes the
    /// target unless they move beyond `break_distance`. L25R turns it into a 450 AoE around the target.
    pub(crate) fn cast_cold_feet(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::COLD_FEET, (lvl + 1) as u8, false);
        let Some(cast) = self.validate_unit_cast(caster, Ab::COLD_FEET, target, Some(range), false)
        else {
            return false;
        };
        let on = cast.target;

        let dps = self
            .ab_int(
                caster,
                &ANCIENT_APPARITION_COLD_FEET,
                "damage_per_second",
                lvl,
            )
            .clamp(0, i32::from(u16::MAX)) as u16;
        let slow_pct = self
            .ab_int(caster, &ANCIENT_APPARITION_COLD_FEET, "movement_slow", lvl)
            .clamp(0, 100) as u8;
        let break_dist = self
            .ab_int(caster, &ANCIENT_APPARITION_COLD_FEET, "break_distance", lvl)
            .clamp(1, i32::from(u16::MAX)) as u16;
        let stun_ticks = self
            .ab_ticks(caster, &ANCIENT_APPARITION_COLD_FEET, "stun_duration", lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let leashed = self.ab_int(caster, &ANCIENT_APPARITION_COLD_FEET, "leash", lvl) > 0;
        let aoe = self.ab_int(caster, &ANCIENT_APPARITION_COLD_FEET, "area_of_effect", lvl);
        let duration = self
            .ab_ticks(
                caster,
                &ANCIENT_APPARITION_COLD_FEET,
                "AbilityDuration",
                lvl,
            )
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let victims = if aoe > 0 {
            self.enemies_in_radius(caster, cast.to, aoe, true)
        } else {
            vec![on]
        };

        for victim in victims {
            let Some(vpos) = self.pos(victim) else {
                continue;
            };
            self.apply_ability_mod(
                victim,
                Mk::ColdFeet {
                    origin_x: vpos.x.raw,
                    origin_y: vpos.y.raw,
                    break_dist,
                    dps,
                    slow_pct,
                    stun_ticks,
                    leashed,
                    since: self.tick,
                    damage_amp_bp: amp,
                },
                Some(caster),
                Ab::COLD_FEET,
                Some(duration),
            );
            self.refresh_stats_of(victim);
        }
        true
    }

    /// W — Ice Vortex: places a ground zone granting vision, reducing enemy Magic Resistance,
    /// slowing, dragging enemies toward center, and dealing Magical DoT.
    pub(crate) fn cast_ice_vortex(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::ICE_VORTEX, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &ANCIENT_APPARITION_ICE_VORTEX, "radius", lvl);
        let drag_speed = self
            .ab_int(caster, &ANCIENT_APPARITION_ICE_VORTEX, "drag_speed", lvl)
            .max(0);
        let slow_pct = self
            .ab_int(
                caster,
                &ANCIENT_APPARITION_ICE_VORTEX,
                "movement_speed_pct",
                lvl,
            )
            .clamp(-100, 0) as i16;
        let mr_pct = self
            .ab_int(
                caster,
                &ANCIENT_APPARITION_ICE_VORTEX,
                "spell_resist_pct",
                lvl,
            )
            .clamp(-100, 0) as i16;
        let vision_radius = self.ab_int(caster, &ANCIENT_APPARITION_ICE_VORTEX, "vision_aoe", lvl);
        let dps = self
            .ab_int(
                caster,
                &ANCIENT_APPARITION_ICE_VORTEX,
                "damage_per_second",
                lvl,
            )
            .max(0);
        let duration = self
            .ab_ticks(
                caster,
                &ANCIENT_APPARITION_ICE_VORTEX,
                "vortex_duration",
                lvl,
            )
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.ancient_apparition.vortices.len() >= MAX_ICE_VORTICES {
            self.ancient_apparition.vortices.remove(0);
        }
        self.ancient_apparition.vortices.push(IceVortexZone {
            owner: caster,
            team: side,
            center: to,
            radius,
            drag_speed_per_tick: per_tick(rules::units(drag_speed)),
            slow_pct,
            mr_pct,
            vision_radius,
            dps,
            remaining_ticks: duration,
            next_dmg_in: 1,
            damage_amp_bp: amp,
        });
        true
    }

    fn valid_chilling_touch_target(&self, on: Entity) -> bool {
        self.kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
    }

    /// Whether `unit` can add Chilling Touch to its next attack.
    fn chilling_touch_autocast_ready(&self, unit: Entity) -> Option<(u8, i32)> {
        if self.wears_illusion(unit) || self.silenced(unit) {
            return None;
        }
        chilling_touch_autocast_ready(
            self.abilities.get(unit)?,
            self.mana.get(unit)?.mana,
            self.mana_cost_rate_of(Some(unit)),
        )
    }

    /// E — Manual cast of Chilling Touch: launches an orb-empowered attack with bonus range.
    pub(crate) fn cast_chilling_touch(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let range = self.ability_cast_range(caster, Ab::CHILLING_TOUCH, (lvl + 1) as u8, false);
        let reach = rules::units(range + rules::CAST_RANGE_MOTION_BUFFER);
        if !self.alive(caster)
            || !self.attack_ready(caster)
            || self.disarmed(caster)
            || !self.foes(caster, on)
            || !self.can_see_of(caster, on)
            || !self.valid_chilling_touch_target(on)
            || self.attack_immune(on)
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.out_of_world || s.invulnerable)
            || !self.open_to_attack_from(caster, on)
            || !self.within_reach(caster, on, reach)
        {
            return false;
        }
        let cooldown = self.attack_cycle_beats(caster);
        if let Some(action) = self.action.get_mut(caster) {
            action.attack_cooldown = cooldown;
        }
        self.launch_orb_attack(caster, on, HitEffect::ChillingTouch { level: lvl as u8 });
        true
    }

    /// Consumes autocast Chilling Touch mana & cooldown on a normal swing if enabled and ready.
    pub(crate) fn maybe_consume_chilling_touch(&mut self, by: Entity, on: Entity) -> HitEffect {
        let Some((lvl, cost)) = self.chilling_touch_autocast_ready(by) else {
            return HitEffect::None;
        };
        if !self.foes(by, on) || !self.valid_chilling_touch_target(on) {
            return HitEffect::None;
        }
        if let Some(m) = self.mana.get_mut(by) {
            m.mana = (m.mana - Fixed::from_int(cost)).max(Fixed::ZERO);
        }
        let cd = self.ability_cooldown(by, Ab::CHILLING_TOUCH, lvl);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::CHILLING_TOUCH)
        {
            slot.cooldown = cd;
        }
        HitEffect::ChillingTouch { level: lvl - 1 }
    }

    /// Hooks into `land_strikes`: applies Chilling Touch bonus Magical damage and 100% slow
    /// (only when the attack lands; missed attacks never trigger this).
    pub(crate) fn on_attack_landed_ancient_apparition(
        &mut self,
        by: Entity,
        on: Entity,
        fx: HitEffect,
    ) {
        let HitEffect::ChillingTouch { level } = fx else {
            return;
        };
        if !self.alive(on) || !self.valid_chilling_touch_target(on) {
            return;
        }
        let lvl = usize::from(level);
        let dmg = self.ab_int(by, &ANCIENT_APPARITION_CHILLING_TOUCH, "damage", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);
        if dmg > 0 {
            self.push_spell_hit(Some(by), Ab::CHILLING_TOUCH, on, dmg, Dk::Magical, amp);
        }
        if self.alive(on) && !self.is_debuff_immune(on) {
            let slow = self
                .ab_int(by, &ANCIENT_APPARITION_CHILLING_TOUCH, "slow", lvl)
                .clamp(0, 100) as i16;
            let slow_ticks = self
                .ab_ticks(by, &ANCIENT_APPARITION_CHILLING_TOUCH, "slow_duration", lvl)
                .max(1);
            self.apply_ability_mod(
                on,
                Mk::StatMod {
                    effect: Ef::CHILLING_TOUCH_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -slow,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(by),
                Ab::CHILLING_TOUCH,
                Some(slow_ticks),
            );
            self.refresh_stats_of(on);
        }
    }

    /// R — Ice Blast: launches a global tracer toward `target`. Casting `ICE_BLAST_RELEASE`
    /// launches the hail projectile to the tracer's current location.
    pub(crate) fn cast_ice_blast(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::ICE_BLAST, target, Some(0))
        else {
            return false;
        };
        let blast = &ANCIENT_APPARITION_ICE_BLAST;
        let number = |key| self.ab_int(caster, blast, key, lvl);
        let tracer = IceBlastTracer {
            owner: caster,
            team: side,
            origin: from,
            pos: from,
            dir: unit_dir_or_facing(from, to, self.facing_of(caster)),
            speed_per_tick: per_tick(rules::units(number("speed").max(1))),
            ticks_traveled: 0,
            radius_min: number("radius_min"),
            radius_grow: number("radius_grow"),
            radius_max: number("radius_max"),
            path_radius: number("path_radius"),
            frostbite_ticks: self
                .ab_ticks(caster, blast, "frostbite_duration", lvl)
                .max(1),
            kill_pct: number("kill_pct").clamp(0, 100) as u8,
            dps: number("damage_per_second").clamp(0, i32::from(u16::MAX)) as u16,
            impact_dmg: number("AbilityDamage"),
            shard_stun_ticks: self.ice_blast_shard_stun(caster, lvl),
            sight_radius: number("target_sight_radius"),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        };
        let tracers = &mut self.ancient_apparition.tracers;
        tracers.retain(|t| t.owner != caster);
        if tracers.len() >= MAX_ICE_BLASTS {
            tracers.remove(0);
        }
        tracers.push(tracer);
        true
    }

    fn ice_blast_shard_stun(&self, caster: Entity, level: usize) -> u32 {
        let percent = self.ab_int(
            caster,
            &ANCIENT_APPARITION_ICE_BLAST,
            "cold_feet_stun_duration_pct",
            level,
        );
        let cold_feet_level = self.carried_level(caster, Ab::COLD_FEET);
        if percent <= 0 || cold_feet_level == 0 {
            return 0;
        }
        let stun = self.ab_ticks(
            caster,
            &ANCIENT_APPARITION_COLD_FEET,
            "stun_duration",
            usize::from(cold_feet_level - 1),
        );
        (i64::from(stun) * i64::from(percent) / 100).max(1) as u32
    }

    /// Sub-ability — Ice Blast Release: launches the hail projectile to the active tracer's position.
    pub(crate) fn cast_ice_blast_release(&mut self, caster: Entity) -> bool {
        let Some(idx) = self
            .ancient_apparition
            .tracers
            .iter()
            .position(|t| t.owner == caster)
        else {
            return false;
        };
        let tracer = self.ancient_apparition.tracers.remove(idx);
        self.launch_ice_blast_hail(tracer);
        true
    }

    fn launch_ice_blast_hail(&mut self, tracer: IceBlastTracer) {
        let travel_secs_milli =
            i64::from(tracer.ticks_traveled) * 1000 / i64::from(rules::TICKS_PER_SECOND);
        let grown =
            tracer.radius_min + (travel_secs_milli * i64::from(tracer.radius_grow) / 1000) as i32;
        let explosion_radius = grown.clamp(tracer.radius_min, tracer.radius_max);
        let dist =
            (isqrt64(tracer.origin.distance_squared(tracer.pos)) >> Fixed::FRAC_BITS).max(1) as i32;
        // Dota 2 hail projectile speed: at least 750 u/s, arrives in at most 2.0s.
        let hail_speed = (dist / 2).max(750);
        if self.ancient_apparition.hails.len() >= MAX_ICE_BLASTS {
            self.ancient_apparition.hails.remove(0);
        }
        self.ancient_apparition.hails.push(IceBlastHail {
            owner: tracer.owner,
            team: tracer.team,
            pos: tracer.origin,
            target_pos: tracer.pos,
            speed_per_tick: per_tick(rules::units(hail_speed)),
            explosion_radius,
            path_radius: tracer.path_radius,
            frostbite_ticks: tracer.frostbite_ticks,
            kill_pct: tracer.kill_pct,
            dps: tracer.dps,
            impact_dmg: tracer.impact_dmg,
            shard_stun_ticks: tracer.shard_stun_ticks,
            sight_radius: tracer.sight_radius,
            damage_amp_bp: tracer.damage_amp_bp,
            path_hit: Vec::new(),
        });
    }

    /// Per-tick Ancient Apparition update: tracers, hail projectiles, Ice Vortices, Cold Feet,
    /// and Ice Blast Frostbitten DoT/shatter.
    pub(crate) fn tick_ancient_apparition(&mut self) {
        self.tick_ice_blast_tracers();
        self.tick_ice_blast_hails();
        self.tick_ice_vortices();
        self.tick_cold_feet_and_frostbite();
    }

    fn tick_ice_blast_tracers(&mut self) {
        if self.ancient_apparition.tracers.is_empty() {
            return;
        }
        let tracers = std::mem::take(&mut self.ancient_apparition.tracers);
        let mut kept = Vec::with_capacity(tracers.len());
        let mut auto_release = Vec::new();
        for mut tr in tracers {
            let prev = tr.pos;
            let raw_next = Vec2 {
                x: Fixed {
                    raw: prev.x.raw
                        + ((i64::from(tr.dir.x.raw) * i64::from(tr.speed_per_tick.raw))
                            >> Fixed::FRAC_BITS) as i32,
                },
                y: Fixed {
                    raw: prev.y.raw
                        + ((i64::from(tr.dir.y.raw) * i64::from(tr.speed_per_tick.raw))
                            >> Fixed::FRAC_BITS) as i32,
                },
            };
            let clamped = clamp_to_map(raw_next);
            tr.pos = clamped;
            tr.ticks_traveled = tr.ticks_traveled.saturating_add(1);
            let vis_r = self.widened_of(tr.owner, tr.sight_radius).to_int();
            if vis_r > 0 {
                self.add_fow_viewer(tr.team, clamped, vis_r, 2);
            }
            if clamped != raw_next {
                auto_release.push(tr);
            } else {
                kept.push(tr);
            }
        }
        self.ancient_apparition.tracers = kept;
        for tr in auto_release {
            self.launch_ice_blast_hail(tr);
        }
    }

    fn tick_ice_blast_hails(&mut self) {
        if self.ancient_apparition.hails.is_empty() {
            return;
        }
        let hails = std::mem::take(&mut self.ancient_apparition.hails);
        let mut kept = Vec::with_capacity(hails.len());
        for mut hail in hails {
            let prev = hail.pos;
            let next = move_towards(prev, hail.target_pos, hail.speed_per_tick);
            hail.pos = next;
            let vis_r = self.widened_of(hail.owner, hail.sight_radius).to_int();
            if vis_r > 0 {
                self.add_fow_viewer(hail.team, next, vis_r, 2);
            }
            // Apply Frostbitten to enemies along the hail's flight path (pierces BKB).
            let path_reach = self.widened_of(hail.owner, hail.path_radius);
            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if hail.path_hit.contains(&other) || !self.valid_area_enemy(hail.team, other, true)
                {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                if segment_distance_squared(vpos, prev, next) <= (path_reach + hull).squared_raw() {
                    hail.path_hit.push(other);
                    self.apply_ice_blast_debuff(&hail, other);
                }
            }
            self.recycle_entity_snapshot(candidates);

            if next == hail.target_pos {
                self.detonate_ice_blast(&hail);
            } else {
                kept.push(hail);
            }
        }
        self.ancient_apparition.hails = kept;
    }

    fn apply_ice_blast_debuff(&mut self, hail: &IceBlastHail, victim: Entity) {
        self.apply_ability_mod(
            victim,
            Mk::IceBlast {
                dps: hail.dps,
                kill_pct: hail.kill_pct,
                since: self.tick,
                damage_amp_bp: hail.damage_amp_bp,
            },
            Some(hail.owner),
            Ab::ICE_BLAST,
            Some(hail.frostbite_ticks),
        );
        self.refresh_stats_of(victim);
        self.try_shatter_unit(victim);
    }

    fn detonate_ice_blast(&mut self, hail: &IceBlastHail) {
        let vis_r = self.widened_of(hail.owner, hail.sight_radius).to_int();
        if vis_r > 0 {
            self.add_fow_viewer(hail.team, hail.target_pos, vis_r, 120);
        }
        let victims =
            self.enemies_in_radius(hail.owner, hail.target_pos, hail.explosion_radius, true);
        for victim in victims {
            self.apply_ice_blast_debuff(hail, victim);
            if hail.impact_dmg > 0 {
                self.hits.push_back(
                    Hit::spell(
                        Some(hail.owner),
                        Some(Inflictor::Ability(Ab::ICE_BLAST)),
                        victim,
                        hail.impact_dmg,
                        Dk::Magical,
                        hail.damage_amp_bp,
                    )
                    .with_pierces_immunity(true),
                );
            }
            if hail.shard_stun_ticks > 0 && self.alive(victim) && !self.is_debuff_immune(victim) {
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::COLD_FEET_FREEZE,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(hail.owner),
                    Ab::COLD_FEET,
                    Some(hail.shard_stun_ticks),
                );
                self.refresh_stats_of(victim);
            }
        }
    }

    fn tick_ice_vortices(&mut self) {
        if self.ancient_apparition.vortices.is_empty() {
            return;
        }
        let mut vortices = std::mem::take(&mut self.ancient_apparition.vortices);
        let mut kept = Vec::with_capacity(vortices.len());
        for mut vz in vortices.drain(..) {
            if vz.remaining_ticks == 0 {
                continue;
            }
            let vis_r = self.widened_of(vz.owner, vz.vision_radius).to_int();
            if vis_r > 0 {
                self.add_fow_viewer(vz.team, vz.center, vis_r, 2);
            }
            let do_dmg = if vz.next_dmg_in <= 1 {
                vz.next_dmg_in = ICE_VORTEX_TICK_INTERVAL;
                true
            } else {
                vz.next_dmg_in -= 1;
                false
            };
            let victims = self.enemies_in_radius(vz.owner, vz.center, vz.radius, true);
            let pulse_dmg = (vz.dps * i32::from(ICE_VORTEX_TICK_INTERVAL)
                / rules::TICKS_PER_SECOND as i32)
                .max(i32::from(vz.dps > 0));
            for victim in victims {
                if do_dmg && pulse_dmg > 0 {
                    self.push_spell_hit(
                        Some(vz.owner),
                        Ab::ICE_VORTEX,
                        victim,
                        pulse_dmg,
                        Dk::Magical,
                        vz.damage_amp_bp,
                    );
                }
                self.apply_ice_vortex_debuff(victim, &vz);
            }
            vz.remaining_ticks -= 1;
            if vz.remaining_ticks > 0 {
                kept.push(vz);
            }
        }
        self.ancient_apparition.vortices = kept;
    }

    fn apply_ice_vortex_debuff(&mut self, victim: Entity, vortex: &IceVortexZone) {
        if self.is_debuff_immune(victim) {
            return;
        }
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::ICE_VORTEX,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: vortex.slow_pct,
                    magic_resist_pct: vortex.mr_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(vortex.owner),
            Ab::ICE_VORTEX,
            Some(ICE_VORTEX_LINGER_TICKS),
        );
        if vortex.drag_speed_per_tick > Fixed::ZERO
            && !self.rooted(victim)
            && !self.stats.get(victim).is_some_and(|s| s.forced_move_immune)
            && let Some(at) = self.pos(victim)
            && at != vortex.center
        {
            let pulled = move_towards(at, vortex.center, vortex.drag_speed_per_tick);
            if self.landing_clear(victim, pulled)
                && let Some(transform) = self.transform.get_mut(victim)
            {
                transform.pos = pulled;
            }
        }
    }

    fn tick_cold_feet_and_frostbite(&mut self) {
        let mut ticks = DebuffTicks::default();
        for target in self.entities.iter().filter(|&unit| self.alive(unit)) {
            if let Some(modifiers) = self.modifiers.get(target) {
                let pos = self.pos(target);
                for held in modifiers.active() {
                    self.collect_debuff_tick(target, pos, held, &mut ticks);
                }
            }
        }
        for target in ticks.broken_cold_feet {
            self.remove_modifiers_where(target, RemovalReason::Consumed, |held| {
                matches!(held.kind, Mk::ColdFeet { .. })
            });
            self.refresh_stats_of(target);
        }
        self.hits.extend(ticks.dot_hits);
        for (target, caster, stun_ticks) in ticks.freezes {
            if self.alive(target) && !self.is_debuff_immune(target) {
                self.apply_ability_mod(
                    target,
                    Mk::StatMod {
                        effect: Ef::COLD_FEET_FREEZE,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    caster,
                    Ab::COLD_FEET,
                    Some(stun_ticks),
                );
                self.refresh_stats_of(target);
            }
        }
        for target in ticks.shatter_checks {
            self.try_shatter_unit(target);
        }
    }

    fn collect_debuff_tick(
        &self,
        target: Entity,
        pos: Option<Vec2>,
        held: &Modifier,
        ticks: &mut DebuffTicks,
    ) {
        match held.kind {
            Mk::ColdFeet {
                origin_x,
                origin_y,
                break_dist,
                dps,
                stun_ticks,
                since,
                damage_amp_bp,
                ..
            } => {
                let origin = Vec2 {
                    x: Fixed { raw: origin_x },
                    y: Fixed { raw: origin_y },
                };
                if pos.is_some_and(|at| !at.within(origin, rules::units(i32::from(break_dist)))) {
                    ticks.broken_cold_feet.push(target);
                    return;
                }
                let elapsed = self.tick.saturating_sub(since);
                if elapsed > 0 && elapsed.is_multiple_of(COLD_FEET_TICK_INTERVAL) && dps > 0 {
                    let damage = (i32::from(dps) * COLD_FEET_TICK_INTERVAL as i32
                        / rules::TICKS_PER_SECOND as i32)
                        .max(1);
                    ticks.dot_hits.push(Hit::spell(
                        held.source,
                        Some(Inflictor::Ability(Ab::COLD_FEET)),
                        target,
                        damage,
                        Dk::Magical,
                        damage_amp_bp,
                    ));
                }
                if held.ticks_left == Some(1) {
                    ticks
                        .freezes
                        .push((target, held.source, u32::from(stun_ticks)));
                }
            }
            Mk::IceBlast {
                dps,
                since,
                damage_amp_bp,
                ..
            } => {
                let elapsed = self.tick.saturating_sub(since);
                if elapsed > 0 && elapsed.is_multiple_of(ICE_BLAST_DOT_INTERVAL) && dps > 0 {
                    let hit = Hit::spell(
                        held.source,
                        Some(Inflictor::Ability(Ab::ICE_BLAST)),
                        target,
                        i32::from(dps),
                        Dk::Magical,
                        damage_amp_bp,
                    );
                    ticks.dot_hits.push(hit.with_pierces_immunity(true));
                }
                ticks.shatter_checks.push(target);
            }
            _ => {}
        }
    }

    fn try_shatter_unit(&mut self, target: Entity) {
        if !self.alive(target)
            || self
                .stats
                .get(target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        let Some((src, kill_pct)) = self.modifiers.get(target).and_then(|m| {
            m.active().find_map(|h| match h.kind {
                Mk::IceBlast { kill_pct, .. } => Some((h.source, kill_pct)),
                _ => None,
            })
        }) else {
            return;
        };
        let (Some(hp), Some(max_hp)) = (
            self.health.get(target).map(|h| h.hp),
            self.stats.get(target).map(|s| s.max_hp),
        ) else {
            return;
        };
        if hp > Fixed::ZERO
            && max_hp > Fixed::ZERO
            && i64::from(hp.raw) * 100 <= i64::from(max_hp.raw) * i64::from(kill_pct)
        {
            self.hits.push_back(
                Hit::spell(
                    src,
                    Some(Inflictor::Ability(Ab::ICE_BLAST)),
                    target,
                    hp.to_int().saturating_add(100),
                    Dk::Pure,
                    rules::NOMINAL_BP,
                )
                .with_removal(true)
                .with_pierces_immunity(true),
            );
        }
    }

    /// Damage hook for Ancient Apparition: applies Bone Chill innate stacks on ability damage
    /// and triggers Ice Blast shatter if a Frostbitten unit falls below `kill_pct`% HP.
    pub(crate) fn on_damage_ancient_apparition(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.dealt <= 0 {
                continue;
            }
            if self.alive(blow.target) {
                self.try_shatter_unit(blow.target);
            }
            let Some(caster) = blow.source else {
                continue;
            };
            let Some(Inflictor::Ability(ab)) = blow.inflictor else {
                continue;
            };
            if ab == Ab::BONE_CHILL
                || !self.alive(blow.target)
                || !self.foes(caster, blow.target)
                || self.is_debuff_immune(blow.target)
                || !self.has_ability_or_innate(caster, Ab::BONE_CHILL)
                || self.broken(caster)
                || self.wears_illusion(caster)
            {
                continue;
            }
            let str_loss_milli = self
                .ab_val(caster, &ANCIENT_APPARITION_BONE_CHILL, "str_reduction", 0)
                .0
                .clamp(0, i32::from(u16::MAX)) as u16;
            let dur = self
                .ab_ticks(
                    caster,
                    &ANCIENT_APPARITION_BONE_CHILL,
                    "str_reduction_duration",
                    0,
                )
                .max(1);
            let slow_pct = self
                .ab_int(
                    caster,
                    &ANCIENT_APPARITION_BONE_CHILL,
                    "movement_slow_pct",
                    0,
                )
                .clamp(0, 100) as u8;
            let prev = self
                .modifiers
                .get(blow.target)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        Mk::BoneChill { stacks, .. } => Some(stacks),
                        _ => None,
                    })
                })
                .unwrap_or(0);
            let next_stacks = prev.saturating_add(1).min(BONE_CHILL_MAX_STACKS);
            self.apply_ability_mod(
                blow.target,
                Mk::BoneChill {
                    stacks: next_stacks,
                    str_loss_milli,
                    slow_pct,
                },
                Some(caster),
                Ab::BONE_CHILL,
                Some(dur),
            );
            self.refresh_stats_of(blow.target);
        }
    }

    /// Cleans up Ancient Apparition runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_ancient_apparition(&mut self, entity: Entity, full: bool) {
        for hail in &mut self.ancient_apparition.hails {
            hail.path_hit.retain(|&u| u != entity);
        }
        if full {
            self.ancient_apparition
                .tracers
                .retain(|t| t.owner != entity);
            self.ancient_apparition.hails.retain(|h| h.owner != entity);
            self.ancient_apparition
                .vortices
                .retain(|v| v.owner != entity);
        }
    }
}
