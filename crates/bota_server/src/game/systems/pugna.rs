//! Pugna (`npc_dota_hero_pugna`) abilities: Nether Blast, Decrepify, Nether Ward,
//! Oblivion Savant (innate + Scepter recast charges), and Life Drain.

use bota_core::heroes::pugna::NETHER_WARD_UNIT;
use bota_core::heroes::pugna::data::{
    PUGNA_DECREPIFY, PUGNA_LIFE_DRAIN, PUGNA_NETHER_BLAST, PUGNA_NETHER_WARD, PUGNA_OBLIVION_SAVANT,
};
use bota_core::{
    Dispel as CoreDispel, GoldRange, ModFlags, ModifierKind, StatDelta, kind_def, rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, Inflictor, ItemSlot, Target, Team,
    UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Entity, Event, Hit, Landed, RemovalReason, World};

/// Bounded cap on concurrent pending Nether Blasts.
pub const MAX_NETHER_BLASTS: usize = 32;
/// Bounded cap on concurrent Life Drain channels.
pub const MAX_LIFE_DRAINS: usize = 16;

/// Delayed Nether Blast explosion waiting on `delay` ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetherBlastPending {
    pub caster: Entity,
    pub side: Team,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub structure_pct: i32,
    pub damage_amp_bp: i32,
    pub ticks_left: u16,
}

state_hash!(NetherBlastPending {
    caster,
    side,
    center,
    radius,
    damage,
    structure_pct,
    damage_amp_bp,
    ticks_left
});

/// Active Nether Ward metadata for aura and mana-spent zaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetherWardEntry {
    pub ward: Entity,
    pub owner: Entity,
    pub side: Team,
    pub level: u8,
    pub radius: i32,
    pub base_damage: i32,
    pub mana_mult_milli: i32,
    pub damage_amp_bp: i32,
}

state_hash!(NetherWardEntry {
    ward,
    owner,
    side,
    level,
    radius,
    base_damage,
    mana_mult_milli,
    damage_amp_bp
});

/// Active channeled Life Drain link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeDrainLink {
    pub caster: Entity,
    pub target: Entity,
    pub ally: bool,
    pub ward_refract: bool,
    pub ward_pct: i32,
    pub level: u8,
    pub break_distance: i32,
    pub dps: i32,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub damage_amp_bp: i32,
}

state_hash!(LifeDrainLink {
    caster,
    target,
    ally,
    ward_refract,
    ward_pct,
    level,
    break_distance,
    dps,
    tick_interval,
    next_tick_in,
    damage_amp_bp
});

/// Scepter Oblivion Savant charge pool for a hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OblivionCharge {
    pub owner: Entity,
    pub charges: u8,
    pub restore_left: u16,
}

state_hash!(OblivionCharge {
    owner,
    charges,
    restore_left
});

/// A recent cast waiting out the Scepter recast buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OblivionRecast {
    caster: Entity,
    ability: AbilityId,
    ready_at: u32,
}

state_hash!(OblivionRecast {
    caster,
    ability,
    ready_at
});

/// Match-scoped Pugna runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PugnaState {
    pub blasts: Vec<NetherBlastPending>,
    pub wards: Vec<NetherWardEntry>,
    pub drains: Vec<LifeDrainLink>,
    pub oblivion_charges: Vec<OblivionCharge>,
    pub destroyed_towers: u16,
    oblivion_recasts: Vec<OblivionRecast>,
}

impl StateHash for PugnaState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.blasts.is_empty()
            && self.wards.is_empty()
            && self.drains.is_empty()
            && self.oblivion_charges.is_empty()
            && self.destroyed_towers == 0
            && self.oblivion_recasts.is_empty()
        {
            return;
        }
        fnv.u8(0x94);
        self.blasts.state_hash(fnv);
        self.wards.state_hash(fnv);
        self.drains.state_hash(fnv);
        self.oblivion_charges.state_hash(fnv);
        self.destroyed_towers.state_hash(fnv);
        self.oblivion_recasts.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for PugnaState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let caster = crate::engine::Specimen::high();
        let target = crate::engine::Specimen::low();
        Self {
            blasts: vec![NetherBlastPending {
                caster,
                side: Team::Dire,
                center: Vec2::from_ints(200, 400),
                radius: 400,
                damage: 320,
                structure_pct: 65,
                damage_amp_bp: rules::NOMINAL_BP,
                ticks_left: 24,
            }],
            wards: vec![NetherWardEntry {
                ward: target,
                owner: caster,
                side: Team::Dire,
                level: 3,
                radius: 1400,
                base_damage: 110,
                mana_mult_milli: 1600,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            drains: vec![LifeDrainLink {
                caster,
                target,
                ally: true,
                ward_refract: true,
                ward_pct: 75,
                level: 2,
                break_distance: 900,
                dps: 350,
                tick_interval: 8,
                next_tick_in: 4,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            oblivion_charges: vec![OblivionCharge {
                owner: caster,
                charges: 1,
                restore_left: 300,
            }],
            destroyed_towers: 2,
            oblivion_recasts: vec![OblivionRecast {
                caster,
                ability: AbilityId::LIFE_DRAIN,
                ready_at: 48,
            }],
        }
    }
}

impl World {
    /// Whether `unit` is a living Nether Ward belonging to `caster`'s team.
    pub(crate) fn is_allied_nether_ward(&self, caster: Entity, unit: Entity) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        self.pugna
            .wards
            .iter()
            .any(|w| w.ward == unit && w.side == side && self.alive(unit))
    }

    /// Whether `caster` may target `unit` as an allied Nether Ward for Decrepify or Shard Life Drain.
    pub(crate) fn can_target_nether_ward(
        &self,
        caster: Entity,
        ability: AbilityId,
        unit: Entity,
    ) -> bool {
        if !self.is_allied_nether_ward(caster, unit) {
            return false;
        }
        match ability {
            AbilityId::DECREPIFY => true,
            AbilityId::LIFE_DRAIN => {
                self.ab_int(caster, &PUGNA_LIFE_DRAIN, "shard_damage_pct_from_ward", 0) > 0
            }
            _ => false,
        }
    }

    /// Whether `unit` is currently channeling Life Drain with Oblivion Savant active (unbroken).
    pub(crate) fn is_channelling_oblivion_drain(&self, unit: Entity) -> bool {
        self.is_channelling(unit)
            && !self.broken(unit)
            && !self.wears_illusion(unit)
            && self.has_ability_or_innate(unit, AbilityId::OBLIVION_SAVANT)
            && self.pugna.drains.iter().any(|l| l.caster == unit)
    }

    /// Executes an immediate ability cast while channeling Life Drain via Oblivion Savant.
    pub(crate) fn cast_during_oblivion_drain(
        &mut self,
        unit: Entity,
        slot: AbilitySlot,
        target: Target,
        events: &mut Vec<Event>,
    ) -> bool {
        let id = self.ability_in(unit, slot);
        if id == AbilityId::LIFE_DRAIN || !self.is_channelling_oblivion_drain(unit) {
            return false;
        }
        let went = self.begin_ability(unit, slot, target);
        events.append(&mut self.events);
        went
    }

    /// Executes an immediate item use while channeling Life Drain via Oblivion Savant.
    pub(crate) fn use_item_during_oblivion_drain(
        &mut self,
        unit: Entity,
        slot: ItemSlot,
        target: Target,
        events: &mut Vec<Event>,
    ) -> bool {
        if !self.is_channelling_oblivion_drain(unit)
            || self.held(unit)
            || self.feared(unit)
            || self.taunted(unit)
        {
            return false;
        }
        let went = self.use_item(unit, usize::from(slot.0), target, events);
        events.append(&mut self.events);
        went
    }

    pub(crate) fn oblivion_recast_wait(&self, caster: Entity, ability: AbilityId) -> Option<u32> {
        if self.broken(caster)
            || self.wears_illusion(caster)
            || self.oblivion_savant_charges(caster) == 0
        {
            return None;
        }
        Some(
            self.pugna
                .oblivion_recasts
                .iter()
                .find(|cast| cast.caster == caster && cast.ability == ability)
                .map_or(0, |cast| cast.ready_at.saturating_sub(self.tick)),
        )
    }

    pub(crate) fn record_oblivion_cast(&mut self, caster: Entity, ability: AbilityId) {
        if !self.has_ability_or_innate(caster, AbilityId::OBLIVION_SAVANT)
            || !self.has_scepter(caster)
        {
            return;
        }
        let buffer = self.ab_ticks(caster, &PUGNA_OBLIVION_SAVANT, "recast_min_cooldown", 0);
        self.pugna
            .oblivion_recasts
            .retain(|cast| cast.caster != caster || cast.ability != ability);
        self.pugna.oblivion_recasts.push(OblivionRecast {
            caster,
            ability,
            ready_at: self.tick.saturating_add(buffer),
        });
    }

    /// Spends a charge after an accepted cast bypasses its current cooldown.
    pub(crate) fn consume_oblivion_savant_charge(&mut self, caster: Entity) {
        let charges = self.oblivion_savant_charges(caster);
        let restore_ticks = self
            .ab_ticks(
                caster,
                &PUGNA_OBLIVION_SAVANT,
                "AbilityChargeRestoreTime",
                0,
            )
            .min(u32::from(u16::MAX)) as u16;
        if let Some(entry) = self
            .pugna
            .oblivion_charges
            .iter_mut()
            .find(|entry| entry.owner == caster)
        {
            entry.charges = charges - 1;
            if entry.restore_left == 0 {
                entry.restore_left = restore_ticks;
            }
        } else {
            self.pugna.oblivion_charges.push(OblivionCharge {
                owner: caster,
                charges: charges - 1,
                restore_left: restore_ticks,
            });
        }
    }

    /// Current Scepter Oblivion Savant charges for `unit` (0 if no Scepter or innate).
    pub fn oblivion_savant_charges(&self, unit: Entity) -> u8 {
        if !self.has_scepter(unit) || !self.has_ability_or_innate(unit, AbilityId::OBLIVION_SAVANT)
        {
            return 0;
        }
        let max_charges = self
            .ab_int(unit, &PUGNA_OBLIVION_SAVANT, "AbilityCharges", 0)
            .max(0) as u8;
        if max_charges == 0 {
            return 0;
        }
        self.pugna
            .oblivion_charges
            .iter()
            .find(|c| c.owner == unit)
            .map_or(max_charges, |c| c.charges.min(max_charges))
    }

    /// Q — Nether Blast (`pugna_nether_blast`): schedules a delayed AoE Magical explosion
    /// that deals `structure_damage_mod`% damage to enemy structures and full damage to units.
    pub(crate) fn cast_nether_blast(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let idx = level.min(3);
        let Some((_from, center, side)) =
            self.validate_point_cast(caster, AbilityId::NETHER_BLAST, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &PUGNA_NETHER_BLAST, "radius", idx);
        let damage = self.ab_int(caster, &PUGNA_NETHER_BLAST, "blast_damage", idx);
        let structure_pct = self.ab_int(caster, &PUGNA_NETHER_BLAST, "structure_damage_mod", idx);
        let delay = self
            .ab_ticks(caster, &PUGNA_NETHER_BLAST, "delay", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        if self.pugna.blasts.len() >= MAX_NETHER_BLASTS {
            self.pugna.blasts.remove(0);
        }
        self.pugna.blasts.push(NetherBlastPending {
            caster,
            side,
            center,
            radius,
            damage,
            structure_pct,
            damage_amp_bp: amp,
            ticks_left: delay,
        });
        true
    }

    fn detonate_nether_blast(&mut self, blast: NetherBlastPending) {
        let widened_r = self.widened_of(blast.caster, blast.radius);
        // Magical damage hits BKB'd enemies in 7.42.
        let unit_targets = self.enemies_in_radius(blast.caster, blast.center, blast.radius, true);
        for target in unit_targets {
            self.push_spell_hit(
                Some(blast.caster),
                AbilityId::NETHER_BLAST,
                target,
                blast.damage,
                DamageKind::Magical,
                blast.damage_amp_bp,
            );
        }
        // Also damage enemy structures within widened radius at `structure_damage_mod`%.
        let struct_dmg = (i64::from(blast.damage) * i64::from(blast.structure_pct) / 100) as i32;
        if struct_dmg > 0 {
            let structures: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| {
                    self.alive(e)
                        && self
                            .team
                            .get(e)
                            .is_some_and(|&t| t != blast.side && t != Team::Neutral)
                        && self.kind.get(e).is_some_and(|&k| kind_def(k).structure)
                        && self
                            .stats
                            .get(e)
                            .is_some_and(|s| !s.invulnerable && !s.out_of_world)
                        && self.pos(e).is_some_and(|p| {
                            let bound = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                            p.within(blast.center, widened_r + bound)
                        })
                })
                .collect();
            for s in structures {
                self.push_spell_hit(
                    Some(blast.caster),
                    AbilityId::NETHER_BLAST,
                    s,
                    struct_dmg,
                    DamageKind::Magical,
                    blast.damage_amp_bp,
                );
            }
        }
    }

    /// W — Decrepify (`pugna_decrepify`): banishes an ally (or allied Nether Ward) or enemy
    /// into Ethereal form (attack immune + disarmed). Allies gain heal amp (and MS with L15R);
    /// enemies are slowed and take bonus Magical damage (`bonus_spell_damage_pct`).
    pub(crate) fn cast_decrepify(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let idx = level.min(3);
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::DECREPIFY, target, None, false)
        else {
            return false;
        };
        let ally = self.team.get(uc.target) == Some(&uc.side);
        let duration = self
            .ab_ticks(caster, &PUGNA_DECREPIFY, "AbilityDuration", idx)
            .max(1);
        let delta = if ally {
            let heal_amp = self.ab_int(caster, &PUGNA_DECREPIFY, "bonus_heal_amp_pct_allies", idx);
            let ally_ms = self.ab_int(caster, &PUGNA_DECREPIFY, "bonus_movement_speed_allies", idx);
            StatDelta {
                heal_amp_pct: heal_amp as i16,
                move_speed_pct: ally_ms as i16,
                ..StatDelta::ZERO
            }
        } else {
            let mr_cut = self.ab_int(caster, &PUGNA_DECREPIFY, "bonus_spell_damage_pct", idx);
            let slow = self.ab_int(caster, &PUGNA_DECREPIFY, "bonus_movement_speed", idx);
            StatDelta {
                magic_resist_pct: mr_cut as i16,
                move_speed_pct: slow as i16,
                ..StatDelta::ZERO
            }
        };
        self.apply_ability_mod(
            uc.target,
            ModifierKind::StatMod {
                effect: if ally {
                    EffectId::PUGNA_DECREPIFY_ALLY
                } else {
                    EffectId::PUGNA_DECREPIFY
                },
                dispel: CoreDispel::Basic,
                stackable: false,
                delta,
                flags: ModFlags::DISARMED,
            },
            Some(caster),
            AbilityId::DECREPIFY,
            Some(duration),
        );
        self.refresh_stats_of(uc.target);
        true
    }

    /// E — Nether Ward (`pugna_nether_ward`): places an immobile hit-count ward that zaps
    /// enemy casters for Magical damage scaled by mana spent.
    pub(crate) fn cast_nether_ward(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let idx = level.min(3);
        let Some((_from, spot, side)) =
            self.validate_point_cast(caster, AbilityId::NETHER_WARD, target, None)
        else {
            return false;
        };
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let ward = self.spawn_nether_ward(caster, spot, idx);
        self.prune_nether_wards();
        self.pugna.wards.push(NetherWardEntry {
            ward,
            owner: caster,
            side,
            level: idx as u8,
            radius: self.ab_int(caster, &PUGNA_NETHER_WARD, "radius", idx),
            base_damage: self.ab_int(caster, &PUGNA_NETHER_WARD, "base_damage", idx),
            mana_mult_milli: self
                .ab_val(caster, &PUGNA_NETHER_WARD, "mana_multiplier", idx)
                .0,
            damage_amp_bp: amp,
        });
        true
    }

    fn spawn_nether_ward(&mut self, caster: Entity, spot: Vec2, idx: usize) -> Entity {
        let hits = self
            .ab_int(caster, &PUGNA_NETHER_WARD, "attacks_to_destroy", idx)
            .clamp(1, i32::from(u16::MAX)) as u16;
        let duration = self
            .ab_ticks(caster, &PUGNA_NETHER_WARD, "AbilityDuration", idx)
            .max(1);
        let ward = self.spawn_timed_summon(
            caster,
            AbilityId::NETHER_WARD,
            &NETHER_WARD_UNIT,
            spot,
            duration,
            Some(hits),
            1,
        );
        let gold = self.ab_int(caster, &PUGNA_NETHER_WARD, "nether_ward_gold_bounty", idx);
        if let Some(bounty) = self.bounty.get_mut(ward) {
            bounty.gold = GoldRange::exactly(gold);
        }
        self.apply_ability_mod(
            ward,
            ModifierKind::StatMod {
                effect: EffectId::PUGNA_NETHER_WARD,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::NETHER_WARD,
            None,
        );
        self.refresh_stats_of(ward);
        self.fill_pools(ward);

        ward
    }

    /// Triggers Nether Ward zaps when `caster` spends `mana_spent > 0` on an ability or item.
    pub(crate) fn on_mana_spent_nether_ward(&mut self, caster: Entity, mana_spent: i32) {
        if mana_spent <= 0 || !self.alive(caster) || self.pugna.wards.is_empty() {
            return;
        }
        let (Some(c_pos), Some(c_side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        if c_side == Team::Neutral {
            return;
        }
        let wards: Vec<NetherWardEntry> = self
            .pugna
            .wards
            .iter()
            .copied()
            .filter(|w| w.side != c_side && self.alive(w.ward))
            .collect();
        for w in wards {
            let Some(w_pos) = self.pos(w.ward) else {
                continue;
            };
            let reach = self.widened_of(w.owner, w.radius);
            if !c_pos.within(w_pos, reach) {
                continue;
            }
            let mana_dmg = (i64::from(mana_spent) * i64::from(w.mana_mult_milli) / 1000) as i32;
            let total = w.base_damage.saturating_add(mana_dmg);
            if total > 0 {
                // Magical damage hits BKB'd enemies (mitigated by MR).
                self.push_spell_hit(
                    Some(w.owner),
                    AbilityId::NETHER_WARD,
                    caster,
                    total,
                    DamageKind::Magical,
                    w.damage_amp_bp,
                );
            }
        }
    }

    /// R — Life Drain (`pugna_life_drain`): begins channeling a tether draining HP (and mana
    /// when full HP) from an enemy, transferring HP/mana to an ally, or refracting through an
    /// allied Nether Ward with Aghanim's Shard.
    pub(crate) fn life_drain_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let level_1 = self.carried_level(caster, AbilityId::LIFE_DRAIN);
        if level_1 == 0 {
            return None;
        }
        let idx = usize::from(level_1 - 1).min(2);
        let uc = self.validate_unit_cast(caster, AbilityId::LIFE_DRAIN, target, None, false)?;
        if uc.target == caster {
            return None;
        }
        let ally = self.team.get(uc.target) == Some(&uc.side);
        let ward_refract = ally && self.is_allied_nether_ward(caster, uc.target);
        let ward_pct = self.ab_int(caster, &PUGNA_LIFE_DRAIN, "shard_damage_pct_from_ward", idx);
        if ward_refract && ward_pct <= 0 {
            return None;
        }
        let duration = self
            .ab_ticks(caster, &PUGNA_LIFE_DRAIN, "AbilityDuration", idx)
            .max(1);
        let dps = self.ab_int(caster, &PUGNA_LIFE_DRAIN, "life_drain", idx);
        let interval = self
            .ab_ticks(caster, &PUGNA_LIFE_DRAIN, "tick_rate", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let cast_range = self.reach_of(
            caster,
            self.ability_cast_range(caster, AbilityId::LIFE_DRAIN, level_1, ally),
        );
        let buffer = self.ab_int(caster, &PUGNA_LIFE_DRAIN, "drain_buffer", idx);
        let break_distance = cast_range.saturating_add(buffer);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        // A reflected cast gets one pulse. The reflector's action and channel stay in place.
        if self.item_wave_c.reflecting {
            self.push_spell_hit(
                Some(caster),
                AbilityId::LIFE_DRAIN,
                uc.target,
                Self::life_drain_tick_amount(dps, interval),
                DamageKind::Magical,
                amp,
            );
            return Some(CooldownAdjust::None);
        }

        self.start_life_drain_link(
            LifeDrainLink {
                caster,
                target: uc.target,
                ally,
                ward_refract,
                ward_pct,
                level: idx as u8,
                break_distance,
                dps,
                tick_interval: interval,
                next_tick_in: interval,
                damage_amp_bp: amp,
            },
            duration,
        );
        Some(CooldownAdjust::None)
    }

    fn start_life_drain_link(&mut self, link: LifeDrainLink, duration: u32) {
        self.life_drain_ends(link.caster, Target::None);
        if self.pugna.drains.len() >= MAX_LIFE_DRAINS {
            let oldest = self.pugna.drains[0];
            self.life_drain_ends(oldest.caster, Target::None);
        }
        for (unit, effect) in [
            (link.caster, EffectId::PUGNA_LIFE_DRAIN_CASTER),
            (link.target, EffectId::PUGNA_LIFE_DRAIN),
        ] {
            self.apply_ability_mod(
                unit,
                ModifierKind::StatMod {
                    effect,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(link.caster),
                AbilityId::LIFE_DRAIN,
                Some(duration),
            );
        }
        self.pugna.drains.push(link);
    }

    pub(crate) fn life_drain_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self.pugna.drains.iter().position(|l| l.caster == caster) else {
            return false;
        };
        let mut link = self.pugna.drains[idx];
        let valid = self.alive(caster)
            && self.alive(link.target)
            && self
                .pos(caster)
                .zip(self.pos(link.target))
                .is_some_and(|(a, b)| a.within(b, rules::units(link.break_distance)))
            && !self
                .stats
                .get(link.target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
            && (link.ally || self.can_see_of(caster, link.target));
        if !valid {
            self.life_drain_ends(caster, Target::None);
            return false;
        }
        if link.next_tick_in <= 1 {
            let tick_amt = Self::life_drain_tick_amount(link.dps, link.tick_interval);
            if link.ward_refract {
                if let Some(w_pos) = self.pos(link.target) {
                    let refract_r = PUGNA_LIFE_DRAIN.cast_range.first().copied().unwrap_or(700);
                    let refract_dmg = (i64::from(tick_amt) * i64::from(link.ward_pct) / 100) as i32;
                    let enemies = self.enemies_in_radius(caster, w_pos, refract_r, true);
                    for e in enemies {
                        if self.is_hero(e) {
                            self.push_spell_hit(
                                Some(caster),
                                AbilityId::LIFE_DRAIN,
                                e,
                                refract_dmg,
                                DamageKind::Magical,
                                link.damage_amp_bp,
                            );
                        }
                    }
                }
            } else if link.ally {
                if !self.transfer_life_drain(caster, link.target, tick_amt) {
                    self.life_drain_ends(caster, Target::None);
                    return false;
                }
            } else if self.wears_illusion(link.target) {
                self.kill_illusion(
                    caster,
                    link.target,
                    Inflictor::Ability(AbilityId::LIFE_DRAIN),
                );
                self.life_drain_ends(caster, Target::None);
                return false;
            } else {
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::LIFE_DRAIN,
                    link.target,
                    tick_amt,
                    DamageKind::Magical,
                    link.damage_amp_bp,
                );
            }
            link.next_tick_in = link.tick_interval;
        } else {
            link.next_tick_in -= 1;
        }
        self.pugna.drains[idx] = link;
        true
    }

    fn life_drain_tick_amount(dps: i32, interval: u16) -> i32 {
        (i64::from(dps) * i64::from(interval) / i64::from(rules::TICKS_PER_SECOND)) as i32
    }

    fn transfer_life_drain(&mut self, caster: Entity, ally: Entity, amount: i32) -> bool {
        let Some(stats) = self.stats.get(ally) else {
            return false;
        };
        let full_health = self
            .health
            .get(ally)
            .is_some_and(|pool| pool.hp >= stats.max_hp);
        if full_health
            && self
                .mana
                .get(ally)
                .is_none_or(|pool| pool.mana >= stats.max_mana)
        {
            return true;
        }
        if !self.above_last_point(caster) {
            return false;
        }
        let amp = self.stats.get(caster).map_or(rules::NOMINAL_BP, |stats| {
            rules::NOMINAL_BP
                .saturating_add(stats.spell_amp_bp())
                .saturating_sub(stats.spell_amp_debuff_bp)
                .max(0)
        });
        let amount = super::stats::scaled_bp(Fixed::from_int(amount), amp);
        let transferred = self.heal_or_restore_mana_pugna(caster, ally, amount);
        if transferred > Fixed::ZERO {
            // Damage uses whole points, including for transfers of fractional pools.
            let cost = (transferred.raw as u32).div_ceil(Fixed::ONE.raw as u32) as i32;
            self.push_sparing_hit(Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::LIFE_DRAIN)),
                caster,
                cost,
                DamageKind::Magical,
                rules::NOMINAL_BP,
            ));
        }
        true
    }

    pub(crate) fn life_drain_ends(&mut self, caster: Entity, _target: Target) {
        let mut targets = Vec::new();
        self.pugna.drains.retain(|l| {
            if l.caster == caster {
                targets.push(l.target);
                false
            } else {
                true
            }
        });
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::PUGNA_LIFE_DRAIN_CASTER && h.source == Some(caster)
        });
        for t in targets {
            self.remove_modifiers_where(t, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::PUGNA_LIFE_DRAIN && h.source == Some(caster)
            });
        }
    }

    fn heal_or_restore_mana_pugna(
        &mut self,
        caster: Entity,
        recipient: Entity,
        amount: Fixed,
    ) -> Fixed {
        if amount <= Fixed::ZERO || !self.alive(recipient) {
            return Fixed::ZERO;
        }
        let healed = super::restoration::heal(
            recipient,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if healed > Fixed::ZERO {
            self.tell_healed(
                (caster, Inflictor::Ability(AbilityId::LIFE_DRAIN)),
                recipient,
                healed.to_int(),
                0,
            );
        }
        let overflow = (amount - healed).max(Fixed::ZERO);
        if overflow > Fixed::ZERO
            && let Some(max_mp) = self.stats.get(recipient).map(|s| s.max_mana)
            && let Some(mp) = self.mana.get_mut(recipient)
        {
            let before = mp.mana;
            mp.mana = (mp.mana + overflow).min(max_mp);
            return healed + (mp.mana - before).max(Fixed::ZERO);
        }
        healed
    }

    /// Heals Pugna (and overflows to mana when full HP) for actual Life Drain damage dealt.
    pub(crate) fn on_damage_pugna(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0
                || blow.source == Some(blow.target)
                || blow.inflictor != Some(Inflictor::Ability(AbilityId::LIFE_DRAIN))
            {
                continue;
            }
            let Some(caster) = blow.source.filter(|&c| self.alive(c)) else {
                continue;
            };
            self.heal_or_restore_mana_pugna(caster, caster, Fixed::from_int(blow.amount));
        }
    }

    /// Advances pending Nether Blasts, Nether Ward aura, and Scepter Oblivion Savant charges.
    pub(crate) fn tick_pugna(&mut self) {
        self.tick_nether_blasts();
        self.tick_nether_wards();
        self.tick_oblivion_savant();
    }

    fn tick_nether_blasts(&mut self) {
        let mut ready_blasts = Vec::new();
        self.pugna.blasts.retain_mut(|b| {
            if b.ticks_left <= 1 {
                ready_blasts.push(*b);
                false
            } else {
                b.ticks_left -= 1;
                true
            }
        });
        for b in ready_blasts {
            self.detonate_nether_blast(b);
        }
    }

    fn prune_nether_wards(&mut self) {
        let entities = &self.entities;
        let health = &self.health;
        self.pugna.wards.retain(|w| {
            entities.contains(w.ward) && health.get(w.ward).is_some_and(|h| h.hp > Fixed::ZERO)
        });
    }

    fn tick_nether_wards(&mut self) {
        self.prune_nether_wards();
        let wards = self.pugna.wards.clone();
        let aura_linger = (rules::TICKS_PER_SECOND / 2).max(1);
        for ward in wards {
            let Some(spot) = self.pos(ward.ward) else {
                continue;
            };
            for enemy in self.enemies_in_radius(ward.owner, spot, ward.radius, true) {
                if self.kind.get(enemy) != Some(&UnitKind::Hero) {
                    continue;
                }
                self.apply_ability_mod(
                    enemy,
                    ModifierKind::StatMod {
                        effect: EffectId::PUGNA_NETHER_WARD_AURA,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(ward.owner),
                    AbilityId::NETHER_WARD,
                    Some(aura_linger),
                );
            }
        }
    }

    fn tick_oblivion_savant(&mut self) {
        self.pugna
            .oblivion_recasts
            .retain(|cast| self.tick < cast.ready_at);
        for index in (0..self.pugna.oblivion_charges.len()).rev() {
            let mut entry = self.pugna.oblivion_charges[index];
            if !self.entities.contains(entry.owner) {
                self.pugna.oblivion_charges.remove(index);
                continue;
            }
            let max_charges = self
                .ab_int(entry.owner, &PUGNA_OBLIVION_SAVANT, "AbilityCharges", 0)
                .max(0) as u8;
            if entry.charges >= max_charges {
                self.pugna.oblivion_charges.remove(index);
                continue;
            }

            entry.restore_left = entry.restore_left.saturating_sub(1);
            if entry.restore_left == 0 {
                entry.charges += 1;
                if entry.charges == max_charges {
                    self.pugna.oblivion_charges.remove(index);
                    continue;
                }
                entry.restore_left = self
                    .ab_ticks(
                        entry.owner,
                        &PUGNA_OBLIVION_SAVANT,
                        "AbilityChargeRestoreTime",
                        0,
                    )
                    .min(u32::from(u16::MAX)) as u16;
            }
            self.pugna.oblivion_charges[index] = entry;
        }
    }

    /// Cleans up Pugna runtime state on Death, Reincarnation, or ResetHero.
    pub(crate) fn teardown_pugna(&mut self, entity: Entity, full: bool) {
        self.life_drain_ends(entity, Target::None);
        let casters: Vec<_> = self
            .pugna
            .drains
            .iter()
            .filter(|link| link.target == entity)
            .map(|link| link.caster)
            .collect();
        for caster in casters {
            self.life_drain_ends(caster, Target::None);
        }
        self.pugna.wards.retain(|w| w.ward != entity);
        if full {
            self.pugna.blasts.retain(|b| b.caster != entity);
            let own_wards: Vec<Entity> = self
                .pugna
                .wards
                .iter()
                .filter(|w| w.owner == entity)
                .map(|w| w.ward)
                .collect();
            self.pugna.wards.retain(|w| w.owner != entity);
            for w in own_wards {
                if self.entities.contains(w) {
                    self.discard(w);
                }
            }
            self.pugna.oblivion_charges.retain(|c| c.owner != entity);
            self.pugna
                .oblivion_recasts
                .retain(|cast| cast.caster != entity);
        }
    }
}
