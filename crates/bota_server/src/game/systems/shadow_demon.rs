//! Shadow Demon (`npc_dota_hero_shadow_demon`): Disruption, Disseminate,
//! Shadow Poison (+ Release), Demonic Cleanse (Aghanim's Shard),
//! Demonic Purge, and Menace innate.

use bota_core::heroes::shadow_demon::data::{
    SHADOW_DEMON_DEMONIC_CLEANSE, SHADOW_DEMON_DEMONIC_PURGE, SHADOW_DEMON_DISRUPTION,
    SHADOW_DEMON_DISSEMINATE, SHADOW_DEMON_MENACE, SHADOW_DEMON_SHADOW_POISON,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, per_tick, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, Landed, LinearWave, Modifier, RemovalReason, World,
};

/// Bounded DoS cap on concurrent Disruption banishments.
pub const MAX_DISRUPTIONS: usize = 16;
/// Bounded DoS cap on concurrent Disseminate links.
pub const MAX_DISSEMINATES: usize = 16;
/// Bounded DoS cap on concurrent Shadow Poison stack tracks.
pub const MAX_POISON_TRACKS: usize = 64;
/// Bounded DoS cap on concurrent Demonic Purge / Cleanse instances.
pub const MAX_DEMONIC_PURGES: usize = 32;

/// Per-unit ability charge tracker (used for L25L Disruption and Scepter Demonic Purge/Cleanse).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowDemonCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(ShadowDemonCharges {
    unit,
    charges,
    restore_ticks
});

/// Active Disruption banishment waiting to spawn 2 illusions on expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisruptionEntry {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub active: bool,
}

state_hash!(DisruptionEntry {
    caster,
    target,
    level,
    active
});

/// Active Disseminate damage-sharing link on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisseminateLink {
    pub caster: Entity,
    pub target: Entity,
    pub reflect_pct: i32,
    pub radius: i32,
}

state_hash!(DisseminateLink {
    caster,
    target,
    reflect_pct,
    radius
});

/// Active Shadow Poison stack state on a victim for exponential burst detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowPoisonTrack {
    pub caster: Entity,
    pub victim: Entity,
    pub stacks: u8,
    pub stack_damage: i32,
    pub bonus_stack_damage: i32,
    pub max_multiply_stacks: u8,
}

state_hash!(ShadowPoisonTrack {
    caster,
    victim,
    stacks,
    stack_damage,
    bonus_stack_damage,
    max_multiply_stacks
});

/// Active Demonic Purge (enemy) or Demonic Cleanse (ally) instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemonicPurgeEntry {
    pub caster: Entity,
    pub target: Entity,
    pub is_cleanse: bool,
    pub total_ticks: u16,
    pub ticks_left: u16,
    pub end_amount: i32,
    pub max_slow: i16,
    pub min_slow: i16,
    pub applies_break: bool,
    pub apply_poison: bool,
}

state_hash!(DemonicPurgeEntry {
    caster,
    target,
    is_cleanse,
    total_ticks,
    ticks_left,
    end_amount,
    max_slow,
    min_slow,
    applies_break,
    apply_poison
});

impl DemonicPurgeEntry {
    fn effect(self) -> Ef {
        if self.is_cleanse {
            Ef::SHADOW_DEMON_DEMONIC_CLEANSE
        } else {
            Ef::SHADOW_DEMON_PURGE_SLOW
        }
    }

    fn ability(self) -> Ab {
        if self.is_cleanse {
            Ab::DEMONIC_CLEANSE
        } else {
            Ab::DEMONIC_PURGE
        }
    }

    fn dispel(self) -> Dispel {
        if self.is_cleanse {
            Dispel::Debuffs
        } else {
            Dispel::Buffs
        }
    }

    fn modifier(self, slow: i16) -> Mk {
        Mk::StatMod {
            effect: self.effect(),
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -slow,
                ..StatDelta::ZERO
            },
            flags: if self.applies_break {
                ModFlags::BROKEN
            } else {
                ModFlags::NONE
            },
        }
    }
}

/// Match-scoped Shadow Demon runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShadowDemonState {
    pub disruptions: Vec<DisruptionEntry>,
    pub disruption_charges: Vec<ShadowDemonCharges>,
    pub disseminates: Vec<DisseminateLink>,
    pub poison_tracks: Vec<ShadowPoisonTrack>,
    pub purges: Vec<DemonicPurgeEntry>,
    pub purge_charges: Vec<ShadowDemonCharges>,
}

impl StateHash for ShadowDemonState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.disruptions.is_empty()
            && self.disruption_charges.is_empty()
            && self.disseminates.is_empty()
            && self.poison_tracks.is_empty()
            && self.purges.is_empty()
            && self.purge_charges.is_empty()
        {
            return;
        }
        fnv.u8(0x6c);
        self.disruptions.state_hash(fnv);
        self.disruption_charges.state_hash(fnv);
        self.disseminates.state_hash(fnv);
        self.poison_tracks.state_hash(fnv);
        self.purges.state_hash(fnv);
        self.purge_charges.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ShadowDemonState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            disruptions: vec![DisruptionEntry {
                caster: crate::engine::Specimen::low(),
                target: crate::engine::Specimen::high(),
                level: 2,
                active: true,
            }],
            disruption_charges: Vec::new(),
            disseminates: Vec::new(),
            poison_tracks: Vec::new(),
            purges: Vec::new(),
            purge_charges: Vec::new(),
        }
    }
}

fn spend_charge(
    table: &mut Vec<ShadowDemonCharges>,
    unit: Entity,
    max_c: u8,
    restore: u16,
    cast_cd: u32,
) -> Option<u32> {
    let pos = table
        .iter()
        .position(|c| c.unit == unit)
        .unwrap_or_else(|| {
            table.push(ShadowDemonCharges {
                unit,
                charges: max_c,
                restore_ticks: 0,
            });
            table.len() - 1
        });
    let entry = &mut table[pos];
    if entry.charges == 0 {
        return None;
    }
    entry.charges -= 1;
    if entry.charges < max_c && entry.restore_ticks == 0 {
        entry.restore_ticks = restore;
    }
    if entry.charges == 0 {
        Some(u32::from(entry.restore_ticks).max(cast_cd))
    } else {
        Some(cast_cd)
    }
}

impl World {
    /// Innate Menace (`shadow_demon_menace`): attacks apply a stacking incoming-damage
    /// amplification debuff (`1.9% + 0.1% * hero_level` per stack, 8s duration, respects Break).
    pub(crate) fn on_attack_landed_shadow_demon_menace(&mut self, by: Entity, on: Entity) {
        if !self.alive(by)
            || !self.alive(on)
            || self.broken(by)
            || self.wears_illusion(by)
            || !self.foes(by, on)
            || !self.has_ability_or_innate(by, Ab::SHADOW_DEMON_MENACE)
        {
            return;
        }
        if matches!(
            self.kind.get(on).copied(),
            Some(UnitKind::Tower | UnitKind::Barracks | UnitKind::Ancient | UnitKind::Ward)
        ) {
            return;
        }
        let raw = self.ab_val(by, &SHADOW_DEMON_MENACE, "stack", 0);
        let basis_points = raw.0 / 10;
        let dur = self
            .ab_ticks(by, &SHADOW_DEMON_MENACE, "duration", 0)
            .max(1);
        self.add_modifier_stacks(
            on,
            Some(by),
            Some(Inflictor::Ability(Ab::SHADOW_DEMON_MENACE)),
            Ef::SHADOW_DEMON_MENACE,
            CoreDispel::No,
            1,
            255,
            StatDelta {
                incoming_damage_bp: basis_points,
                ..StatDelta::ZERO
            },
            Some(dur),
        );
    }

    pub(crate) fn can_target_disrupted(&self, ability: Ab, target: Entity) -> bool {
        matches!(ability, Ab::DEMONIC_PURGE | Ab::DEMONIC_CLEANSE)
            && self.stats.get(target).is_some_and(|stats| stats.disrupted)
    }

    pub(crate) fn knows_disrupted_target(
        &self,
        caster: Entity,
        ability: Ab,
        target: Entity,
    ) -> bool {
        self.can_target_disrupted(ability, target)
            && self
                .shadow_demon
                .disruptions
                .iter()
                .any(|entry| entry.active && entry.caster == caster && entry.target == target)
    }

    pub(crate) fn valid_disruption_target(
        &self,
        caster: Entity,
        ability: Ab,
        target: Entity,
    ) -> bool {
        ability != Ab::DISRUPTION || self.foes(caster, target) || !self.is_debuff_immune(target)
    }

    /// Banishes a hero and spawns two illusions of it when the banish ends.
    pub(crate) fn cast_disruption(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let on = self
            .validate_unit_cast(caster, Ab::DISRUPTION, target, None, false)?
            .target;
        let idx = level.min(3);
        let adjust = if self.item_wave_c.echo_cast {
            if !self.resolve_unit_spell_target(caster, on, Ab::DISRUPTION, true) {
                return Some(CooldownAdjust::None);
            }
            CooldownAdjust::None
        } else {
            self.spend_disruption_charge_or_cd(caster, idx)?
        };
        if let Some(at) = self
            .shadow_demon
            .disruptions
            .iter()
            .position(|d| d.target == on)
        {
            let old = self.shadow_demon.disruptions.remove(at);
            self.remove_disruption(old, RemovalReason::Replaced);
        }
        if self.shadow_demon.disruptions.len() >= MAX_DISRUPTIONS {
            let old = self.shadow_demon.disruptions.remove(0);
            self.remove_disruption(old, RemovalReason::Replaced);
        }
        let kind = Mk::StatMod {
            effect: Ef::SHADOW_DEMON_DISRUPTION,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::STUNNED.and(ModFlags::PHASED),
        };
        let duration = self.ab_ticks(caster, &SHADOW_DEMON_DISRUPTION, "disruption_duration", idx);
        let modifier = Modifier::new(
            kind,
            Some(caster),
            Some(Inflictor::Ability(Ab::DISRUPTION)),
            Some(duration),
        );
        if self.foes(caster, on) {
            self.put_modifier(on, modifier);
        } else {
            self.store_modifier(on, modifier);
        }
        let active = !self.is_debuff_immune(on);
        if active {
            self.activate_disruption(on);
        }
        self.shadow_demon.disruptions.push(DisruptionEntry {
            caster,
            target: on,
            level: idx as u8,
            active,
        });
        Some(adjust)
    }

    fn activate_disruption(&mut self, target: Entity) {
        self.disjoint(target);
        self.clear_displaced_orders(target);
        self.refresh_stats_of(target);
    }

    pub(crate) fn spend_blocked_disruption(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        self.spend_disruption_charge_or_cd(caster, level.min(3))
    }

    fn spend_disruption_charge_or_cd(
        &mut self,
        caster: Entity,
        idx: usize,
    ) -> Option<CooldownAdjust> {
        if self.wtf {
            return Some(CooldownAdjust::None);
        }
        let data = &SHADOW_DEMON_DISRUPTION;
        let max_charges = self.ab_int(caster, data, "AbilityCharges", idx);
        if max_charges > 0 {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_restore = self.ab_ticks(caster, data, "AbilityChargeRestoreTime", idx);
            let restore = self
                .cooldown_after_rate(caster, raw_restore)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let raw_cd = self.ab_ticks(caster, data, "AbilityCooldown", idx);
            let cast_cd = self.cooldown_after_rate(caster, raw_cd);
            let slot_cd = spend_charge(
                &mut self.shadow_demon.disruption_charges,
                caster,
                max_c,
                restore,
                cast_cd,
            )?;
            Some(CooldownAdjust::Set(slot_cd))
        } else {
            Some(CooldownAdjust::None)
        }
    }

    pub(crate) fn cast_disseminate(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::DISSEMINATE, target, None, false)
        else {
            return false;
        };
        let on = cast.target;
        if self.item_wave_c.echo_cast
            && !self.resolve_unit_spell_target(caster, on, Ab::DISSEMINATE, true)
        {
            return true;
        }
        self.shadow_demon.disseminates.retain(|d| d.target != on);
        if self.shadow_demon.disseminates.len() >= MAX_DISSEMINATES {
            let old = self.shadow_demon.disseminates.remove(0);
            self.remove_disseminate(old, RemovalReason::Replaced);
        }
        let idx = level.min(3);
        let data = &SHADOW_DEMON_DISSEMINATE;
        self.apply_ability_mod(
            on,
            Mk::StatMod {
                effect: Ef::SHADOW_DEMON_DISSEMINATE,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::DISSEMINATE,
            Some(self.ab_ticks(caster, data, "duration", idx)),
        );
        self.shadow_demon.disseminates.push(DisseminateLink {
            caster,
            target: on,
            reflect_pct: self.ab_int(caster, data, "damage_reflection_pct", idx),
            radius: self.ab_int(caster, data, "radius", idx),
        });
        true
    }

    pub(crate) fn on_damage_shadow_demon(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.reflected || blow.removal {
                continue;
            }
            let Some(link) = self
                .shadow_demon
                .disseminates
                .iter()
                .copied()
                .find(|link| link.target == blow.target)
            else {
                continue;
            };
            if !self.entities.contains(link.caster)
                || self.is_out_of_world(link.target)
                || !self.disseminate_active(link)
            {
                continue;
            }
            let amount = (i64::from(blow.amount) * i64::from(link.reflect_pct) / 100)
                .clamp(0, i64::from(i32::MAX)) as i32;
            if amount == 0 {
                continue;
            }
            for enemy in self.enemies_in_radius(link.caster, blow.at, link.radius, true) {
                self.push_reflected_hit(
                    Some(link.caster),
                    enemy,
                    amount,
                    blow.kind,
                    Some(Inflictor::Ability(Ab::DISSEMINATE)),
                );
            }
        }
    }

    fn disseminate_active(&self, link: DisseminateLink) -> bool {
        let immune = self.foes(link.caster, link.target) && self.is_debuff_immune(link.target);
        self.modifiers.get(link.target).is_some_and(|mods| {
            mods.active().any(|held| {
                held.kind.effect_id() == Ef::SHADOW_DEMON_DISSEMINATE
                    && held.source == Some(link.caster)
                    && !crate::game::modifier_suppressed_by_immunity(held, immune)
            })
        })
    }

    /// Sends a traveling wave that damages enemies and applies Shadow Poison stacks.
    pub(crate) fn cast_shadow_poison(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, team)) =
            self.validate_point_cast(caster, Ab::SHADOW_POISON, target, None)
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &SHADOW_DEMON_SHADOW_POISON;
        let distance = rules::units(data.cast_range[0]);
        let radius = self.ab_int(caster, data, "radius", idx);
        let facing = self
            .transform
            .get(caster)
            .map_or(Default::default(), |tr| tr.facing);
        let (x, y, _) = super::ground_wave::unit_dir_milli(from, to, facing);
        self.spawn_linear_wave(LinearWave {
            owner: caster,
            team,
            ability: Ab::SHADOW_POISON,
            origin: from,
            pos: from,
            dir: Vec2 {
                x: Fixed::from_ratio(x, 1000),
                y: Fixed::from_ratio(y, 1000),
            },
            speed_per_tick: per_tick(rules::units(self.ab_int(caster, data, "speed", idx))),
            distance_left: distance,
            total_distance: distance,
            start_radius: radius,
            end_radius: radius,
            damage: self.ab_int(caster, data, "hit_damage", idx),
            damage_kind: Dk::Magical,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            pierces_bkb: false,
            modifier: None,
            modifier_ticks: 0,
            stun_ticks: 0,
            hit: Vec::new(),
            shadow_poison_level: Some(idx as u8),
            vision_radius: self.ab_aoe(caster, data, "vision_radius", idx),
        });
        true
    }

    /// Detonates the caster's own stacks, wherever they are.
    pub(crate) fn cast_shadow_poison_release(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let mut tracks = std::mem::take(&mut self.shadow_demon.poison_tracks);
        tracks.retain(|&track| {
            if track.caster != caster {
                return true;
            }
            self.remove_poison_track(track, RemovalReason::Expired);
            false
        });
        self.shadow_demon.poison_tracks = tracks;
        true
    }

    pub(super) fn apply_shadow_poison_stack(
        &mut self,
        caster: Entity,
        victim: Entity,
        level: usize,
    ) {
        let idx = level.min(3);
        let data = &SHADOW_DEMON_SHADOW_POISON;
        let duration = self.ab_ticks(caster, data, "AbilityDuration", idx);
        let stacks = self.add_modifier_stacks(
            victim,
            Some(caster),
            Some(Inflictor::Ability(Ab::SHADOW_POISON)),
            Ef::SHADOW_DEMON_SHADOW_POISON,
            CoreDispel::No,
            1,
            255,
            StatDelta::ZERO,
            Some(duration),
        );
        let track = ShadowPoisonTrack {
            caster,
            victim,
            stacks: stacks as u8,
            stack_damage: self.ab_int(caster, data, "stack_damage", idx),
            bonus_stack_damage: self.ab_int(caster, data, "bonus_stack_damage", idx),
            max_multiply_stacks: self
                .ab_int(caster, data, "max_multiply_stacks", idx)
                .clamp(1, 10) as u8,
        };
        if let Some(existing) = self
            .shadow_demon
            .poison_tracks
            .iter_mut()
            .find(|t| t.caster == caster && t.victim == victim)
        {
            *existing = track;
        } else {
            if self.shadow_demon.poison_tracks.len() >= MAX_POISON_TRACKS {
                let old = self.shadow_demon.poison_tracks.remove(0);
                self.remove_poison_track(old, RemovalReason::Replaced);
            }
            self.shadow_demon.poison_tracks.push(track);
        }
        if self.drafted_kits.enabled
            && let Some(book) = self.abilities.get_mut(caster)
            && let Some(poison) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == Ab::SHADOW_POISON && slot.level > 0)
        {
            // Arm the release when the traveling wave actually applies poison.
            poison.auto_cast = true;
        }
    }

    fn remove_poison_track(&mut self, track: ShadowPoisonTrack, reason: RemovalReason) {
        self.remove_shadow_demon_effect(
            track.victim,
            track.caster,
            Ef::SHADOW_DEMON_SHADOW_POISON,
            reason,
        );
        if reason != RemovalReason::Expired || !self.alive(track.victim) {
            return;
        }
        let capped = track.stacks.min(track.max_multiply_stacks);
        let excess = track.stacks - capped;
        let burst = track
            .stack_damage
            .saturating_mul(1 << capped.saturating_sub(1))
            .saturating_add(track.bonus_stack_damage.saturating_mul(i32::from(excess)));
        self.push_spell_hit(
            Some(track.caster),
            Ab::SHADOW_POISON,
            track.victim,
            burst,
            Dk::Magical,
            self.outgoing_spell_amp_bp(Some(track.caster), Dk::Magical),
        );
    }

    pub(crate) fn cast_demonic_cleanse(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.has_shard(caster) {
            return None;
        }
        let on = self
            .validate_unit_cast(caster, Ab::DEMONIC_CLEANSE, target, None, false)?
            .target;
        if self.foes(caster, on) {
            return None;
        }
        let adjust = self.spend_purge_or_cleanse_charge(caster)?;
        let data = &SHADOW_DEMON_DEMONIC_CLEANSE;
        let duration = self.ab_ticks(caster, data, "AbilityDuration", 0) as u16;
        self.start_demonic_purge(DemonicPurgeEntry {
            caster,
            target: on,
            is_cleanse: true,
            total_ticks: duration,
            ticks_left: duration,
            end_amount: self.ab_int(caster, data, "purge_damage", 0),
            max_slow: 0,
            min_slow: 0,
            applies_break: false,
            apply_poison: false,
        });
        Some(adjust)
    }

    pub(crate) fn cast_demonic_purge(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let on = self
            .validate_unit_cast(caster, Ab::DEMONIC_PURGE, target, None, false)?
            .target;
        let adjust = if self.item_wave_c.echo_cast {
            if !self.resolve_unit_spell_target(caster, on, Ab::DEMONIC_PURGE, true) {
                return Some(CooldownAdjust::None);
            }
            CooldownAdjust::None
        } else {
            self.spend_purge_or_cleanse_charge(caster)?
        };
        let idx = level.min(2);
        let data = &SHADOW_DEMON_DEMONIC_PURGE;
        let mut purge = DemonicPurgeEntry {
            caster,
            target: on,
            is_cleanse: false,
            total_ticks: 0,
            ticks_left: 0,
            end_amount: self.ab_int(caster, data, "purge_damage", idx),
            max_slow: self.ab_int(caster, data, "max_slow", idx) as i16,
            min_slow: self.ab_int(caster, data, "min_slow", idx) as i16,
            applies_break: self.has_scepter(caster),
            apply_poison: self.ab_int(caster, data, "apply_poison_stacks", idx) > 0,
        };
        let duration = self.ab_ticks(caster, data, "AbilityDuration", idx);
        let amp = self.stats.get(caster).map_or(0, |s| s.debuff_amp_pct)
            + i32::from(self.item_wave_c.reflect_debuff_amp_pct);
        let resisted = super::modifiers::resisted_with_amp(
            self.stats.get(on),
            purge.modifier(purge.max_slow),
            duration,
            amp,
        )
        .clamp(1, u32::from(u16::MAX)) as u16;
        purge.total_ticks = resisted;
        purge.ticks_left = resisted;
        self.start_demonic_purge(purge);
        Some(adjust)
    }

    fn start_demonic_purge(&mut self, purge: DemonicPurgeEntry) {
        if let Some(at) = self
            .shadow_demon
            .purges
            .iter()
            .position(|p| p.target == purge.target && p.is_cleanse == purge.is_cleanse)
        {
            let old = self.shadow_demon.purges.remove(at);
            self.remove_demonic_purge(old, RemovalReason::Replaced);
        }
        if self.shadow_demon.purges.len() >= MAX_DEMONIC_PURGES {
            let old = self.shadow_demon.purges.remove(0);
            self.remove_demonic_purge(old, RemovalReason::Replaced);
        }
        self.dispel(purge.target, purge.dispel(), DispelPower::Basic);
        self.update_purge_modifier(purge);
        self.shadow_demon.purges.push(purge);
    }

    fn spend_purge_or_cleanse_charge(&mut self, caster: Entity) -> Option<CooldownAdjust> {
        if self.wtf {
            return Some(CooldownAdjust::None);
        }
        let idx = usize::from(
            self.carried_level(caster, Ab::DEMONIC_PURGE)
                .saturating_sub(1),
        )
        .min(2);
        let data = &SHADOW_DEMON_DEMONIC_PURGE;
        let max = self.ab_int(caster, data, "max_charges", idx) as u8;
        if max == 0 {
            return Some(CooldownAdjust::None);
        }
        let restore = self
            .cooldown_after_rate(
                caster,
                self.ab_ticks(caster, data, "charge_restore_time", idx),
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let cooldown = spend_charge(
            &mut self.shadow_demon.purge_charges,
            caster,
            max,
            restore,
            1,
        )?;
        self.sync_purge_cooldowns(caster, cooldown);
        Some(CooldownAdjust::Set(cooldown))
    }

    pub(crate) fn spend_blocked_demonic_purge(&mut self, caster: Entity) -> Option<CooldownAdjust> {
        self.spend_purge_or_cleanse_charge(caster)
    }

    fn sync_purge_cooldowns(&mut self, caster: Entity, cooldown: u32) {
        if let Some(book) = self.abilities.get_mut(caster) {
            for slot in &mut book.slots {
                if matches!(slot.id, Ab::DEMONIC_PURGE | Ab::DEMONIC_CLEANSE) {
                    slot.cooldown = cooldown;
                }
            }
        }
    }

    pub(crate) fn refresh_shadow_demon_charges(&mut self, unit: Entity) {
        let disruption_level = self.carried_level(unit, Ab::DISRUPTION).saturating_sub(1);
        let purge_level = self
            .carried_level(unit, Ab::DEMONIC_PURGE)
            .saturating_sub(1);
        let disruption = self.ab_int(
            unit,
            &SHADOW_DEMON_DISRUPTION,
            "AbilityCharges",
            usize::from(disruption_level),
        );
        let purge = self.ab_int(
            unit,
            &SHADOW_DEMON_DEMONIC_PURGE,
            "max_charges",
            usize::from(purge_level),
        );
        for (pool, maximum) in [
            (&mut self.shadow_demon.disruption_charges, disruption),
            (&mut self.shadow_demon.purge_charges, purge),
        ] {
            if let Some(entry) = pool.iter_mut().find(|entry| entry.unit == unit) {
                entry.charges = maximum.clamp(0, i32::from(u8::MAX)) as u8;
                entry.restore_ticks = 0;
            }
        }
    }

    pub(crate) fn tick_shadow_demon(&mut self) {
        let mut disruption = std::mem::take(&mut self.shadow_demon.disruption_charges);
        let mut purge = std::mem::take(&mut self.shadow_demon.purge_charges);
        self.tick_sd_charges(
            &mut disruption,
            Ab::DISRUPTION,
            &SHADOW_DEMON_DISRUPTION,
            "AbilityCharges",
            "AbilityChargeRestoreTime",
        );
        self.tick_sd_charges(
            &mut purge,
            Ab::DEMONIC_PURGE,
            &SHADOW_DEMON_DEMONIC_PURGE,
            "max_charges",
            "charge_restore_time",
        );
        self.shadow_demon.disruption_charges = disruption;
        self.shadow_demon.purge_charges = purge;
        self.tick_disruptions();
        self.tick_poison_tracks();
        self.tick_demonic_purges();
        self.tick_disseminates();
    }

    fn tick_sd_charges(
        &self,
        table: &mut Vec<ShadowDemonCharges>,
        ability: Ab,
        data: &bota_core::AbilityData,
        charges: &str,
        restore: &str,
    ) {
        table.retain_mut(|entry| {
            if !self.entities.contains(entry.unit) {
                return false;
            }
            let idx = usize::from(self.carried_level(entry.unit, ability).saturating_sub(1));
            let maximum = self.ab_int(entry.unit, data, charges, idx) as u8;
            if maximum == 0 {
                return false;
            }
            if entry.charges < maximum && entry.restore_ticks > 0 {
                entry.restore_ticks -= 1;
                if entry.restore_ticks == 0 {
                    entry.charges += 1;
                    if entry.charges < maximum {
                        let raw = self.ab_ticks(entry.unit, data, restore, idx);
                        entry.restore_ticks =
                            self.cooldown_after_rate(entry.unit, raw)
                                .clamp(1, u32::from(u16::MAX)) as u16;
                    }
                }
            }
            true
        });
    }

    fn tick_disruptions(&mut self) {
        let mut entries = std::mem::take(&mut self.shadow_demon.disruptions);
        entries.retain_mut(|entry| {
            if !self.has_shadow_demon_effect(
                entry.target,
                entry.caster,
                Ef::SHADOW_DEMON_DISRUPTION,
            ) {
                self.remove_disruption(*entry, RemovalReason::Expired);
                return false;
            }
            if !entry.active && !self.is_debuff_immune(entry.target) {
                self.activate_disruption(entry.target);
                entry.active = true;
            }
            true
        });
        self.shadow_demon.disruptions = entries;
    }

    fn remove_disruption(&mut self, entry: DisruptionEntry, reason: RemovalReason) {
        self.remove_shadow_demon_effect(
            entry.target,
            entry.caster,
            Ef::SHADOW_DEMON_DISRUPTION,
            reason,
        );
        if !entry.active || !self.alive(entry.target) {
            return;
        }
        self.refresh_stats_of(entry.target);
        if let Some(at) = self.pos(entry.target) {
            let landing = self.resolve_landing_for(entry.target, at).at;
            if let Some(tr) = self.transform.get_mut(entry.target) {
                tr.pos = landing;
            }
        }
        if reason == RemovalReason::Expired && self.entities.contains(entry.caster) {
            self.spawn_disruption_illusions(entry);
        }
    }

    fn spawn_disruption_illusions(&mut self, entry: DisruptionEntry) {
        let Some(tr) = self.transform.get(entry.target).copied() else {
            return;
        };
        let idx = usize::from(entry.level);
        let data = &SHADOW_DEMON_DISRUPTION;
        let duration = self.ab_ticks(entry.caster, data, "illusion_duration", idx);
        let out_pct = 100 + self.ab_int(entry.caster, data, "illusion_outgoing_damage", idx);
        let in_pct = 100 + self.ab_int(entry.caster, data, "illusion_incoming_damage", idx);
        let damage = self.ab_int(entry.caster, data, "illusion_flat_damage", idx) as i16;
        for nth in 0..2 {
            let pos = self.illusion_ring_pos(entry.target, tr, nth, 2);
            if let Some(illusion) = self.spawn_illusion(IllusionSpec {
                owner: entry.caster,
                template_unit: entry.target,
                pos,
                facing: tr.facing,
                dealt_bp: out_pct * 100,
                taken_bp: in_pct * 100,
                item_potency: ItemPotency::ILLUSION,
                inflictor: Some(Inflictor::Ability(Ab::DISRUPTION)),
                lifetime: IllusionLifetime::OnIllusion(duration),
                bounty_override: None,
                copy_hp_mana: true,
            }) {
                self.apply_ability_mod(
                    illusion,
                    Mk::StatMod {
                        effect: Ef::SHADOW_DEMON_DISRUPTION,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta {
                            damage,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(entry.caster),
                    Ab::DISRUPTION,
                    Some(duration),
                );
                self.refresh_stats_of(illusion);
            }
        }
    }

    fn tick_poison_tracks(&mut self) {
        let mut tracks = std::mem::take(&mut self.shadow_demon.poison_tracks);
        tracks.retain(|&track| {
            if self.alive(track.victim)
                && self.has_shadow_demon_effect(
                    track.victim,
                    track.caster,
                    Ef::SHADOW_DEMON_SHADOW_POISON,
                )
            {
                return true;
            }
            self.remove_poison_track(track, RemovalReason::Expired);
            false
        });
        self.shadow_demon.poison_tracks = tracks;
    }

    fn tick_demonic_purges(&mut self) {
        let mut purges = std::mem::take(&mut self.shadow_demon.purges);
        purges.retain_mut(|entry| {
            if !self.alive(entry.target) {
                self.remove_demonic_purge(*entry, RemovalReason::Replaced);
                return false;
            }
            self.dispel(entry.target, entry.dispel(), DispelPower::Basic);
            let elapsed = u32::from(entry.total_ticks - entry.ticks_left);
            if entry.apply_poison && elapsed.is_multiple_of(rules::TICKS_PER_SECOND) {
                let level = self
                    .carried_level(entry.caster, Ab::SHADOW_POISON)
                    .saturating_sub(1);
                self.apply_shadow_poison_stack(entry.caster, entry.target, usize::from(level));
            }
            entry.ticks_left -= 1;
            if entry.ticks_left == 0 {
                self.remove_demonic_purge(*entry, RemovalReason::Expired);
                return false;
            }
            if !entry.is_cleanse {
                self.update_purge_modifier(*entry);
            }
            true
        });
        self.shadow_demon.purges = purges;
    }

    fn update_purge_modifier(&mut self, entry: DemonicPurgeEntry) {
        let span = i32::from(entry.max_slow - entry.min_slow);
        let slow = entry.min_slow
            + (span * i32::from(entry.ticks_left) / i32::from(entry.total_ticks)) as i16;
        self.apply_ability_mod(
            entry.target,
            entry.modifier(slow),
            Some(entry.caster),
            entry.ability(),
            None,
        );
        self.refresh_stats_of(entry.target);
    }

    fn remove_demonic_purge(&mut self, entry: DemonicPurgeEntry, reason: RemovalReason) {
        self.remove_shadow_demon_effect(entry.target, entry.caster, entry.effect(), reason);
        if reason != RemovalReason::Expired {
            return;
        }
        if entry.is_cleanse {
            super::restoration::heal(
                entry.target,
                Fixed::from_int(entry.end_amount),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
        } else {
            self.push_piercing_spell_hit(
                Some(entry.caster),
                Ab::DEMONIC_PURGE,
                entry.target,
                entry.end_amount,
                Dk::Magical,
                self.outgoing_spell_amp_bp(Some(entry.caster), Dk::Magical),
            );
        }
    }

    fn tick_disseminates(&mut self) {
        let mut links = std::mem::take(&mut self.shadow_demon.disseminates);
        links.retain(|&link| {
            if self.alive(link.target)
                && self.has_shadow_demon_effect(
                    link.target,
                    link.caster,
                    Ef::SHADOW_DEMON_DISSEMINATE,
                )
            {
                return true;
            }
            self.remove_disseminate(link, RemovalReason::Expired);
            false
        });
        self.shadow_demon.disseminates = links;
    }

    fn remove_disseminate(&mut self, link: DisseminateLink, reason: RemovalReason) {
        self.remove_shadow_demon_effect(
            link.target,
            link.caster,
            Ef::SHADOW_DEMON_DISSEMINATE,
            reason,
        );
    }

    fn has_shadow_demon_effect(&self, target: Entity, caster: Entity, effect: Ef) -> bool {
        self.modifiers.get(target).is_some_and(|mods| {
            mods.active()
                .any(|m| m.kind.effect_id() == effect && m.source == Some(caster))
        })
    }

    fn remove_shadow_demon_effect(
        &mut self,
        target: Entity,
        caster: Entity,
        effect: Ef,
        reason: RemovalReason,
    ) {
        self.remove_modifiers_where(target, reason, |m| {
            m.kind.effect_id() == effect && m.source == Some(caster)
        });
    }

    pub(crate) fn teardown_shadow_demon(&mut self, entity: Entity, full: bool) {
        let removed = |caster, target| target == entity || (full && caster == entity);
        let mut disruptions = std::mem::take(&mut self.shadow_demon.disruptions);
        disruptions.retain(|&entry| {
            if !removed(entry.caster, entry.target) {
                return true;
            }
            self.remove_disruption(entry, RemovalReason::Replaced);
            false
        });
        self.shadow_demon.disruptions = disruptions;
        let mut links = std::mem::take(&mut self.shadow_demon.disseminates);
        links.retain(|&entry| {
            if !removed(entry.caster, entry.target) {
                return true;
            }
            self.remove_disseminate(entry, RemovalReason::Replaced);
            false
        });
        self.shadow_demon.disseminates = links;
        let mut tracks = std::mem::take(&mut self.shadow_demon.poison_tracks);
        tracks.retain(|&entry| {
            if !removed(entry.caster, entry.victim) {
                return true;
            }
            self.remove_poison_track(entry, RemovalReason::Replaced);
            false
        });
        self.shadow_demon.poison_tracks = tracks;
        let mut purges = std::mem::take(&mut self.shadow_demon.purges);
        purges.retain(|&entry| {
            if !removed(entry.caster, entry.target) {
                return true;
            }
            self.remove_demonic_purge(entry, RemovalReason::Replaced);
            false
        });
        self.shadow_demon.purges = purges;
        if full {
            self.shadow_demon
                .disruption_charges
                .retain(|c| c.unit != entity);
            self.shadow_demon.purge_charges.retain(|c| c.unit != entity);
        }
    }
}
