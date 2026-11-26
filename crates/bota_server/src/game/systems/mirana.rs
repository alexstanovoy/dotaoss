//! Mirana (`npc_dota_hero_mirana`) abilities: Starstorm, Sacred Arrow, Leap,
//! Celestial Quiver (innate), and Moonlight Shadow.

use bota_core::heroes::mirana::CELESTIAL_QUIVER;
use bota_core::heroes::mirana::data::{
    MIRANA_ARROW, MIRANA_CELESTIAL_QUIVER, MIRANA_INVIS, MIRANA_LEAP, MIRANA_STARFALL,
};
use bota_core::{
    AbilityData, Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta,
    facing_towards, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::ground_wave::unit_dir_milli;
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Hit, HitEffect, RemovalReason, World};

const MAX_SACRED_ARROWS: usize = 24;
const MAX_SCEPTER_HITS_PER_ARROW: usize = 64;
const MAX_MIRANA_LEAPS: usize = 16;
const MAX_MIRANA_SLOTS: usize = 20;
const MAX_MOONLIGHT_BUFFS: usize = 20;

/// Active Sacred Arrow linear skillshot projectile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacredArrow {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub max_range: Fixed,
    pub traveled: Fixed,
    pub max_stun_range: i32,
    pub min_stun_ticks: u16,
    pub max_stun_ticks: u16,
    pub base_damage: i32,
    pub bonus_damage: i32,
    pub damage_amp_bp: i32,
    pub vision_radius: i32,
    pub impact_vision_ticks: u32,
    pub scepter_radius: i32,
    pub scepter_starstorm_pct: i32,
    pub starstorm_dmg: i32,
    pub scepter_hit: Vec<Entity>,
}

state_hash!(SacredArrow {
    caster,
    team,
    pos,
    dir_x_milli,
    dir_y_milli,
    speed_per_tick,
    width,
    max_range,
    traveled,
    max_stun_range,
    min_stun_ticks,
    max_stun_ticks,
    base_damage,
    bonus_damage,
    damage_amp_bp,
    vision_radius,
    impact_vision_ticks,
    scepter_radius,
    scepter_starstorm_pct,
    starstorm_dmg,
    scepter_hit
});

/// Active Mirana Leap forward jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiranaLeap {
    pub unit: Entity,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub step_per_tick: Fixed,
    pub distance_left: Fixed,
}

state_hash!(MiranaLeap {
    unit,
    dir_x_milli,
    dir_y_milli,
    step_per_tick,
    distance_left
});

/// Per-unit ability charge tracker (used for Leap and Celestial Quiver).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiranaChargeSlot {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
    pub temporary_charges: u8,
}

impl MiranaChargeSlot {
    fn get_or_insert(slots: &mut Vec<Self>, unit: Entity, capacity: u8) -> &mut Self {
        let index = slots
            .iter()
            .position(|entry| entry.unit == unit)
            .unwrap_or_else(|| {
                if slots.len() >= MAX_MIRANA_SLOTS {
                    slots.remove(0);
                }
                slots.push(Self {
                    unit,
                    charges: capacity,
                    restore_ticks: 0,
                    temporary_charges: 0,
                });
                slots.len() - 1
            });
        &mut slots[index]
    }
}

state_hash!(MiranaChargeSlot {
    unit,
    charges,
    restore_ticks,
    temporary_charges
});

/// Active Moonlight Shadow fade/re-fade state on an allied hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoonlightBuff {
    pub unit: Entity,
    pub caster: Entity,
    pub fade_delay: u16,
    pub fade_left: u16,
    pub remaining: u16,
    pub move_pct: i16,
    pub evasion_pct: i16,
    pub outgoing_dmg_pct: i16,
}

state_hash!(MoonlightBuff {
    unit,
    caster,
    fade_delay,
    fade_left,
    remaining,
    move_pct,
    evasion_pct,
    outgoing_dmg_pct
});

/// Match-scoped Mirana runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MiranaState {
    pub arrows: Vec<SacredArrow>,
    pub leaps: Vec<MiranaLeap>,
    pub leap_charges: Vec<MiranaChargeSlot>,
    pub quiver_charges: Vec<MiranaChargeSlot>,
    pub moonlight: Vec<MoonlightBuff>,
}

impl StateHash for MiranaState {
    fn state_hash(&self, h: &mut Fnv) {
        if self.arrows.is_empty()
            && self.leaps.is_empty()
            && self.leap_charges.is_empty()
            && self.quiver_charges.is_empty()
            && self.moonlight.is_empty()
        {
            return;
        }
        h.u8(0x60);
        self.arrows.state_hash(h);
        self.leaps.state_hash(h);
        self.leap_charges.state_hash(h);
        self.quiver_charges.state_hash(h);
        self.moonlight.state_hash(h);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MiranaState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            arrows: vec![SacredArrow {
                caster: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: crate::engine::Specimen::high(),
                dir_x_milli: 1000,
                dir_y_milli: 0,
                speed_per_tick: rules::units(30),
                width: 115,
                max_range: rules::units(3000),
                traveled: rules::units(500),
                max_stun_range: 1500,
                min_stun_ticks: 1,
                max_stun_ticks: 150,
                base_damage: 360,
                bonus_damage: 180,
                damage_amp_bp: rules::NOMINAL_BP,
                vision_radius: 400,
                impact_vision_ticks: 93,
                scepter_radius: 500,
                scepter_starstorm_pct: 75,
                starstorm_dmg: 300,
                scepter_hit: vec![crate::engine::Specimen::high()],
            }],
            leaps: vec![crate::engine::Specimen::high()],
            leap_charges: vec![crate::engine::Specimen::high()],
            quiver_charges: vec![crate::engine::Specimen::high()],
            moonlight: vec![crate::engine::Specimen::high()],
        }
    }
}

impl World {
    /// Q — Starstorm: calls down Magical meteors on all visible enemies in `starfall_radius`
    /// (hitting BKB'd enemies per 7.42), plus a secondary meteor for `secondary_starfall_damage_percent`%
    /// damage on the closest visible enemy within `starfall_secondary_radius`.
    pub(crate) fn cast_starfall(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let damage = self.ab_int(caster, &MIRANA_STARFALL, "damage", lvl);
        let primary_r = self.ab_int(caster, &MIRANA_STARFALL, "starfall_radius", lvl);
        let secondary_r = self.ab_int(caster, &MIRANA_STARFALL, "starfall_secondary_radius", lvl);
        let sec_pct = self.ab_int(
            caster,
            &MIRANA_STARFALL,
            "secondary_starfall_damage_percent",
            lvl,
        );
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        // 7.42: Magical AoE spell damage hits BKB'd enemies (mitigated by +60% MR).
        let primary: Vec<Entity> = self
            .enemies_in_radius(caster, origin, primary_r, true)
            .into_iter()
            .filter(|&e| self.can_see_of(caster, e))
            .collect();
        for enemy in primary {
            self.push_spell_hit(Some(caster), Ab::STARFALL, enemy, damage, Dk::Magical, amp);
        }

        let sec_dmg = (i64::from(damage) * i64::from(sec_pct) / 100) as i32;
        if sec_dmg > 0 {
            let closest = self
                .enemies_in_radius(caster, origin, secondary_r, true)
                .into_iter()
                .filter(|&e| self.can_see_of(caster, e))
                .min_by_key(|&e| {
                    let d2 = self.pos(e).map_or(i64::MAX, |p| p.distance_squared(origin));
                    (d2, e.index().0)
                });
            if let Some(target) = closest {
                self.push_spell_hit(
                    Some(caster),
                    Ab::STARFALL,
                    target,
                    sec_dmg,
                    Dk::Magical,
                    amp,
                );
            }
        }
        true
    }

    /// W — Sacred Arrow: directional linear skillshot scaling stun and bonus Magical damage with
    /// travel distance; instantly kills non-ancient creeps; L25R fires 2 extra arrows at ±25°;
    /// Scepter triggers Starstorm along flight path and on impact.
    pub(crate) fn cast_sacred_arrow(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::SACRED_ARROW, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let base_angle = if to == from {
            fallback
        } else {
            facing_towards(from, to)
        };
        let extra_arrows = self.ab_int(caster, &MIRANA_ARROW, "extra_arrows", lvl);
        let extra_deg = self.ab_int(caster, &MIRANA_ARROW, "extra_arrows_angle", lvl);
        let delta_brads = ((i64::from(extra_deg) * 65_536) / 360) as u16;
        let angles = [
            base_angle,
            Angle {
                brads: base_angle.brads.wrapping_add(delta_brads),
            },
            Angle {
                brads: base_angle.brads.wrapping_sub(delta_brads),
            },
        ];
        let count = if extra_arrows >= 2 && delta_brads > 0 {
            3
        } else {
            1
        };
        let template = self.sacred_arrow_template(caster, lvl, side, from);
        for (index, angle) in angles.into_iter().take(count).enumerate() {
            let ahead = point_ahead(from, angle, rules::units(1000));
            let (dx, dy, _) = unit_dir_milli(from, ahead, angle);
            if self.mirana.arrows.len() >= MAX_SACRED_ARROWS {
                self.mirana.arrows.remove(0);
            }
            self.mirana.arrows.push(SacredArrow {
                dir_x_milli: dx as i16,
                dir_y_milli: dy as i16,
                scepter_radius: if index == 0 {
                    template.scepter_radius
                } else {
                    0
                },
                scepter_hit: Vec::new(),
                ..template
            });
        }
        true
    }

    fn sacred_arrow_template(
        &self,
        caster: Entity,
        lvl: usize,
        team: Team,
        pos: Vec2,
    ) -> SacredArrow {
        let value = |key| self.ab_int(caster, &MIRANA_ARROW, key, lvl);
        let ticks = |key| self.ab_ticks(caster, &MIRANA_ARROW, key, lvl);
        let min_stun_ticks = ticks("arrow_min_stun").clamp(1, u32::from(u16::MAX)) as u16;
        let scepter_radius = value("scepter_radius");
        let scepter_starstorm_pct = value("scepter_starstorm_target_pct");
        let starstorm_level = self.carried_level(caster, Ab::STARFALL);
        let starstorm_dmg =
            if starstorm_level > 0 && (scepter_radius > 0 || scepter_starstorm_pct > 0) {
                self.ab_int(
                    caster,
                    &MIRANA_STARFALL,
                    "damage",
                    usize::from(starstorm_level - 1),
                )
            } else {
                0
            };
        SacredArrow {
            caster,
            team,
            pos,
            dir_x_milli: 0,
            dir_y_milli: 0,
            speed_per_tick: per_tick(rules::units(value("arrow_speed").max(1))),
            width: value("arrow_width").max(1),
            max_range: rules::units(value("arrow_range").max(1)),
            traveled: Fixed::ZERO,
            max_stun_range: value("arrow_max_stunrange").max(1),
            min_stun_ticks,
            max_stun_ticks: ticks("arrow_max_stun")
                .clamp(u32::from(min_stun_ticks), u32::from(u16::MAX))
                as u16,
            base_damage: value("AbilityDamage"),
            bonus_damage: value("arrow_bonus_damage"),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            vision_radius: self.widened_of(caster, value("arrow_vision")).to_int(),
            impact_vision_ticks: ticks("AbilityDuration"),
            scepter_radius,
            scepter_starstorm_pct,
            starstorm_dmg,
            scepter_hit: Vec::new(),
        }
    }

    /// E — Leap: charge-based forward jump granting Attack Speed and Movement Speed;
    /// Shard grants +1 Leap charge and restores Celestial Quiver charges on Leap.
    pub(crate) fn cast_leap(&mut self, caster: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let facing = self.transform.get(caster)?.facing;

        let capacity = self.leap_capacity(caster, lvl);
        let restore = self.mirana_charge_restore(caster, &MIRANA_LEAP, lvl);
        let entry =
            MiranaChargeSlot::get_or_insert(&mut self.mirana.leap_charges, caster, capacity);
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 && entry.charges < capacity {
            entry.restore_ticks = restore;
        }
        let cooldown = if entry.charges == 0 {
            u32::from(entry.restore_ticks)
        } else {
            0
        };

        self.begin_leap_flight(caster, lvl, origin, facing);
        self.apply_leap_buff(caster, lvl);
        Some(CooldownAdjust::Set(cooldown))
    }

    fn begin_leap_flight(&mut self, caster: Entity, lvl: usize, origin: Vec2, facing: Angle) {
        let distance = rules::units(
            self.ab_int(caster, &MIRANA_LEAP, "leap_distance", lvl)
                .max(1),
        );
        let speed = self.ab_int(caster, &MIRANA_LEAP, "leap_speed", lvl).max(1);
        let ahead = point_ahead(origin, facing, rules::units(1000));
        let (dx, dy, _) = unit_dir_milli(origin, ahead, facing);
        let step_per_tick = per_tick(rules::units(speed)).max(Fixed::EPSILON);
        let flight_ticks = (distance.raw / step_per_tick.raw.max(1)).max(1) as u32 + 2;

        self.mirana.leaps.retain(|leap| leap.unit != caster);
        if self.mirana.leaps.len() >= MAX_MIRANA_LEAPS {
            self.mirana.leaps.remove(0);
        }
        self.mirana.leaps.push(MiranaLeap {
            unit: caster,
            dir_x_milli: dx as i16,
            dir_y_milli: dy as i16,
            step_per_tick,
            distance_left: distance,
        });
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::MIRANA_LEAP,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::FREE_PATHING,
            },
            Some(caster),
            Ab::LEAP,
            Some(flight_ticks),
        );
    }

    fn apply_leap_buff(&mut self, caster: Entity, lvl: usize) {
        let already_buffed = self.has_leap_buff(caster);
        let move_speed_pct = self
            .ab_int(caster, &MIRANA_LEAP, "leap_speedbonus", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let attack_speed = self
            .ab_int(caster, &MIRANA_LEAP, "leap_speedbonus_as", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let duration = self
            .ab_ticks(caster, &MIRANA_LEAP, "leap_bonus_duration", lvl)
            .max(1);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::MIRANA_LEAP_BUFF,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct,
                    attack_speed,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::LEAP,
            Some(duration),
        );
        self.forget_walk(caster);
        self.refresh_stats_of(caster);

        // Shard charges last as long as Leap's buff and are spent first.
        if self.carried_level(caster, Ab::CELESTIAL_QUIVER) > 0 {
            let charges = self.ab_int(caster, &MIRANA_CELESTIAL_QUIVER, "quiver_restore", 0);
            if charges > 0 {
                let entry = self.quiver_charge_slot(caster);
                if !already_buffed {
                    entry.temporary_charges = 0;
                }
                entry.temporary_charges = entry.temporary_charges.saturating_add(charges as u8);
            }
        }
    }

    fn leap_capacity(&self, unit: Entity, lvl: usize) -> u8 {
        let base = self.ab_int(unit, &MIRANA_LEAP, "AbilityCharges", lvl);
        let extra = self.ab_int(unit, &MIRANA_LEAP, "additional_charges", lvl);
        (base + extra).clamp(1, i32::from(u8::MAX)) as u8
    }

    fn has_leap_buff(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|modifier| modifier.kind.effect_id() == Ef::MIRANA_LEAP_BUFF)
        })
    }

    fn quiver_charge_slot(&mut self, unit: Entity) -> &mut MiranaChargeSlot {
        let capacity = self.quiver_capacity(unit);
        MiranaChargeSlot::get_or_insert(&mut self.mirana.quiver_charges, unit, capacity)
    }

    fn quiver_capacity(&self, unit: Entity) -> u8 {
        self.ab_int(unit, &MIRANA_CELESTIAL_QUIVER, "AbilityCharges", 0)
            .clamp(1, i32::from(u8::MAX)) as u8
    }

    pub(crate) fn cast_celestial_quiver(&mut self, caster: Entity, target: Target) -> bool {
        let range = self
            .stats
            .get(caster)
            .map_or(0, |stats| stats.attack_range.to_int());
        let Some(cast) =
            self.validate_unit_cast(caster, Ab::CELESTIAL_QUIVER, target, Some(range), false)
        else {
            return false;
        };
        if self.disarmed(caster)
            || self.attack_immune(cast.target)
            || !self.open_to_attack_from(caster, cast.target)
        {
            return false;
        }
        let Some(effect) = self.prepare_quiver_attack(caster, cast.target) else {
            return false;
        };
        self.launch_orb_attack(caster, cast.target, effect);
        true
    }

    pub(crate) fn autocast_quiver(&mut self, attacker: Entity, target: Entity) -> HitEffect {
        if self.ability_auto_cast(attacker, Ab::CELESTIAL_QUIVER) {
            self.prepare_quiver_attack(attacker, target)
                .unwrap_or(HitEffect::None)
        } else {
            HitEffect::None
        }
    }

    fn prepare_quiver_attack(&mut self, attacker: Entity, target: Entity) -> Option<HitEffect> {
        let kind = *self.kind.get(target)?;
        let own_side = self.team.get(attacker)? == self.team.get(target)?;
        if self.carried_level(attacker, Ab::CELESTIAL_QUIVER) == 0
            || !self.alive(attacker)
            || self.broken(attacker)
            || self.wears_illusion(attacker)
            || kind == UnitKind::Courier
            || !CELESTIAL_QUIVER.targets.takes(kind, own_side)
        {
            return None;
        }
        let restore = self.mirana_charge_restore(attacker, &MIRANA_CELESTIAL_QUIVER, 0);
        let leap_buff = self.has_leap_buff(attacker);
        let entry = self.quiver_charge_slot(attacker);
        if !leap_buff {
            entry.temporary_charges = 0;
        }
        if entry.temporary_charges > 0 {
            entry.temporary_charges -= 1;
        } else if entry.charges > 0 {
            entry.charges -= 1;
            if entry.restore_ticks == 0 {
                entry.restore_ticks = restore;
            }
        } else {
            return None;
        }

        Some(HitEffect::CelestialQuiver {
            damage: self.ab_int(attacker, &MIRANA_CELESTIAL_QUIVER, "bonus_damage", 0),
            amp_bp: self.outgoing_spell_amp_bp(Some(attacker), Dk::Magical),
        })
    }

    pub(crate) fn quiver_potency(
        &self,
        attacker: Entity,
        effect: HitEffect,
        base: ItemPotency,
    ) -> ItemPotency {
        if matches!(effect, HitEffect::CelestialQuiver { .. }) {
            let bonus = self.ab_int(attacker, &MIRANA_CELESTIAL_QUIVER, "bonus_potency", 0);
            ItemPotency::from_bp(base.basis_points().saturating_add((bonus * 100) as u16))
        } else {
            base
        }
    }

    pub(crate) fn on_quiver_landed(&mut self, attacker: Entity, target: Entity, effect: HitEffect) {
        if let HitEffect::CelestialQuiver { damage, amp_bp } = effect {
            self.push_spell_hit(
                Some(attacker),
                Ab::CELESTIAL_QUIVER,
                target,
                damage,
                Dk::Magical,
                amp_bp,
            );
        }
    }

    /// R — Moonlight Shadow: grants all living allied heroes globally invisibility (with fade and
    /// re-fade delay), bonus movement speed and L15R evasion. The caster also gains outgoing damage.
    pub(crate) fn cast_moonlight_shadow(&mut self, caster: Entity, lvl: usize) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        let fade_delay = self
            .ab_ticks(caster, &MIRANA_INVIS, "fade_delay", lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let duration = self
            .ab_ticks(caster, &MIRANA_INVIS, "duration", lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let move_pct = self
            .ab_int(caster, &MIRANA_INVIS, "bonus_movement_speed", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let evasion_pct = self
            .ab_int(caster, &MIRANA_INVIS, "evasion", lvl)
            .clamp(0, 100) as i16;
        let outgoing_dmg_pct = self
            .ab_int(caster, &MIRANA_INVIS, "bonus_outgoing_damage_pct", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;

        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.team.get(e) == Some(&side)
                    && self.kind.get(e) == Some(&UnitKind::Hero)
            })
            .collect();

        for ally in allies {
            let buff = MoonlightBuff {
                unit: ally,
                caster,
                fade_delay,
                fade_left: fade_delay,
                remaining: duration,
                move_pct,
                evasion_pct,
                outgoing_dmg_pct: if ally == caster { outgoing_dmg_pct } else { 0 },
            };
            if let Some(existing) = self.mirana.moonlight.iter_mut().find(|m| m.unit == ally) {
                *existing = buff;
            } else {
                if self.mirana.moonlight.len() >= MAX_MOONLIGHT_BUFFS {
                    self.mirana.moonlight.remove(0);
                }
                self.mirana.moonlight.push(buff);
            }
            self.sync_moonlight_modifier(buff, false);
        }
        true
    }

    fn sync_moonlight_modifier(&mut self, buff: MoonlightBuff, invisible: bool) {
        let flags = if invisible {
            ModFlags::INVISIBLE
        } else {
            ModFlags::NONE
        };
        self.apply_ability_mod(
            buff.unit,
            Mk::StatMod {
                effect: Ef::MOONLIGHT_SHADOW,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: buff.move_pct,
                    evasion_pct: buff.evasion_pct,
                    outgoing_damage_pct: buff.outgoing_dmg_pct,
                    ..StatDelta::ZERO
                },
                flags,
            },
            Some(buff.caster),
            Ab::MOONLIGHT_SHADOW,
            Some(u32::from(buff.remaining).max(1)),
        );
        self.refresh_stats_of(buff.unit);
    }

    /// Resets Moonlight Shadow fade delay when an affected hero attacks or casts, allowing
    /// re-fade while the buff's remaining duration holds.
    pub(crate) fn break_moonlight_shadow_invis(&mut self, unit: Entity) {
        let Some(entry) = self.mirana.moonlight.iter_mut().find(|m| m.unit == unit) else {
            return;
        };
        let was_invis = entry.fade_left == 0;
        entry.fade_left = entry.fade_delay;
        let snapshot = *entry;
        if was_invis {
            self.sync_moonlight_modifier(snapshot, false);
        }
    }

    /// Per-tick Mirana update: advances Sacred Arrows, Leap flights, Moonlight Shadow fade/re-fade,
    /// and Leap/Celestial Quiver charge restoration.
    pub(crate) fn tick_mirana(&mut self) {
        self.tick_mirana_arrows();
        self.tick_mirana_leaps();
        self.tick_mirana_moonlight();
        self.tick_mirana_charges();
    }

    fn tick_mirana_arrows(&mut self) {
        let mut arrows = std::mem::take(&mut self.mirana.arrows);
        arrows.retain_mut(|arrow| self.advance_sacred_arrow(arrow));
        self.mirana.arrows = arrows;
    }

    fn advance_sacred_arrow(&mut self, arrow: &mut SacredArrow) -> bool {
        let remaining = arrow.max_range - arrow.traveled;
        if remaining <= Fixed::ZERO {
            return false;
        }
        let prev = arrow.pos;
        let step = arrow.speed_per_tick.min(remaining);
        let next = Vec2 {
            x: Fixed {
                raw: prev.x.raw
                    + ((i64::from(arrow.dir_x_milli) * i64::from(step.raw)) / 1000) as i32,
            },
            y: Fixed {
                raw: prev.y.raw
                    + ((i64::from(arrow.dir_y_milli) * i64::from(step.raw)) / 1000) as i32,
            },
        };
        arrow.pos = next;
        arrow.traveled += step;

        if arrow.vision_radius > 0 {
            self.add_fow_viewer(arrow.team, next, arrow.vision_radius, 2);
        }
        self.storm_sacred_arrow_path(arrow);

        let width = rules::units(arrow.width);
        let victim = self
            .entities
            .iter()
            .filter(|&unit| self.valid_area_enemy(arrow.team, unit, true))
            .filter_map(|unit| {
                let pos = self.pos(unit)?;
                let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
                let within =
                    segment_distance_squared(pos, prev, next) <= (width + hull).squared_raw();
                within.then(|| (pos.distance_squared(prev), unit.index().0, unit))
            })
            .min_by_key(|&(distance, index, _)| (distance, index))
            .map(|(_, _, unit)| unit);

        if let Some(victim) = victim {
            self.resolve_sacred_arrow_hit(arrow, victim);
            false
        } else {
            arrow.traveled < arrow.max_range
        }
    }

    fn storm_sacred_arrow_path(&mut self, arrow: &mut SacredArrow) {
        if arrow.scepter_radius <= 0 || arrow.starstorm_dmg <= 0 {
            return;
        }
        let nearby = self.enemies_in_radius(arrow.caster, arrow.pos, arrow.scepter_radius, true);
        for enemy in nearby {
            if arrow.scepter_hit.len() >= MAX_SCEPTER_HITS_PER_ARROW {
                break;
            }
            if self.can_see_of(arrow.caster, enemy) && !arrow.scepter_hit.contains(&enemy) {
                arrow.scepter_hit.push(enemy);
                self.push_spell_hit(
                    Some(arrow.caster),
                    Ab::STARFALL,
                    enemy,
                    arrow.starstorm_dmg,
                    Dk::Magical,
                    arrow.damage_amp_bp,
                );
            }
        }
    }

    fn resolve_sacred_arrow_hit(&mut self, arrow: &SacredArrow, victim: Entity) {
        if arrow.vision_radius > 0 && arrow.impact_vision_ticks > 0 {
            self.add_fow_viewer(
                arrow.team,
                self.pos(victim).unwrap_or(arrow.pos),
                arrow.vision_radius,
                arrow.impact_vision_ticks,
            );
        }
        let d = arrow.traveled.to_int().clamp(0, arrow.max_stun_range);
        let max_d = arrow.max_stun_range.max(1);
        let stun_span = i64::from(arrow.max_stun_ticks.saturating_sub(arrow.min_stun_ticks));
        let stun_ticks = (i64::from(arrow.min_stun_ticks)
            + stun_span * i64::from(d) / i64::from(max_d))
        .clamp(1, i64::from(u16::MAX)) as u32;
        let bonus = (i64::from(arrow.bonus_damage) * i64::from(d) / i64::from(max_d)) as i32;
        let total_dmg = arrow.base_damage.saturating_add(bonus);

        let is_hero = self.is_hero(victim);
        let is_ancient = self.def.get(victim).is_some_and(|d| d.0.ancient);
        let is_roshan = self.kind.get(victim) == Some(&UnitKind::Roshan);
        let immune = self.is_debuff_immune(victim);

        if !is_hero && !is_ancient && !is_roshan && !immune {
            // Instantly kills non-ancient creeps.
            let lethal = self
                .health
                .get(victim)
                .map_or(10_000, |h| h.hp.to_int().max(1).saturating_mul(10));
            let hit = Hit::spell(
                Some(arrow.caster),
                Some(Inflictor::Ability(Ab::SACRED_ARROW)),
                victim,
                lethal,
                Dk::Pure,
                rules::NOMINAL_BP,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
        } else {
            self.push_spell_hit(
                Some(arrow.caster),
                Ab::SACRED_ARROW,
                victim,
                total_dmg,
                Dk::Magical,
                arrow.damage_amp_bp,
            );
            if !immune {
                self.apply_ability_mod(
                    victim,
                    Mk::Stunned,
                    Some(arrow.caster),
                    Ab::SACRED_ARROW,
                    Some(stun_ticks),
                );
                self.refresh_stats_of(victim);
            }
        }

        self.storm_sacred_arrow_impact(arrow, victim);
    }

    fn storm_sacred_arrow_impact(&mut self, arrow: &SacredArrow, victim: Entity) {
        if arrow.scepter_starstorm_pct <= 0 || arrow.starstorm_dmg <= 0 {
            return;
        }
        let damage =
            (i64::from(arrow.starstorm_dmg) * i64::from(arrow.scepter_starstorm_pct) / 100) as i32;
        if damage > 0 {
            self.push_spell_hit(
                Some(arrow.caster),
                Ab::STARFALL,
                victim,
                damage,
                Dk::Magical,
                arrow.damage_amp_bp,
            );
        }
    }

    fn tick_mirana_leaps(&mut self) {
        if self.mirana.leaps.is_empty() {
            return;
        }
        let leaps = std::mem::take(&mut self.mirana.leaps);
        let mut kept = Vec::with_capacity(leaps.len());
        for mut leap in leaps {
            if !self.alive(leap.unit) {
                continue;
            }
            let Some(cur) = self.pos(leap.unit) else {
                continue;
            };
            let step = leap.step_per_tick.min(leap.distance_left);
            let raw_next = Vec2 {
                x: Fixed {
                    raw: cur.x.raw
                        + ((i64::from(leap.dir_x_milli) * i64::from(step.raw)) / 1000) as i32,
                },
                y: Fixed {
                    raw: cur.y.raw
                        + ((i64::from(leap.dir_y_milli) * i64::from(step.raw)) / 1000) as i32,
                },
            };
            let clamped = bota_core::clamp_to_map(raw_next);
            leap.distance_left = (leap.distance_left - step).max(Fixed::ZERO);

            if leap.distance_left <= Fixed::ZERO {
                let landing = self.resolve_landing_for(leap.unit, clamped);
                if let Some(t) = self.transform.get_mut(leap.unit) {
                    t.pos = landing.at;
                }
                self.remove_modifiers_where(leap.unit, RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::MIRANA_LEAP
                });
                self.refresh_stats_of(leap.unit);
            } else {
                if let Some(t) = self.transform.get_mut(leap.unit) {
                    t.pos = clamped;
                }
                kept.push(leap);
            }
        }
        self.mirana.leaps = kept;
    }

    fn tick_mirana_moonlight(&mut self) {
        if self.mirana.moonlight.is_empty() {
            return;
        }
        let buffs = std::mem::take(&mut self.mirana.moonlight);
        let mut kept = Vec::with_capacity(buffs.len());
        for mut buff in buffs {
            if !self.alive(buff.unit) || buff.remaining <= 1 {
                self.remove_modifiers_where(buff.unit, RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::MOONLIGHT_SHADOW
                });
                self.refresh_stats_of(buff.unit);
                continue;
            }
            buff.remaining -= 1;
            if buff.fade_left > 0 {
                buff.fade_left -= 1;
                if buff.fade_left == 0 {
                    self.sync_moonlight_modifier(buff, true);
                }
            }
            kept.push(buff);
        }
        self.mirana.moonlight = kept;
    }

    pub(super) fn refresh_mirana_charges(&mut self, unit: Entity) {
        self.mirana
            .leap_charges
            .retain(|charge| charge.unit != unit);
        let capacity = self.quiver_capacity(unit);
        if let Some(charge) = self
            .mirana
            .quiver_charges
            .iter_mut()
            .find(|charge| charge.unit == unit)
        {
            charge.charges = capacity;
            charge.restore_ticks = 0;
        }
    }

    fn tick_mirana_charges(&mut self) {
        let mut leap = std::mem::take(&mut self.mirana.leap_charges);
        self.recharge_mirana_slots(&mut leap, Ab::LEAP, &MIRANA_LEAP);
        self.mirana.leap_charges = leap;

        let mut quiver = std::mem::take(&mut self.mirana.quiver_charges);
        self.recharge_mirana_slots(&mut quiver, Ab::CELESTIAL_QUIVER, &MIRANA_CELESTIAL_QUIVER);
        self.mirana.quiver_charges = quiver;
    }

    fn recharge_mirana_slots(
        &self,
        slots: &mut Vec<MiranaChargeSlot>,
        ability: Ab,
        data: &AbilityData,
    ) {
        slots.retain_mut(|entry| {
            let level = self.carried_level(entry.unit, ability);
            if level == 0 {
                return false;
            }
            if entry.temporary_charges > 0 && !self.has_leap_buff(entry.unit) {
                entry.temporary_charges = 0;
            }
            let (capacity, lvl) = if ability == Ab::LEAP {
                let lvl = usize::from(level - 1);
                (self.leap_capacity(entry.unit, lvl), lvl)
            } else {
                (self.quiver_capacity(entry.unit), 0)
            };
            if entry.charges >= capacity {
                entry.restore_ticks = 0;
            } else if entry.restore_ticks > 1 {
                entry.restore_ticks -= 1;
            } else {
                entry.charges += 1;
                entry.restore_ticks = if entry.charges < capacity {
                    self.mirana_charge_restore(entry.unit, data, lvl)
                } else {
                    0
                };
            }
            true
        });
    }

    fn mirana_charge_restore(&self, unit: Entity, data: &AbilityData, lvl: usize) -> u16 {
        let raw = self.ab_ticks(unit, data, "AbilityChargeRestoreTime", lvl);
        self.cooldown_after_rate(unit, raw)
            .clamp(1, u32::from(u16::MAX)) as u16
    }

    /// Cleans all Mirana runtime state owned by or targeting `entity`.
    pub(crate) fn teardown_mirana(&mut self, entity: Entity, full: bool) {
        self.mirana.leaps.retain(|l| l.unit != entity);
        self.mirana.moonlight.retain(|m| m.unit != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |m| {
            matches!(m.kind.effect_id(), Ef::MIRANA_LEAP | Ef::MOONLIGHT_SHADOW)
        });
        if full {
            self.mirana.arrows.retain(|a| a.caster != entity);
            self.mirana.leap_charges.retain(|c| c.unit != entity);
            self.mirana.quiver_charges.retain(|c| c.unit != entity);
        }
    }
}
