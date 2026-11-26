//! Ringmaster (`npc_dota_hero_ringmaster`) abilities: Tame the Beasts (+ Crack),
//! Escape Act, Impalement Arts, Dark Carnival Barker (Souvenirs), Spotlight (Shard),
//! and Wheel of Wonder.

use bota_core::heroes::ringmaster::data::{
    RINGMASTER_DARK_CARNIVAL_SOUVENIRS, RINGMASTER_FUNHOUSE_MIRROR, RINGMASTER_IMPALEMENT,
    RINGMASTER_SPOTLIGHT, RINGMASTER_STRONGMAN_TONIC, RINGMASTER_SUMMON_UNICYCLE,
    RINGMASTER_TAME_THE_BEASTS, RINGMASTER_THE_BOX, RINGMASTER_WHEEL, RINGMASTER_WHOOPEE_CUSHION,
};
use bota_core::{
    Dispel, ItemPotency, ModFlags, ModifierKind, StatDelta, facing_gap, facing_towards, isqrt64,
    point_ahead, rules,
};
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use super::ground_wave::unit_dir_milli;
use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Dispel as DispelTarget, DispelPower, GroundZone, Purpose, World, wire_id,
};

pub const MAX_RINGMASTER_CHANNELS: usize = 16;
pub const MAX_ESCAPE_BOXES: usize = 16;
pub const MAX_IMPALEMENT_DAGGERS: usize = 64;
pub const MAX_SPOTLIGHTS: usize = 16;
pub const MAX_WHEELS: usize = 16;
const MAX_WHEEL_CONTACTS: usize = 64;
const MAX_SPOTLIGHT_CONTACTS: usize = 64;
pub const MAX_RINGMASTER_CHARGES: usize = 32;

const SOUVENIR_POOL: [AbilityId; 4] = [
    AbilityId::FUNHOUSE_MIRROR,
    AbilityId::STRONGMAN_TONIC,
    AbilityId::WHOOPEE_CUSHION,
    AbilityId::SUMMON_UNICYCLE,
];

/// Cosine-sine table (in thousandths) for 8 radial Scepter Escape Act daggers.
const RADIAL_8_MILLI: [(i32, i32); 8] = [
    (1000, 0),
    (707, 707),
    (0, 1000),
    (-707, 707),
    (-1000, 0),
    (-707, -707),
    (0, -1000),
    (707, -707),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhipChannel {
    pub caster: Entity,
    pub center: Vec2,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
    pub cracked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EscapeBox {
    pub caster: Entity,
    pub target: Entity,
    pub origin: Vec2,
    pub leash_radius: i32,
    pub level: u8,
    pub scepter: bool,
    pub flying: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImpalementDagger {
    pub caster: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub remaining_dist: Fixed,
    pub level: u8,
    pub remaining_hits: u8,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotlightZone {
    pub caster: Entity,
    pub origin: Vec2,
    pub center: Vec2,
    pub side: bota_proto::Team,
    pub ticks_left: u16,
    pub age: u16,
    pub contacts: Vec<(Entity, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WheelBeacon {
    pub token: i32,
    pub caster: Entity,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
    pub rolling: bool,
    pub level: u8,
    pub radius: i32,
    pub trap_ticks_left: u16,
    pub detonate_ticks_left: Option<u16>,
    pub aura_timer: u16,
    pub face_progress: Vec<(Entity, u16)>,
    pub mesmerized: Vec<Entity>,
    pub aura_targets: Vec<Entity>,
    pub knocked: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeEntry {
    pub unit: Entity,
    pub ability: AbilityId,
    pub charges: u8,
    pub max_charges: u8,
    pub restore_ticks: u32,
    pub restore_total: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SouvenirTracker {
    pub unit: Entity,
    pub charges: u8,
    pub current: Option<AbilityId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrongmanDose {
    pub source: Entity,
    pub target: Entity,
    pub strength: i16,
    pub decay_ticks: u32,
}

state_hash!(StrongmanDose {
    source,
    target,
    strength,
    decay_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorSplit {
    pub caster: Entity,
    pub land_tick: u32,
}

state_hash!(MirrorSplit { caster, land_tick });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnicycleRide {
    pub unit: Entity,
    pub grace_ticks_left: u16,
    pub damage_threshold: i32,
    pub base_speed: i32,
    pub mounted_tick: u32,
}

state_hash!(WhipChannel {
    caster,
    center,
    level,
    elapsed_ticks,
    max_ticks,
    cracked
});
state_hash!(EscapeBox {
    caster,
    target,
    origin,
    leash_radius,
    level,
    scepter,
    flying
});
state_hash!(ImpalementDagger {
    caster,
    pos,
    dir_x_milli,
    dir_y_milli,
    speed_per_tick,
    width,
    remaining_dist,
    level,
    remaining_hits,
    hit
});
state_hash!(SpotlightZone {
    caster,
    origin,
    center,
    side,
    ticks_left,
    age,
    contacts
});
state_hash!(WheelBeacon {
    token,
    caster,
    pos,
    target,
    speed_per_tick,
    rolling,
    level,
    radius,
    trap_ticks_left,
    detonate_ticks_left,
    aura_timer,
    face_progress,
    mesmerized,
    aura_targets,
    knocked
});
state_hash!(ChargeEntry {
    unit,
    ability,
    charges,
    max_charges,
    restore_ticks,
    restore_total
});
state_hash!(SouvenirTracker {
    unit,
    charges,
    current
});
state_hash!(UnicycleRide {
    unit,
    grace_ticks_left,
    damage_threshold,
    base_speed,
    mounted_tick
});

/// Runtime state for Ringmaster abilities. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RingmasterState {
    pub channels: Vec<WhipChannel>,
    pub boxes: Vec<EscapeBox>,
    pub daggers: Vec<ImpalementDagger>,
    pub spotlights: Vec<SpotlightZone>,
    pub wheels: Vec<WheelBeacon>,
    pub charges: Vec<ChargeEntry>,
    pub souvenirs: Vec<SouvenirTracker>,
    pub unicycles: Vec<UnicycleRide>,
    pub mirror_splits: Vec<MirrorSplit>,
    pub tonics: Vec<StrongmanDose>,
}

impl RingmasterState {
    pub fn is_empty(&self) -> bool {
        self.channels.is_empty()
            && self.boxes.is_empty()
            && self.daggers.is_empty()
            && self.spotlights.is_empty()
            && self.wheels.is_empty()
            && self.charges.is_empty()
            && self.souvenirs.is_empty()
            && self.unicycles.is_empty()
            && self.mirror_splits.is_empty()
            && self.tonics.is_empty()
    }
}

impl StateHash for RingmasterState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0x5B);
        self.channels.state_hash(fnv);
        self.boxes.state_hash(fnv);
        self.daggers.state_hash(fnv);
        self.spotlights.state_hash(fnv);
        self.wheels.state_hash(fnv);
        self.charges.state_hash(fnv);
        self.souvenirs.state_hash(fnv);
        self.unicycles.state_hash(fnv);
        self.mirror_splits.state_hash(fnv);
        self.tonics.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for RingmasterState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let e: Entity = crate::engine::Specimen::high();
        Self {
            channels: vec![WhipChannel {
                caster: e,
                center: Vec2::from_ints(100, 100),
                level: 0,
                elapsed_ticks: 5,
                max_ticks: 30,
                cracked: false,
            }],
            boxes: vec![EscapeBox {
                caster: e,
                target: e,
                origin: Vec2::ZERO,
                leash_radius: 500,
                level: 2,
                scepter: true,
                flying: true,
            }],
            daggers: vec![ImpalementDagger {
                caster: e,
                pos: Vec2::ZERO,
                dir_x_milli: 1000,
                dir_y_milli: 500,
                speed_per_tick: Fixed::ONE,
                width: 85,
                remaining_dist: Fixed::from_int(500),
                level: 3,
                remaining_hits: 2,
                hit: vec![e],
            }],
            spotlights: vec![SpotlightZone {
                caster: e,
                origin: Vec2::ZERO,
                center: Vec2::from_ints(500, 0),
                side: bota_proto::Team::Dire,
                ticks_left: 222,
                age: 18,
                contacts: vec![(e, 27)],
            }],
            wheels: vec![WheelBeacon {
                token: 3,
                caster: e,
                pos: Vec2::ZERO,
                target: Vec2::from_ints(700, 0),
                speed_per_tick: Fixed::ONE,
                rolling: true,
                level: 2,
                radius: 500,
                trap_ticks_left: 120,
                detonate_ticks_left: Some(30),
                aura_timer: 7,
                face_progress: vec![(e, 8)],
                mesmerized: vec![e],
                aura_targets: vec![e],
                knocked: vec![e],
            }],
            charges: vec![ChargeEntry {
                unit: e,
                ability: AbilityId::IMPALEMENT_ARTS,
                charges: 1,
                max_charges: 3,
                restore_ticks: 100,
                restore_total: 150,
            }],
            souvenirs: vec![SouvenirTracker {
                unit: e,
                charges: 4,
                current: Some(AbilityId::STRONGMAN_TONIC),
            }],
            unicycles: vec![UnicycleRide {
                unit: e,
                grace_ticks_left: 20,
                damage_threshold: 20,
                base_speed: 310,
                mounted_tick: 5,
            }],
            mirror_splits: vec![MirrorSplit {
                caster: e,
                land_tick: 15,
            }],
            tonics: vec![StrongmanDose {
                source: e,
                target: e,
                strength: 25,
                decay_ticks: 120,
            }],
        }
    }
}

impl World {
    pub(crate) fn is_channeling_tame_the_beasts(&self, entity: Entity) -> bool {
        self.ringmaster
            .channels
            .iter()
            .any(|c| c.caster == entity && !c.cracked)
    }

    pub(crate) fn is_ringmaster_souvenir(id: AbilityId) -> bool {
        SOUVENIR_POOL.contains(&id)
    }

    fn consume_ringmaster_charge(
        &mut self,
        unit: Entity,
        ability: AbilityId,
        max_charges: u8,
        restore_total: u32,
        cast_cd: u32,
    ) -> Option<CooldownAdjust> {
        if max_charges == 0 {
            return Some(CooldownAdjust::None);
        }
        let restore = self.cooldown_after_rate(unit, restore_total).max(1);
        let idx = if let Some(i) = self
            .ringmaster
            .charges
            .iter()
            .position(|c| c.unit == unit && c.ability == ability)
        {
            i
        } else {
            if self.ringmaster.charges.len() >= MAX_RINGMASTER_CHARGES {
                self.ringmaster.charges.remove(0);
            }
            self.ringmaster.charges.push(ChargeEntry {
                unit,
                ability,
                charges: max_charges,
                max_charges,
                restore_ticks: 0,
                restore_total: restore,
            });
            self.ringmaster.charges.len() - 1
        };
        let entry = &mut self.ringmaster.charges[idx];
        if max_charges > entry.max_charges {
            let diff = max_charges - entry.max_charges;
            entry.charges = entry.charges.saturating_add(diff).min(max_charges);
        } else {
            entry.charges = entry.charges.min(max_charges);
        }
        entry.max_charges = max_charges;
        entry.restore_total = restore;
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 && entry.charges < entry.max_charges {
            entry.restore_ticks = restore;
        }
        if entry.charges == 0 {
            Some(CooldownAdjust::Set(entry.restore_ticks))
        } else {
            Some(CooldownAdjust::Set(self.cooldown_after_rate(unit, cast_cd)))
        }
    }

    // -------------------------------------------------------------------------
    // Q — Tame the Beasts & Crack
    // -------------------------------------------------------------------------

    pub(crate) fn tame_the_beasts_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (_, center, _) =
            self.validate_point_cast(caster, AbilityId::TAME_THE_BEASTS, target, None)?;
        let level = self
            .carried_level(caster, AbilityId::TAME_THE_BEASTS)
            .clamp(1, 4)
            - 1;
        let max_ticks = self
            .ability_duration(caster, AbilityId::TAME_THE_BEASTS, level + 1)
            .max(1) as u16;
        self.ringmaster.channels.retain(|c| c.caster != caster);
        if self.ringmaster.channels.len() == MAX_RINGMASTER_CHANNELS {
            let evicted = self.ringmaster.channels.remove(0);
            self.remove_modifiers_where(
                evicted.caster,
                crate::game::RemovalReason::Expired,
                |held| held.kind.effect_id() == EffectId::RINGMASTER_WHIP_CHANNEL,
            );
            self.cancel_action(evicted.caster);
            self.refresh_stats_of(evicted.caster);
        }
        self.ringmaster.channels.push(WhipChannel {
            caster,
            center,
            level,
            elapsed_ticks: 0,
            max_ticks,
            cracked: false,
        });
        let lvl = usize::from(level);
        if self.ab_int(
            caster,
            &RINGMASTER_TAME_THE_BEASTS,
            "has_debuff_immunity",
            lvl,
        ) > 0
        {
            let mr = self.ab_int(caster, &RINGMASTER_TAME_THE_BEASTS, "magic_resist", lvl);
            self.apply_ability_mod(
                caster,
                ModifierKind::StatMod {
                    effect: EffectId::RINGMASTER_WHIP_CHANNEL,
                    dispel: Dispel::No,
                    delta: StatDelta {
                        magic_resist_pct: mr as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::DEBUFF_IMMUNE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::TAME_THE_BEASTS,
                Some(u32::from(max_ticks) + 1),
            );
            self.refresh_stats_of(caster);
        }
        Some(CooldownAdjust::None)
    }

    pub(crate) fn tame_the_beasts_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(ch) = self
            .ringmaster
            .channels
            .iter_mut()
            .find(|c| c.caster == caster)
        else {
            return false;
        };
        if ch.cracked {
            return false;
        }
        ch.elapsed_ticks = ch.elapsed_ticks.saturating_add(1).min(ch.max_ticks);
        true
    }

    pub(crate) fn tame_the_beasts_ends(&mut self, caster: Entity, _target: Target) {
        self.crack_tame_the_beasts(caster);
    }

    pub(crate) fn cast_tame_the_beasts_crack(&mut self, caster: Entity) -> bool {
        if !self.is_channeling_tame_the_beasts(caster) {
            return false;
        }
        self.crack_tame_the_beasts(caster);
        self.cancel_action(caster);
        true
    }

    fn crack_tame_the_beasts(&mut self, caster: Entity) {
        let Some(idx) = self
            .ringmaster
            .channels
            .iter()
            .position(|c| c.caster == caster)
        else {
            return;
        };
        let ch = self.ringmaster.channels.remove(idx);
        self.remove_modifiers_where(caster, crate::game::RemovalReason::Expired, |h| {
            h.kind.effect_id() == EffectId::RINGMASTER_WHIP_CHANNEL
        });
        if ch.cracked || !self.alive(caster) {
            return;
        }
        let lvl = usize::from(ch.level);
        let ratio =
            (i64::from(ch.elapsed_ticks) * 1000 / i64::from(ch.max_ticks.max(1))).clamp(0, 1000);
        let start_r = self.ab_int(caster, &RINGMASTER_TAME_THE_BEASTS, "start_width", lvl);
        let end_r = self.ab_int(caster, &RINGMASTER_TAME_THE_BEASTS, "end_width", lvl);
        let radius = (i64::from(start_r) - i64::from(start_r - end_r) * ratio / 1000) as i32;
        let dmg_min = self.ab_int(caster, &RINGMASTER_TAME_THE_BEASTS, "damage_min", lvl);
        let damage = whip_damage(dmg_min, ratio);
        let fear_min = self.ab_ticks(
            caster,
            &RINGMASTER_TAME_THE_BEASTS,
            "fear_duration_min",
            lvl,
        ) as i64;
        let fear_max = self.ab_ticks(
            caster,
            &RINGMASTER_TAME_THE_BEASTS,
            "fear_duration_max",
            lvl,
        ) as i64;
        let fear_ticks = ((fear_min + (fear_max - fear_min) * ratio / 1000).max(1)) as u32;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for enemy in self.enemies_in_radius(caster, ch.center, radius, true) {
            self.push_spell_hit(
                Some(caster),
                AbilityId::TAME_THE_BEASTS,
                enemy,
                damage,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                enemy,
                ModifierKind::StatMod {
                    effect: EffectId::RINGMASTER_WHIP_FEAR,
                    dispel: Dispel::Basic,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::FEARED,
                    stackable: false,
                },
                Some(caster),
                AbilityId::TAME_THE_BEASTS,
                Some(fear_ticks),
            );
            self.refresh_stats_of(enemy);
        }
    }

    // -------------------------------------------------------------------------
    // W — Escape Act
    // -------------------------------------------------------------------------

    pub(crate) fn cast_escape_act(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let uc = self.validate_unit_cast(caster, AbilityId::ESCAPE_ACT, target, None, false)?;
        if self.team.get(uc.target) != self.team.get(caster) {
            return None;
        }
        let max_charges = self.ab_int(caster, &RINGMASTER_THE_BOX, "max_charges", level) as u8;
        let cd_adjust = if max_charges > 0 {
            let restore = self.ab_ticks(
                caster,
                &RINGMASTER_THE_BOX,
                "AbilityChargeRestoreTime",
                level,
            );
            self.consume_ringmaster_charge(caster, AbilityId::ESCAPE_ACT, max_charges, restore, 15)?
        } else {
            CooldownAdjust::None
        };
        let ally = uc.target;
        if self.ab_int(caster, &RINGMASTER_THE_BOX, "strong_dispel", level) > 0 {
            self.dispel(ally, DispelTarget::Debuffs, DispelPower::Strong);
        }
        if self.ringmaster.boxes.len() == MAX_ESCAPE_BOXES {
            let evicted = self.ringmaster.boxes.remove(0);
            self.end_escape_box(evicted);
        }
        self.apply_escape_act_buff(caster, ally, level);
        self.ringmaster.boxes.push(EscapeBox {
            caster,
            target: ally,
            origin: uc.to,
            leash_radius: self.ab_int(caster, &RINGMASTER_THE_BOX, "leash_radius", level),
            level: level as u8,
            scepter: self.ab_int(caster, &RINGMASTER_THE_BOX, "explosion_damage", level) > 0,
            flying: self.ab_int(caster, &RINGMASTER_THE_BOX, "grant_flying", level) > 0,
        });
        Some(cd_adjust)
    }

    fn apply_escape_act_buff(&mut self, caster: Entity, ally: Entity, level: usize) {
        let dur = self.ab_ticks(caster, &RINGMASTER_THE_BOX, "invis_duration", level);
        let ms_pct = self.ab_int(caster, &RINGMASTER_THE_BOX, "move_speed", level);
        let mr_pct = self.ab_int(caster, &RINGMASTER_THE_BOX, "magic_resist", level);
        let mut flags = ModFlags::PHASED
            .and(ModFlags::UNSLOWABLE)
            .and(ModFlags::SILENCED)
            .and(ModFlags::MUTED)
            .and(ModFlags::DISARMED);
        if self.ab_int(caster, &RINGMASTER_THE_BOX, "grant_flying", level) > 0 {
            flags = flags.and(ModFlags::FLYING).and(ModFlags::FREE_PATHING);
        }
        self.apply_ability_mod(
            ally,
            ModifierKind::StatMod {
                effect: EffectId::RINGMASTER_ESCAPE_ACT,
                dispel: Dispel::No,
                delta: StatDelta {
                    move_speed_pct: ms_pct as i16,
                    magic_resist_pct: mr_pct as i16,
                    ..StatDelta::ZERO
                },
                flags,
                stackable: false,
            },
            Some(caster),
            AbilityId::ESCAPE_ACT,
            Some(dur),
        );
        self.refresh_stats_of(ally);
    }

    pub(crate) fn is_escape_boxed(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::RINGMASTER_ESCAPE_ACT)
    }

    pub(crate) fn selects_escape_box(&self, target: Target) -> bool {
        matches!(target, Target::Unit(id) if self.of_wire(id).is_some_and(|unit| self.is_escape_boxed(unit)))
    }

    fn end_escape_box(&mut self, bx: EscapeBox) {
        self.remove_modifiers_where(bx.target, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::RINGMASTER_ESCAPE_ACT
                && held.source == Some(bx.caster)
        });
        self.refresh_stats_of(bx.target);
        if bx.flying
            && self.alive(bx.target)
            && let Some(at) = self.pos(bx.target)
        {
            let landing = self.resolve_landing_for(bx.target, at).at;
            if let Some(transform) = self.transform.get_mut(bx.target) {
                transform.pos = landing;
            }
            self.forget_walk(bx.target);
        }
    }

    fn pop_escape_box(&mut self, bx: EscapeBox) {
        self.end_escape_box(bx);
        if !bx.scepter {
            return;
        }
        let Some(pos) = self.pos(bx.target) else {
            return;
        };
        let lvl = usize::from(bx.level);
        let exp_radius = self.ab_int(bx.caster, &RINGMASTER_THE_BOX, "explosion_radius", lvl);
        let exp_dmg = self.ab_int(bx.caster, &RINGMASTER_THE_BOX, "explosion_damage", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(bx.caster), DamageKind::Magical);
        for enemy in self.enemies_in_radius(bx.caster, pos, exp_radius, true) {
            self.push_spell_hit(
                Some(bx.caster),
                AbilityId::ESCAPE_ACT,
                enemy,
                exp_dmg,
                DamageKind::Magical,
                amp,
            );
        }
        let count = self.ab_int(bx.caster, &RINGMASTER_THE_BOX, "launch_daggers_count", lvl);
        let range = self.ab_int(bx.caster, &RINGMASTER_THE_BOX, "launch_daggers_range", lvl);
        if count > 0 && range > 0 {
            let imp_lvl = self
                .carried_level(bx.caster, AbilityId::IMPALEMENT_ARTS)
                .clamp(1, 4)
                - 1;
            for &(dx, dy) in RADIAL_8_MILLI.iter().take(count.clamp(0, 8) as usize) {
                self.spawn_impalement_dagger(
                    bx.caster,
                    pos,
                    dx as i16,
                    dy as i16,
                    range,
                    usize::from(imp_lvl),
                );
            }
        }
    }

    // -------------------------------------------------------------------------
    // E — Impalement Arts
    // -------------------------------------------------------------------------

    pub(crate) fn cast_impalement_arts(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (from, to, _) =
            self.validate_point_cast(caster, AbilityId::IMPALEMENT_ARTS, target, None)?;
        let max_charges =
            self.ab_int(caster, &RINGMASTER_IMPALEMENT, "AbilityCharges", level) as u8;
        let restore = self.ab_ticks(
            caster,
            &RINGMASTER_IMPALEMENT,
            "AbilityChargeRestoreTime",
            level,
        );
        let cast_cd = RINGMASTER_IMPALEMENT
            .cooldown
            .first()
            .map_or(30, |c| c.ticks());
        let adj = self.consume_ringmaster_charge(
            caster,
            AbilityId::IMPALEMENT_ARTS,
            max_charges,
            restore,
            cast_cd,
        )?;
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(from, to, fallback);
        let range =
            self.ability_cast_range(caster, AbilityId::IMPALEMENT_ARTS, (level + 1) as u8, false);
        self.spawn_impalement_dagger(caster, from, dx as i16, dy as i16, range, level);
        Some(adj)
    }

    fn spawn_impalement_dagger(
        &mut self,
        caster: Entity,
        origin: Vec2,
        dx_milli: i16,
        dy_milli: i16,
        range: i32,
        level: usize,
    ) {
        if self.ringmaster.daggers.len() >= MAX_IMPALEMENT_DAGGERS {
            self.ringmaster.daggers.remove(0);
        }
        let speed = self.ab_int(caster, &RINGMASTER_IMPALEMENT, "dagger_speed", level);
        let width = self.ab_int(caster, &RINGMASTER_IMPALEMENT, "dagger_width", level);
        let pass = self.ab_int(caster, &RINGMASTER_IMPALEMENT, "dagger_pass_through", level);
        self.ringmaster.daggers.push(ImpalementDagger {
            caster,
            pos: origin,
            dir_x_milli: dx_milli,
            dir_y_milli: dy_milli,
            speed_per_tick: Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32),
            width,
            remaining_dist: rules::units(range),
            level: level as u8,
            remaining_hits: (1 + pass.max(0)) as u8,
            hit: Vec::new(),
        });
    }

    fn apply_impalement_hit(&mut self, caster: Entity, victim: Entity, level: usize) {
        let impact = self.ab_int(caster, &RINGMASTER_IMPALEMENT, "damage_impact", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.push_spell_hit(
            Some(caster),
            AbilityId::IMPALEMENT_ARTS,
            victim,
            impact,
            DamageKind::Magical,
            amp,
        );
        let slow_pct = self.ab_int(caster, &RINGMASTER_IMPALEMENT, "slow_percent", level);
        let slow_dur = self.ab_ticks(caster, &RINGMASTER_IMPALEMENT, "slow_duration", level);
        self.apply_ability_mod(
            victim,
            ModifierKind::StatMod {
                effect: EffectId::RINGMASTER_IMPALEMENT_SLOW,
                dispel: Dispel::Basic,
                delta: StatDelta {
                    move_speed_pct: -(slow_pct as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::IMPALEMENT_ARTS,
            Some(slow_dur),
        );
        let bleed_dur = self.ab_ticks(caster, &RINGMASTER_IMPALEMENT, "bleed_duration", level);
        let interval = self
            .ab_ticks(caster, &RINGMASTER_IMPALEMENT, "tick_interval", level)
            .max(1) as u16;
        let tick_dmg = if self.kind.get(victim) == Some(&UnitKind::Hero) {
            let pct = self.ab_int(caster, &RINGMASTER_IMPALEMENT, "bleed_health_pct", level);
            let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
            (i64::from(max_hp) * i64::from(pct) / 100) as i32
        } else {
            self.ab_int(caster, &RINGMASTER_IMPALEMENT, "bleed_creep_dps", level)
        };
        self.apply_ability_mod(
            victim,
            ModifierKind::Periodic {
                effect: EffectId::RINGMASTER_IMPALEMENT_BLEED,
                dispel: Dispel::Basic,
                interval_ticks: interval,
                amount: tick_dmg.max(1),
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::IMPALEMENT_ARTS,
            Some(bleed_dur),
        );
        self.refresh_stats_of(victim);
    }

    // -------------------------------------------------------------------------
    // Shard — Spotlight
    // -------------------------------------------------------------------------

    pub(crate) fn cast_spotlight(&mut self, caster: Entity, target: Target) -> bool {
        let Some((origin, center, side)) =
            self.validate_point_cast(caster, AbilityId::SPOTLIGHT, target, None)
        else {
            return false;
        };
        let duration = self.ab_ticks(caster, &RINGMASTER_SPOTLIGHT, "duration", 0);
        if self.ringmaster.spotlights.len() == MAX_SPOTLIGHTS {
            let evicted = self.ringmaster.spotlights.remove(0);
            self.end_spotlight(evicted);
        }
        self.ringmaster.spotlights.push(SpotlightZone {
            caster,
            origin,
            center,
            side,
            ticks_left: duration as u16,
            age: 0,
            contacts: Vec::new(),
        });
        true
    }

    fn spotlight_beams(&self, zone: &SpotlightZone) -> [Vec2; 3] {
        let caster = zone.caster;
        let distance = rules::units(self.ab_int(caster, &RINGMASTER_SPOTLIGHT, "initial_speed", 0));
        let advance = Fixed {
            raw: (i64::from(distance.raw) * i64::from(zone.age)
                / i64::from(rules::TICKS_PER_SECOND))
            .clamp(0, i64::from(i32::MAX)) as i32,
        };
        let radius = rules::units(self.ab_int(caster, &RINGMASTER_SPOTLIGHT, "sweep_radius", 0));
        let radians = i64::from(
            self.ab_val(caster, &RINGMASTER_SPOTLIGHT, "sweep_speed", 0)
                .0,
        );
        let angle =
            radians * i64::from(zone.age) * 65_536 / (6_283 * i64::from(rules::TICKS_PER_SECOND));
        [0, 21_845, 43_691].map(|offset| {
            let on_orbit = point_ahead(
                zone.center,
                Angle {
                    brads: (angle + offset) as u16,
                },
                radius,
            );
            bota_core::move_towards(zone.origin, on_orbit, advance)
        })
    }

    fn illuminate_spotlight_targets(&mut self, zone: &mut SpotlightZone) {
        let beams = self.spotlight_beams(zone);
        let radius = self.ab_int(zone.caster, &RINGMASTER_SPOTLIGHT, "radius", 0);
        let linger = self.ab_ticks(zone.caster, &RINGMASTER_SPOTLIGHT, "linger_duration", 0);
        let miss = self.ab_int(zone.caster, &RINGMASTER_SPOTLIGHT, "miss_chance", 0);
        for beam in beams {
            for enemy in self.enemies_in_radius(zone.caster, beam, radius, true) {
                if let Some((_, expiry)) = zone.contacts.iter_mut().find(|(unit, _)| *unit == enemy)
                {
                    *expiry = self.tick + linger;
                } else if zone.contacts.len() < MAX_SPOTLIGHT_CONTACTS {
                    zone.contacts.push((enemy, self.tick + linger));
                } else {
                    continue;
                }
                self.apply_ability_mod(
                    enemy,
                    ModifierKind::StatMod {
                        effect: EffectId::RINGMASTER_SPOTLIGHT_DEBUFF,
                        dispel: Dispel::No,
                        delta: StatDelta {
                            evasion_pct: -(miss as i16),
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(zone.caster),
                    AbilityId::SPOTLIGHT,
                    Some(linger),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }

    fn tick_spotlight_contacts(&mut self, zone: &mut SpotlightZone) {
        zone.contacts
            .retain(|&(unit, expiry)| self.tick < expiry && self.alive(unit));
        let interval = self
            .ab_ticks(zone.caster, &RINGMASTER_SPOTLIGHT, "pulse_interval", 0)
            .max(1);
        if !u32::from(zone.age).is_multiple_of(interval) {
            return;
        }
        let pct = self.ab_int(
            zone.caster,
            &RINGMASTER_SPOTLIGHT,
            "illusion_percent_damage",
            0,
        );
        for &(unit, _) in &zone.contacts {
            let Some(at) = self.pos(unit) else { continue };
            self.add_fow_viewer_with_truesight(zone.side, at, 32, rules::units(32), interval);
            if !self.wears_illusion(unit) {
                continue;
            }
            let max_hp = self
                .stats
                .get(unit)
                .map_or(0, |stats| stats.max_hp.to_int());
            let amount = i64::from(max_hp) * i64::from(pct) * i64::from(interval)
                / (100 * i64::from(rules::TICKS_PER_SECOND));
            self.hits.push_back(
                crate::game::Hit::spell(
                    Some(zone.caster),
                    Some(Inflictor::Ability(AbilityId::SPOTLIGHT)),
                    unit,
                    amount as i32,
                    DamageKind::Pure,
                    rules::NOMINAL_BP,
                )
                .with_removal(true)
                .with_pierces_immunity(true),
            );
        }
    }

    fn end_spotlight(&mut self, zone: SpotlightZone) {
        for (unit, _) in zone.contacts {
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Expired, |held| {
                held.kind.effect_id() == EffectId::RINGMASTER_SPOTLIGHT_DEBUFF
                    && held.source == Some(zone.caster)
            });
        }
    }

    // -------------------------------------------------------------------------
    // R — Wheel of Wonder
    // -------------------------------------------------------------------------

    pub(crate) fn cast_wheel_of_wonder(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, mut to, _)) =
            self.validate_point_cast(caster, AbilityId::WHEEL_OF_WONDER, target, None)
        else {
            return false;
        };
        let minimum = rules::units(self.ab_int(caster, &RINGMASTER_WHEEL, "min_range", level));
        if from.within(to, minimum) {
            let facing = if from == to {
                self.transform
                    .get(caster)
                    .map_or(Angle::default(), |transform| transform.facing)
            } else {
                facing_towards(from, to)
            };
            to = bota_core::clamp_to_map(point_ahead(from, facing, minimum));
        }
        let speed = self.ab_int(caster, &RINGMASTER_WHEEL, "projectile_speed", level);
        let radius = self.ab_int(caster, &RINGMASTER_WHEEL, "mesmerize_radius", level);
        let trap_dur = self.ab_ticks(caster, &RINGMASTER_WHEEL, "trap_duration", level) as u16;
        if self.ringmaster.wheels.len() >= MAX_WHEELS {
            let evicted = self.ringmaster.wheels.remove(0);
            self.end_wheel(&evicted);
        }
        let token = (1..=MAX_WHEELS as i32)
            .find(|token| {
                self.ringmaster
                    .wheels
                    .iter()
                    .all(|wheel| wheel.token != *token)
            })
            .expect("one wheel token is available");
        self.ringmaster.wheels.push(WheelBeacon {
            token,
            caster,
            pos: from,
            target: to,
            speed_per_tick: Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32),
            rolling: true,
            level: level as u8,
            radius,
            trap_ticks_left: trap_dur,
            detonate_ticks_left: None,
            aura_timer: 0,
            face_progress: Vec::new(),
            mesmerized: Vec::new(),
            aura_targets: Vec::new(),
            knocked: Vec::new(),
        });
        true
    }

    fn explode_wheel(&mut self, wheel: &WheelBeacon) {
        let lvl = usize::from(wheel.level);
        let dmg = self.ab_int(wheel.caster, &RINGMASTER_WHEEL, "explosion_damage", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(wheel.caster), DamageKind::Magical);
        for enemy in self.enemies_in_radius(wheel.caster, wheel.pos, wheel.radius, true) {
            self.push_spell_hit(
                Some(wheel.caster),
                AbilityId::WHEEL_OF_WONDER,
                enemy,
                dmg,
                DamageKind::Magical,
                amp,
            );
        }
        self.end_wheel(wheel);
    }

    fn end_wheel(&mut self, wheel: &WheelBeacon) {
        for &unit in wheel.mesmerized.iter().chain(&wheel.aura_targets) {
            if self.remove_modifiers_where(unit, crate::game::RemovalReason::Expired, |held| {
                matches!(
                    held.kind.effect_id(),
                    EffectId::RINGMASTER_WHEEL_MESMERIZE | EffectId::RINGMASTER_WHEEL_SLOW
                ) && held.cached_radius == Some(wheel.token)
            }) != 0
            {
                self.refresh_stats_of(unit);
            }
        }
    }

    pub(super) fn mesmerized_destination(&self, unit: Entity) -> Option<Vec2> {
        if self.is_debuff_immune(unit) {
            return None;
        }
        let mods = self.modifiers.get(unit)?;
        let token = mods.active().find_map(|held| {
            (held.kind.effect_id() == EffectId::RINGMASTER_WHEEL_MESMERIZE && !self.disabled(held))
                .then_some(held.cached_radius)
                .flatten()
        })?;
        self.ringmaster
            .wheels
            .iter()
            .find(|wheel| wheel.token == token)
            .map(|wheel| wheel.pos)
    }

    // -------------------------------------------------------------------------
    // Innate — Dark Carnival Barker (Souvenirs)
    // -------------------------------------------------------------------------

    pub(crate) fn on_hero_death_ringmaster(&mut self, dead: Entity) {
        if self.kind.get(dead) != Some(&UnitKind::Hero) || self.wears_illusion(dead) {
            return;
        }
        let (Some(dead_side), Some(dead_pos)) = (self.team.get(dead).copied(), self.pos(dead))
        else {
            return;
        };
        if self.has_ability_or_innate(dead, AbilityId::DARK_CARNIVAL_SOUVENIRS)
            && !self.broken(dead)
            && self
                .ringmaster
                .souvenirs
                .iter()
                .find(|s| s.unit == dead)
                .is_none_or(|s| s.charges == 0)
        {
            self.grant_souvenir_charge(dead);
        }
        let mut earners = Vec::new();
        for u in self.entities.iter() {
            if u == dead
                || !self.alive(u)
                || self.wears_illusion(u)
                || self.broken(u)
                || self.team.get(u) == Some(&dead_side)
                || !self.has_ability_or_innate(u, AbilityId::DARK_CARNIVAL_SOUVENIRS)
            {
                continue;
            }
            let range = self.ab_int(
                u,
                &RINGMASTER_DARK_CARNIVAL_SOUVENIRS,
                "souvenir_collection_range",
                0,
            );
            if self
                .pos(u)
                .is_some_and(|p| p.within(dead_pos, rules::units(range)))
            {
                earners.push(u);
            }
        }
        for earner in earners {
            self.grant_souvenir_charge(earner);
        }
    }

    fn pick_random_souvenir(&mut self, unit: Entity) -> AbilityId {
        let mut stream =
            self.rng
                .for_unit(Purpose::ItemProc, wire_id(unit), (self.tick & 0xff) as u8);
        let idx = stream.below(SOUVENIR_POOL.len() as u32) as usize;
        SOUVENIR_POOL[idx]
    }

    pub(crate) fn grant_souvenir_charge(&mut self, unit: Entity) {
        let rolled = self.pick_random_souvenir(unit);
        let idx = if let Some(i) = self
            .ringmaster
            .souvenirs
            .iter()
            .position(|s| s.unit == unit)
        {
            i
        } else {
            self.ringmaster.souvenirs.push(SouvenirTracker {
                unit,
                charges: 0,
                current: None,
            });
            self.ringmaster.souvenirs.len() - 1
        };
        let tracker = &mut self.ringmaster.souvenirs[idx];
        tracker.charges = tracker.charges.saturating_add(1).min(99);
        if tracker.current.is_none() {
            tracker.current = Some(rolled);
        }
        let active_id = tracker.current.unwrap_or(rolled);
        let charges = tracker.charges;
        self.set_souvenir_slot(unit, active_id);
        self.sync_souvenir_stack_modifier(unit, charges);
    }

    pub(crate) fn current_souvenir(&self, unit: Entity) -> Option<AbilityId> {
        self.ringmaster
            .souvenirs
            .iter()
            .find(|held| held.unit == unit)?
            .current
    }

    pub(crate) fn is_souvenir_slot(id: AbilityId) -> bool {
        id == AbilityId::EMPTY_SOUVENIR || Self::is_ringmaster_souvenir(id)
    }

    fn set_souvenir_slot(&mut self, unit: Entity, id: AbilityId) {
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|held| Self::is_souvenir_slot(held.id))
        {
            slot.id = id;
            slot.level = 1;
        }
    }

    fn sync_souvenir_stack_modifier(&mut self, unit: Entity, charges: u8) {
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::RINGMASTER_SOUVENIR_CHARGES
        });
        if charges > 0 {
            self.apply_ability_mod(
                unit,
                ModifierKind::Stacks {
                    effect: EffectId::RINGMASTER_SOUVENIR_CHARGES,
                    dispel: Dispel::No,
                    stacks: u16::from(charges),
                    max_stacks: 99,
                    per_stack: StatDelta::ZERO,
                },
                Some(unit),
                AbilityId::DARK_CARNIVAL_SOUVENIRS,
                None,
            );
        }
    }

    fn consume_souvenir_charge(&mut self, unit: Entity, expected: AbilityId) -> bool {
        let Some(idx) = self
            .ringmaster
            .souvenirs
            .iter()
            .position(|s| s.unit == unit && s.charges > 0 && s.current == Some(expected))
        else {
            return false;
        };
        let next_roll = self.pick_random_souvenir(unit);
        let tracker = &mut self.ringmaster.souvenirs[idx];
        tracker.charges -= 1;
        let left = tracker.charges;
        tracker.current = (left > 0).then_some(next_roll);
        let slot = tracker.current.unwrap_or(AbilityId::EMPTY_SOUVENIR);
        self.set_souvenir_slot(unit, slot);
        self.sync_souvenir_stack_modifier(unit, left);
        true
    }

    pub(crate) fn cast_funhouse_mirror(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.consume_souvenir_charge(caster, AbilityId::FUNHOUSE_MIRROR)
        {
            return false;
        }
        if self.ringmaster.mirror_splits.len() == MAX_RINGMASTER_CHANNELS {
            let evicted = self.ringmaster.mirror_splits.remove(0);
            self.remove_modifiers_where(
                evicted.caster,
                crate::game::RemovalReason::Expired,
                mirror_phase,
            );
            self.refresh_stats_of(evicted.caster);
        }
        let duration = self.ab_ticks(caster, &RINGMASTER_FUNHOUSE_MIRROR, "invuln_duration", 0);
        self.disjoint_tracking_projectiles(caster);
        self.call_off_aims_at(caster);
        self.apply_ability_mod(
            caster,
            ModifierKind::MantaPhase,
            Some(caster),
            AbilityId::FUNHOUSE_MIRROR,
            Some(duration),
        );
        self.ringmaster.mirror_splits.push(MirrorSplit {
            caster,
            land_tick: self.tick + duration,
        });
        self.refresh_stats_of(caster);
        true
    }

    fn finish_mirror_split(&mut self, caster: Entity) {
        if !self.alive(caster) {
            return;
        }
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let dur = self.ab_ticks(caster, &RINGMASTER_FUNHOUSE_MIRROR, "illusion_duration", 0);
        let melee = self
            .def
            .get(caster)
            .is_some_and(|d| d.0.attack_range <= 200);
        let dealt_key = if melee {
            "tooltip_damage_outgoing_melee"
        } else {
            "tooltip_damage_outgoing_ranged"
        };
        let dealt_pct = self.ab_int(caster, &RINGMASTER_FUNHOUSE_MIRROR, dealt_key, 0);
        let taken_pct = self.ab_int(
            caster,
            &RINGMASTER_FUNHOUSE_MIRROR,
            "tooltip_damage_incoming_total_pct",
            0,
        );
        let spawn_pos = self
            .resolve_landing_for(caster, pos + Vec2::from_ints(72, 0))
            .at;
        let _ = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: caster,
            pos: spawn_pos,
            facing: self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing),
            dealt_bp: dealt_pct * 100,
            taken_bp: taken_pct * 100,
            item_potency: ItemPotency::from_percent(25),
            lifetime: IllusionLifetime::OnIllusion(dur),
            inflictor: Some(Inflictor::Ability(AbilityId::FUNHOUSE_MIRROR)),
            bounty_override: None,
            copy_hp_mana: true,
        });
    }

    pub(crate) fn cast_strongman_tonic(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::STRONGMAN_TONIC, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster)
            || !self.consume_souvenir_charge(caster, AbilityId::STRONGMAN_TONIC)
        {
            return false;
        }
        let base_str = self.ab_int(
            caster,
            &RINGMASTER_STRONGMAN_TONIC,
            "strength_bonus_base",
            0,
        );
        let per_lvl = self.ab_int(
            caster,
            &RINGMASTER_STRONGMAN_TONIC,
            "strength_bonus_per_level",
            0,
        );
        let lvl = i32::from(self.level.get(caster).map_or(1, |l| l.0));
        let dur = self.ab_ticks(caster, &RINGMASTER_STRONGMAN_TONIC, "duration", 0);
        let speed = self.ab_int(caster, &RINGMASTER_STRONGMAN_TONIC, "projectile_speed", 0);
        let buff = ModifierKind::StatMod {
            effect: EffectId::RINGMASTER_STRONGMAN_TONIC,
            dispel: Dispel::Basic,
            delta: StatDelta {
                str_delta: (base_str + per_lvl * lvl) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        self.spawn_spell_projectile(
            caster,
            uc.target,
            AbilityId::STRONGMAN_TONIC,
            speed,
            false,
            0,
            DamageKind::Magical,
            0,
            Some(buff),
            dur,
            0,
            false,
            false,
        );
        true
    }

    pub(super) fn track_strongman_tonic(&mut self, source: Entity, on: Entity, buff: ModifierKind) {
        let ModifierKind::StatMod { delta, .. } = buff else {
            return;
        };
        let full = self.ab_ticks(
            source,
            &RINGMASTER_STRONGMAN_TONIC,
            "effect_strength_max_duration",
            0,
        );
        let duration = self.ab_ticks(source, &RINGMASTER_STRONGMAN_TONIC, "duration", 0);
        self.ringmaster.tonics.retain(|dose| dose.target != on);
        if self.ringmaster.tonics.len() == MAX_RINGMASTER_CHARGES {
            let evicted = self.ringmaster.tonics.remove(0);
            self.remove_strongman_dose(evicted);
        }
        self.ringmaster.tonics.push(StrongmanDose {
            source,
            target: on,
            strength: delta.str_delta,
            decay_ticks: duration.saturating_sub(full).max(1),
        });
    }

    fn tick_strongman_tonics(&mut self) {
        let mut tonics = std::mem::take(&mut self.ringmaster.tonics);
        tonics.retain(|dose| {
            let Some(modifiers) = self.modifiers.get_mut(dose.target) else {
                return false;
            };
            let Some(held) = modifiers
                .0
                .iter_mut()
                .find(|held| strongman_held(held, dose.source))
            else {
                return false;
            };
            let (Some(ticks), ModifierKind::StatMod { delta, .. }) =
                (held.ticks_left, &mut held.kind)
            else {
                return false;
            };
            let left = i64::from(ticks.min(dose.decay_ticks));
            delta.str_delta =
                (i64::from(dose.strength) * left / i64::from(dose.decay_ticks)) as i16;
            ticks > 0
        });
        self.ringmaster.tonics = tonics;
    }

    fn remove_strongman_dose(&mut self, dose: StrongmanDose) {
        self.remove_modifiers_where(dose.target, crate::game::RemovalReason::Expired, |held| {
            strongman_held(held, dose.source)
        });
        self.refresh_stats_of(dose.target);
    }

    pub(crate) fn cast_whoopee_cushion(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.consume_souvenir_charge(caster, AbilityId::WHOOPEE_CUSHION)
        {
            return false;
        }
        let (Some(origin), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let dist = self.ab_int(caster, &RINGMASTER_WHOOPEE_CUSHION, "leap_distance", 0);
        let aim = point_ahead(origin, facing, rules::units(dist));
        let landed = self.resolve_landing_for(caster, aim).at;
        if let Some(tr) = self.transform.get_mut(caster) {
            tr.pos = landed;
        }
        let cloud_r = self.ab_int(caster, &RINGMASTER_WHOOPEE_CUSHION, "fart_cloud_radius", 0);
        let cloud_dur = self.ab_ticks(
            caster,
            &RINGMASTER_WHOOPEE_CUSHION,
            "fart_cloud_duration",
            0,
        );
        let slow = self.ab_int(caster, &RINGMASTER_WHOOPEE_CUSHION, "fart_cloud_slow", 0);
        let linger = self.ab_ticks(
            caster,
            &RINGMASTER_WHOOPEE_CUSHION,
            "fart_cloud_aura_linger_duration",
            0,
        );
        self.spawn_ground_zone(GroundZone {
            owner: caster,
            team: side,
            ability: AbilityId::WHOOPEE_CUSHION,
            center: origin,
            radius: cloud_r,
            remaining_ticks: cloud_dur,
            interval_ticks: 3,
            next_tick_in: 1,
            damage: 0,
            damage_kind: DamageKind::Magical,
            damage_amp_bp: rules::NOMINAL_BP,
            is_heal: false,
            affect_enemies: true,
            affect_allies: false,
            pierces_bkb: false,
            heroes_only: false,
            modifier: Some(ModifierKind::StatMod {
                effect: EffectId::RINGMASTER_WHOOPEE_CUSHION_SLOW,
                dispel: Dispel::No,
                delta: StatDelta {
                    move_speed_pct: slow as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            }),
            modifier_ticks: linger,
            vision_radius: 0,
        });
        true
    }

    pub(crate) fn cast_summon_unicycle(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.consume_souvenir_charge(caster, AbilityId::SUMMON_UNICYCLE)
        {
            return false;
        }
        let dur = self.ab_ticks(caster, &RINGMASTER_SUMMON_UNICYCLE, "mount_duration", 0);
        let grace = self.ab_ticks(
            caster,
            &RINGMASTER_SUMMON_UNICYCLE,
            "damage_grace_period",
            0,
        ) as u16;
        let thresh = self.ab_int(caster, &RINGMASTER_SUMMON_UNICYCLE, "damage_threshold", 0);
        let base_ms = self
            .stats
            .get(caster)
            .map_or(310, |s| s.move_speed.to_int());
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::RINGMASTER_UNICYCLE,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::UNBOUNDED_SPEED,
                stackable: false,
            },
            Some(caster),
            AbilityId::SUMMON_UNICYCLE,
            Some(dur),
        );
        self.ringmaster.unicycles.retain(|u| u.unit != caster);
        if self.ringmaster.unicycles.len() == MAX_RINGMASTER_CHANNELS {
            self.dismount_unicycle(self.ringmaster.unicycles[0].unit);
        }
        self.ringmaster.unicycles.push(UnicycleRide {
            unit: caster,
            grace_ticks_left: grace,
            damage_threshold: thresh,
            base_speed: base_ms,
            mounted_tick: self.tick,
        });
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn on_damage_ringmaster(
        &mut self,
        victim: Entity,
        source: Option<Entity>,
        dealt: i32,
    ) {
        if dealt <= 0 || self.ringmaster.unicycles.is_empty() {
            return;
        }
        let Some(src) = source else {
            return;
        };
        if self.kind.get(src) != Some(&UnitKind::Hero)
            || self.team.get(src) == self.team.get(victim)
        {
            return;
        }
        let dismount = self
            .ringmaster
            .unicycles
            .iter()
            .any(|u| u.unit == victim && u.grace_ticks_left == 0 && dealt > u.damage_threshold);
        if dismount {
            self.dismount_unicycle(victim);
        }
    }

    pub(crate) fn dismount_unicycle(&mut self, unit: Entity) {
        self.ringmaster.unicycles.retain(|ride| ride.unit != unit);
        self.clear_unicycle_modifier(unit);
    }

    fn clear_unicycle_modifier(&mut self, unit: Entity) {
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::RINGMASTER_UNICYCLE
        }) > 0
        {
            self.refresh_stats_of(unit);
        }
    }

    // -------------------------------------------------------------------------
    // Per-tick (split cleanly <= 70 LOC each) & Teardown
    // -------------------------------------------------------------------------

    pub(crate) fn tick_ringmaster(&mut self) {
        if self.ringmaster.is_empty() {
            return;
        }
        self.tick_ringmaster_charges();
        self.tick_ringmaster_unicycles();
        self.tick_mirror_splits();
        self.tick_strongman_tonics();
        self.tick_ringmaster_boxes();
        self.tick_ringmaster_daggers();
        self.tick_ringmaster_spotlights();
        self.tick_ringmaster_wheels();
    }

    fn tick_ringmaster_charges(&mut self) {
        for ch in &mut self.ringmaster.charges {
            if ch.charges < ch.max_charges && ch.restore_ticks > 0 {
                ch.restore_ticks -= 1;
                if ch.restore_ticks == 0 {
                    ch.charges += 1;
                    if ch.charges < ch.max_charges {
                        ch.restore_ticks = ch.restore_total;
                    }
                }
            }
        }
    }

    fn tick_mirror_splits(&mut self) {
        let mut splits = std::mem::take(&mut self.ringmaster.mirror_splits);
        splits.retain(|split| {
            if self.tick < split.land_tick {
                return true;
            }
            self.finish_mirror_split(split.caster);
            false
        });
        self.ringmaster.mirror_splits = splits;
    }

    fn tick_ringmaster_unicycles(&mut self) {
        let mut rides = std::mem::take(&mut self.ringmaster.unicycles);
        rides.retain_mut(|ride| {
            if !self.alive(ride.unit) || !self.has_effect(ride.unit, EffectId::RINGMASTER_UNICYCLE)
            {
                return false;
            }
            let attacking = self.action.get(ride.unit).is_some_and(|action| {
                matches!(action.state, crate::game::ActionState::Attack { .. })
            });
            let collision = self.motion.get(ride.unit).is_some_and(|motion| {
                motion.blocked.is_some() || motion.stalled > 0 || motion.trace.is_some()
            });
            if attacking || self.is_channelling(ride.unit) || collision {
                self.clear_unicycle_modifier(ride.unit);
                return false;
            }
            self.accelerate_unicycle(*ride);
            ride.grace_ticks_left = ride.grace_ticks_left.saturating_sub(1);
            true
        });
        self.ringmaster.unicycles = rides;
    }

    fn accelerate_unicycle(&mut self, ride: UnicycleRide) {
        let maximum = self.ab_int(ride.unit, &RINGMASTER_SUMMON_UNICYCLE, "max_speed", 0);
        let acceleration = self.ab_int(ride.unit, &RINGMASTER_SUMMON_UNICYCLE, "acceleration", 0);
        let elapsed = (self.tick - ride.mounted_tick) as i32;
        let speed = (acceleration * elapsed / rules::TICKS_PER_SECOND as i32)
            .min((maximum - ride.base_speed).max(0));
        if let Some(modifiers) = self.modifiers.get_mut(ride.unit)
            && let Some(held) = modifiers
                .0
                .iter_mut()
                .find(|held| held.kind.effect_id() == EffectId::RINGMASTER_UNICYCLE)
            && let ModifierKind::StatMod { ref mut delta, .. } = held.kind
        {
            delta.move_speed = speed as i16;
        }
    }

    fn tick_ringmaster_boxes(&mut self) {
        if self.ringmaster.boxes.is_empty() {
            return;
        }
        let mut popped = Vec::new();
        let mut i = 0;
        while i < self.ringmaster.boxes.len() {
            let bx = self.ringmaster.boxes[i];
            let has_buff = self.alive(bx.target)
                && self.modifiers.get(bx.target).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == EffectId::RINGMASTER_ESCAPE_ACT)
                });
            let out = self
                .pos(bx.target)
                .is_none_or(|p| !p.within(bx.origin, self.widened_of(bx.caster, bx.leash_radius)));
            if !has_buff || out {
                popped.push(self.ringmaster.boxes.remove(i));
            } else {
                i += 1;
            }
        }
        for bx in popped {
            self.pop_escape_box(bx);
        }
    }

    fn tick_ringmaster_daggers(&mut self) {
        if self.ringmaster.daggers.is_empty() {
            return;
        }
        let mut daggers = std::mem::take(&mut self.ringmaster.daggers);
        let mut kept = Vec::with_capacity(daggers.len());
        for mut d in daggers.drain(..) {
            let step = d.speed_per_tick.min(d.remaining_dist);
            if step <= Fixed::ZERO {
                continue;
            }
            let prev = d.pos;
            d.pos = Vec2 {
                x: d.pos.x
                    + Fixed {
                        raw: (i64::from(step.raw) * i64::from(d.dir_x_milli) / 1000) as i32,
                    },
                y: d.pos.y
                    + Fixed {
                        raw: (i64::from(step.raw) * i64::from(d.dir_y_milli) / 1000) as i32,
                    },
            };
            d.remaining_dist -= step;
            let vision = self.ab_int(
                d.caster,
                &RINGMASTER_IMPALEMENT,
                "dagger_vision",
                usize::from(d.level),
            );
            if let Some(side) = self.team.get(d.caster).copied() {
                self.add_fow_viewer(side, d.pos, vision, 2);
            }
            let mut contacts = self.enemies_in_line(d.caster, prev, d.pos, d.width, true);
            contacts
                .sort_by_key(|&victim| self.dagger_contact(d.caster, victim, prev, d.pos, d.width));
            for v in contacts {
                if d.hit.contains(&v) {
                    continue;
                }
                d.hit.push(v);
                self.apply_impalement_hit(d.caster, v, usize::from(d.level));
                d.remaining_hits = d.remaining_hits.saturating_sub(1);
                if d.remaining_hits == 0 {
                    break;
                }
            }
            if d.remaining_hits > 0 && d.remaining_dist > Fixed::ZERO {
                kept.push(d);
            }
        }
        self.ringmaster.daggers = kept;
    }

    fn dagger_contact(
        &self,
        caster: Entity,
        victim: Entity,
        from: Vec2,
        to: Vec2,
        width: i32,
    ) -> i64 {
        let at = self.pos(victim).unwrap_or(from);
        let length = |point: Vec2| (i64::from(point.x.raw), i64::from(point.y.raw));
        let (dx, dy) = length(to - from);
        let (x, y) = length(at - from);
        let distance = isqrt64(dx * dx + dy * dy).max(1);
        let along = (dx * x + dy * y) / distance;
        let across = (dx * y - dy * x) / distance;
        let radius = i64::from(
            (self.widened_of(caster, width)
                + self.hull.get(victim).map_or(Fixed::ZERO, |hull| hull.bound))
            .raw,
        );
        (along - isqrt64((radius * radius - across * across).max(0))).max(0)
    }

    fn tick_ringmaster_spotlights(&mut self) {
        let mut zones = std::mem::take(&mut self.ringmaster.spotlights);
        zones.retain_mut(|zone| {
            zone.age += 1;
            if zone.ticks_left > 0 {
                zone.ticks_left -= 1;
                self.illuminate_spotlight_targets(zone);
            }
            self.tick_spotlight_contacts(zone);
            zone.ticks_left > 0 || !zone.contacts.is_empty()
        });
        self.ringmaster.spotlights = zones;
    }

    fn tick_ringmaster_wheels(&mut self) {
        if self.ringmaster.wheels.is_empty() {
            return;
        }
        let mut wheels = std::mem::take(&mut self.ringmaster.wheels);
        let mut kept = Vec::with_capacity(wheels.len());
        for mut w in wheels.drain(..) {
            if w.rolling {
                self.step_rolling_wheel(&mut w);
                kept.push(w);
            } else if !self.step_active_wheel(&mut w) {
                kept.push(w);
            }
        }
        self.ringmaster.wheels = kept;
    }

    fn step_rolling_wheel(&mut self, w: &mut WheelBeacon) {
        let rx = i64::from(w.target.x.raw) - i64::from(w.pos.x.raw);
        let ry = i64::from(w.target.y.raw) - i64::from(w.pos.y.raw);
        let dist_raw = isqrt64(rx * rx + ry * ry);
        let step_raw = i64::from(w.speed_per_tick.raw);
        if dist_raw <= step_raw || dist_raw == 0 {
            w.pos = w.target;
            w.rolling = false;
        } else {
            w.pos = Vec2 {
                x: Fixed {
                    raw: (i64::from(w.pos.x.raw) + rx * step_raw / dist_raw) as i32,
                },
                y: Fixed {
                    raw: (i64::from(w.pos.y.raw) + ry * step_raw / dist_raw) as i32,
                },
            };
        }
        let lvl = usize::from(w.level);
        let radius = self.ab_int(w.caster, &RINGMASTER_WHEEL, "knockback_radius", lvl);
        let distance =
            rules::units(self.ab_int(w.caster, &RINGMASTER_WHEEL, "knockback_distance", lvl));
        let duration = self.ab_ticks(w.caster, &RINGMASTER_WHEEL, "knockback_duration", lvl);
        let height = self.ab_int(w.caster, &RINGMASTER_WHEEL, "knockback_height", lvl);
        for enemy in self.enemies_in_radius(w.caster, w.pos, radius, false) {
            if w.knocked.len() == MAX_WHEEL_CONTACTS || w.knocked.contains(&enemy) {
                continue;
            }
            if let Some(at) = self.pos(enemy) {
                let destination = point_ahead(at, facing_towards(w.pos, at), distance);
                if self.start_ability_motion(
                    enemy,
                    w.caster,
                    AbilityId::WHEEL_OF_WONDER,
                    destination,
                    duration,
                    height,
                ) {
                    w.knocked.push(enemy);
                }
            }
        }
    }

    fn step_active_wheel(&mut self, w: &mut WheelBeacon) -> bool {
        let lvl = usize::from(w.level);
        let aura_int = self
            .ab_ticks(w.caster, &RINGMASTER_WHEEL, "aura_tick_interval", lvl)
            .max(1) as u16;
        let aura_dps = self.ab_int(w.caster, &RINGMASTER_WHEEL, "aura_damage", lvl);
        let aura_slow = self.ab_int(w.caster, &RINGMASTER_WHEEL, "aura_slow", lvl);
        let face_req = self
            .ab_ticks(w.caster, &RINGMASTER_WHEEL, "face_duration", lvl)
            .max(1) as u16;
        let wheel_stun = self
            .ab_ticks(w.caster, &RINGMASTER_WHEEL, "wheel_stun", lvl)
            .max(1) as u16;
        w.aura_timer += 1;
        let do_dot = w.aura_timer >= aura_int;
        if do_dot {
            w.aura_timer = 0;
        }
        let beat_dmg = (aura_dps * i32::from(aura_int) / rules::TICKS_PER_SECOND as i32).max(1);
        let enemies = self.enemies_in_radius(w.caster, w.pos, w.radius, true);
        w.face_progress.retain(|(unit, _)| enemies.contains(unit));
        w.aura_targets.retain(|unit| {
            self.modifiers.get(*unit).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind.effect_id() == EffectId::RINGMASTER_WHEEL_SLOW
                        && held.cached_radius == Some(w.token)
                })
            })
        });
        for enemy in enemies {
            if !w.aura_targets.contains(&enemy) && w.aura_targets.len() < MAX_WHEEL_CONTACTS {
                w.aura_targets.push(enemy);
            }
            self.apply_wheel_aura(w, enemy, aura_slow, if do_dot { beat_dmg } else { 0 });
            self.check_wheel_mesmerize(w, enemy, face_req, wheel_stun);
            self.refresh_stats_of(enemy);
        }
        let explode = if let Some(ref mut det) = w.detonate_ticks_left {
            *det = det.saturating_sub(1);
            *det == 0
        } else {
            w.trap_ticks_left = w.trap_ticks_left.saturating_sub(1);
            w.trap_ticks_left == 0
        };
        if explode {
            self.explode_wheel(w);
        }
        explode
    }

    fn apply_wheel_aura(&mut self, w: &WheelBeacon, enemy: Entity, aura_slow: i32, beat_dmg: i32) {
        let amp = self.outgoing_spell_amp_bp(Some(w.caster), DamageKind::Magical);
        if w.aura_targets.contains(&enemy) {
            self.put_modifier(
                enemy,
                crate::game::Modifier {
                    cached_radius: Some(w.token),
                    ..crate::game::Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::RINGMASTER_WHEEL_SLOW,
                            dispel: Dispel::No,
                            delta: StatDelta {
                                move_speed_pct: aura_slow as i16,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                            stackable: false,
                        },
                        Some(w.caster),
                        Some(Inflictor::Ability(AbilityId::WHEEL_OF_WONDER)),
                        Some(15),
                    )
                },
            );
        }
        if beat_dmg > 0 {
            self.push_spell_hit(
                Some(w.caster),
                AbilityId::WHEEL_OF_WONDER,
                enemy,
                beat_dmg,
                DamageKind::Magical,
                amp,
            );
        }
    }

    fn check_wheel_mesmerize(
        &mut self,
        w: &mut WheelBeacon,
        enemy: Entity,
        face_req: u16,
        wheel_stun: u16,
    ) {
        if self.kind.get(enemy) != Some(&UnitKind::Hero)
            || w.mesmerized.contains(&enemy)
            || w.mesmerized.len() == MAX_WHEEL_CONTACTS
        {
            return;
        }
        let Some(tr) = self.transform.get(enemy).copied() else {
            return;
        };
        // Facing within ~85 degrees of the wheel (`vision_cone = 0.087` -> acos(0.087) ~= 85 deg).
        if facing_gap(tr.facing, facing_towards(tr.pos, w.pos)) > 15_473 {
            w.face_progress.retain(|(e, _)| *e != enemy);
            return;
        }
        let ticks = if let Some((_, t)) = w.face_progress.iter_mut().find(|(e, _)| *e == enemy) {
            *t = t.saturating_add(1);
            *t
        } else if w.face_progress.len() < MAX_WHEEL_CONTACTS {
            w.face_progress.push((enemy, 1));
            1
        } else {
            return;
        };
        if ticks >= face_req {
            w.face_progress.retain(|(unit, _)| *unit != enemy);
            w.mesmerized.push(enemy);
            let rem = *w.detonate_ticks_left.get_or_insert(wheel_stun);
            self.put_modifier(
                enemy,
                crate::game::Modifier {
                    cached_radius: Some(w.token),
                    ..crate::game::Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::RINGMASTER_WHEEL_MESMERIZE,
                            dispel: Dispel::No,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::SILENCED
                                .and(ModFlags::MUTED)
                                .and(ModFlags::DISARMED)
                                .and(ModFlags::TAUNTED),
                            stackable: true,
                        },
                        Some(w.caster),
                        Some(Inflictor::Ability(AbilityId::WHEEL_OF_WONDER)),
                        Some(u32::from(rem).max(1)),
                    )
                },
            );
        }
    }

    fn teardown_ringmaster_recipients(&mut self, entity: Entity, full: bool) {
        let mut tonics = std::mem::take(&mut self.ringmaster.tonics);
        tonics.retain(|&dose| {
            if dose.target != entity && (!full || dose.source != entity) {
                return true;
            }
            self.remove_strongman_dose(dose);
            false
        });
        self.ringmaster.tonics = tonics;
    }

    pub(crate) fn teardown_ringmaster(&mut self, entity: Entity, full: bool) {
        self.ringmaster.channels.retain(|c| c.caster != entity);
        self.teardown_ringmaster_recipients(entity, full);
        let mut boxes = std::mem::take(&mut self.ringmaster.boxes);
        boxes.retain(|&bx| {
            if bx.target != entity && (!full || bx.caster != entity) {
                return true;
            }
            self.end_escape_box(bx);
            false
        });
        self.ringmaster.boxes = boxes;
        self.ringmaster.unicycles.retain(|u| u.unit != entity);
        self.ringmaster
            .mirror_splits
            .retain(|split| split.caster != entity);
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, mirror_phase);
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::RINGMASTER_WHIP_CHANNEL
                    | EffectId::RINGMASTER_ESCAPE_ACT
                    | EffectId::RINGMASTER_UNICYCLE
            )
        });
        if full {
            self.ringmaster.daggers.retain(|d| d.caster != entity);
            let spotlights = std::mem::take(&mut self.ringmaster.spotlights);
            for zone in spotlights {
                if zone.caster == entity {
                    self.end_spotlight(zone);
                } else {
                    self.ringmaster.spotlights.push(zone);
                }
            }
            let mut wheels = std::mem::take(&mut self.ringmaster.wheels);
            wheels.retain(|wheel| {
                if wheel.caster != entity {
                    return true;
                }
                self.end_wheel(wheel);
                false
            });
            self.ringmaster.wheels = wheels;
            self.ringmaster.charges.retain(|c| c.unit != entity);
            self.ringmaster.souvenirs.retain(|s| s.unit != entity);
            self.set_souvenir_slot(entity, AbilityId::EMPTY_SOUVENIR);
            self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::RINGMASTER_SOUVENIR_CHARGES
            });
        }
    }
}

// 4^t = 2^(2t). Interpolate an integer table at eighths of the channel.
fn whip_damage(minimum: i32, ratio: i64) -> i32 {
    const SCALE: [i64; 9] = [1000, 1189, 1414, 1682, 2000, 2378, 2828, 3364, 4000];
    let at = ratio.clamp(0, 1000) * 8;
    let index = (at / 1000).min(7) as usize;
    let factor =
        SCALE[index] + (SCALE[index + 1] - SCALE[index]) * (at - index as i64 * 1000) / 1000;
    (i64::from(minimum) * factor / 1000) as i32
}

fn mirror_phase(held: &crate::game::Modifier) -> bool {
    held.kind == ModifierKind::MantaPhase
        && held.inflictor == Some(Inflictor::Ability(AbilityId::FUNHOUSE_MIRROR))
}

fn strongman_held(held: &crate::game::Modifier, source: Entity) -> bool {
    held.kind.effect_id() == EffectId::RINGMASTER_STRONGMAN_TONIC && held.source == Some(source)
}
