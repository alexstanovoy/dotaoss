//! Shadow Demon (`npc_dota_hero_shadow_demon`): Disruption, Disseminate,
//! Shadow Poison (+ Release), Demonic Cleanse (Aghanim's Shard),
//! Demonic Purge, and Menace innate.

use bota_core::heroes::shadow_demon::data::SHADOW_DEMON_SHADOW_POISON;
use bota_core::{
    DamageFlags, Dispel as CoreDispel, ItemPotency, Laying, ModFlags, ModifierKind as Mk,
    StatDelta, rules,
};
use bota_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, Hit, Landed, Modifier, RemovalReason, WaveSpell, World,
};
use bota_core::heroes::shadow_demon::data::{
    SHADOW_DEMON_DEMONIC_CLEANSE_V, SHADOW_DEMON_DEMONIC_PURGE_V, SHADOW_DEMON_DISRUPTION_V,
    SHADOW_DEMON_DISSEMINATE_V, SHADOW_DEMON_MENACE_V, SHADOW_DEMON_SHADOW_POISON_V,
};

/// Bounded DoS cap on concurrent Disruption banishments.
pub const MAX_DISRUPTIONS: usize = 16;
/// Bounded DoS cap on concurrent Disseminate links.
pub const MAX_DISSEMINATES: usize = 16;
/// Bounded DoS cap on concurrent Shadow Poison stack tracks.
pub const MAX_POISON_TRACKS: usize = 64;
/// Bounded DoS cap on concurrent Demonic Purge / Cleanse instances.
pub const MAX_DEMONIC_PURGES: usize = 32;

/// Active Disruption banishment waiting to spawn 2 illusions on expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DisruptionEntry {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub active: bool,
}

/// Active Disseminate damage-sharing link on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DisseminateLink {
    pub caster: Entity,
    pub target: Entity,
    pub reflect_pct: i32,
    pub radius: i32,
}

/// Active Shadow Poison stack state on a victim for exponential burst detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShadowPoisonTrack {
    pub caster: Entity,
    pub victim: Entity,
    pub stacks: u8,
    pub stack_damage: i32,
    pub bonus_stack_damage: i32,
    pub max_multiply_stacks: u8,
}

/// Active Demonic Purge (enemy) or Demonic Cleanse (ally) instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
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

    fn modifier(self, delta: StatDelta) -> Mk {
        Mk::stat_mod(
            self.effect(),
            delta,
            if self.applies_break {
                ModFlags::BROKEN
            } else {
                ModFlags::NONE
            },
        )
    }
}

/// Match-scoped Shadow Demon runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x6c)]
pub struct ShadowDemonState {
    pub disruptions: Vec<DisruptionEntry>,
    pub disseminates: Vec<DisseminateLink>,
    pub poison_tracks: Vec<ShadowPoisonTrack>,
    pub purges: Vec<DemonicPurgeEntry>,
}

impl ShadowDemonState {
    pub fn is_idle(&self) -> bool {
        let Self {
            disruptions,
            disseminates,
            poison_tracks,
            purges,
        } = self;
        disruptions.is_empty()
            && disseminates.is_empty()
            && poison_tracks.is_empty()
            && purges.is_empty()
    }
}
impl World {
    /// Innate Menace (`shadow_demon_menace`): attacks apply a stacking incoming-damage
    /// amplification debuff (`1.9% + 0.1% * hero_level` per stack, 8s duration, respects Break).
    pub(crate) fn on_attack_landed_shadow_demon_menace(&mut self, blow: &Landed) {
        let Some(by) = blow.source else {
            return;
        };
        // A Disruption image uses its creator's Menace even when it copies another hero.
        let owner = self
            .illusion
            .get(by)
            .map_or(by, |illusion| illusion.owner());
        if !self.has_ability_or_innate(owner, Ab::SHADOW_DEMON_MENACE) {
            return;
        }
        let dur = self
            .lv_ticks(owner, &SHADOW_DEMON_MENACE_V.duration, 0)
            .max(1);
        self.add_modifier_stacks(
            blow.target,
            Some(by),
            Some(Inflictor::Ability(Ab::SHADOW_DEMON_MENACE)),
            Ef::SHADOW_DEMON_MENACE,
            CoreDispel::No,
            1,
            255,
            self.laid_stat(Ef::SHADOW_DEMON_MENACE, owner, 0).delta,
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
            self.consume_ability_charge(caster, Ab::DISRUPTION)?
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
        let kind = Mk::state(
            Ef::SHADOW_DEMON_DISRUPTION,
            ModFlags::STUNNED.and(ModFlags::PHASED),
        );
        let duration = self.lv_ticks(caster, &SHADOW_DEMON_DISRUPTION_V.disruption_duration, idx);
        let modifier = Modifier::new(
            kind,
            Some(caster),
            Some(Inflictor::Ability(Ab::DISRUPTION)),
            Some(duration),
        )
        .with_ignore_sr(true);
        let allegiance = self.spell_target_allegiance(caster, on);
        let hostile = allegiance == crate::game::ModifierAllegiance::Hostile;
        if hostile {
            self.put_modifier_allegiant(on, modifier, allegiance);
        } else {
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(on),
                modifier.with_allegiance(allegiance),
            );
        }
        let active = !hostile || !self.blocks_instant_effect(on, false);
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
        self.handoff_forced_motion_to_owner(target);
        self.disjoint(target);
        self.clear_displaced_orders(target);
        self.ensure_stats(target);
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
        let data = &SHADOW_DEMON_DISSEMINATE_V;
        let mut modifier = Modifier::new(
            Mk::state(Ef::SHADOW_DEMON_DISSEMINATE, ModFlags::NONE),
            Some(caster),
            Some(Inflictor::Ability(Ab::DISSEMINATE)),
            Some(self.lv_ticks(caster, &data.duration, idx)),
        );
        modifier
            .flags
            .set(crate::game::ModifierFlags::PAUSES_WHILE_DISRUPTED, true);
        let allegiance = self.spell_target_allegiance(caster, on);
        self.put_modifier_allegiant(on, modifier, allegiance);
        self.shadow_demon.disseminates.push(DisseminateLink {
            caster,
            target: on,
            reflect_pct: self.lv_int(caster, &data.damage_reflection_pct, idx),
            radius: self.lv_int(caster, &data.radius, idx),
        });
        true
    }

    pub(crate) fn on_damage_shadow_demon(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.raw_amount == bota_core::Damage::ZERO || blow.reflected || blow.removal {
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
            let amount = blow.raw_amount.percent(link.reflect_pct).health();
            if amount == Fixed::ZERO {
                continue;
            }
            for enemy in self.enemy_area_targets(
                link.caster,
                blow.at,
                crate::game::Radius::aoe(link.radius),
                true,
            ) {
                self.hits.push_back(
                    Hit::spell_fixed(
                        Some(link.caster),
                        Some(Inflictor::Ability(Ab::DISSEMINATE)),
                        enemy,
                        amount,
                        blow.kind,
                        rules::NOMINAL_BP,
                    )
                    .with_reactive()
                    .with_flags(DamageFlags::HPLOSS.union(DamageFlags::NO_SPELL_AMPLIFICATION)),
                );
            }
        }
    }

    fn disseminate_active(&self, link: DisseminateLink) -> bool {
        self.working_modifiers(link.target).any(|held| {
            held.kind.effect_id() == Ef::SHADOW_DEMON_DISSEMINATE
                && held.source == Some(link.caster)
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
        let distance = SHADOW_DEMON_SHADOW_POISON.cast_range[0];
        let data = &SHADOW_DEMON_SHADOW_POISON_V;
        let radius = self.lv_aoe(caster, &data.radius, idx);
        let speed = self.lv_int(caster, &data.speed, idx);
        let vision = self.lv_aoe(caster, &data.vision_radius, idx);
        let mut spell = WaveSpell::magical(
            Ab::SHADOW_POISON,
            self.lv_int(caster, &data.hit_damage, idx),
            self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        );
        spell.level = idx as u8;
        let wave = self.spawn_spell_wave(
            caster,
            (from, to, team),
            (distance, speed),
            (radius, radius),
            spell,
            false,
        );
        self.ground_wave
            .get_mut(wave)
            .expect("active wave")
            .vision_radius = vision;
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
        let data = &SHADOW_DEMON_SHADOW_POISON_V;
        let duration = self.lv_ticks(caster, &data.ability_duration, idx);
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
            stack_damage: self.lv_int(caster, &data.stack_damage, idx),
            bonus_stack_damage: self.lv_int(caster, &data.bonus_stack_damage, idx),
            max_multiply_stacks: self
                .lv_int(caster, &data.max_multiply_stacks, idx)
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
        let source = Some(track.caster);
        let amp = self.outgoing_spell_amp_bp(source, Dk::Magical)
            + self.stolen_spell_amp_bp(source, Ab::SHADOW_POISON);
        self.hits.push_back(
            Hit::spell(
                source,
                Some(Inflictor::Ability(Ab::SHADOW_POISON)),
                track.victim,
                burst,
                Dk::Magical,
                amp,
            )
            .with_flags(DamageFlags::HITS_DISRUPTED),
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
        let adjust = self.consume_ability_charge(caster, Ab::DEMONIC_CLEANSE)?;
        let data = &SHADOW_DEMON_DEMONIC_CLEANSE_V;
        let duration = self.lv_ticks(caster, &data.ability_duration, 0) as u16;
        self.start_demonic_purge(DemonicPurgeEntry {
            caster,
            target: on,
            is_cleanse: true,
            total_ticks: duration,
            ticks_left: duration,
            end_amount: self.lv_int(caster, &data.purge_damage, 0),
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
            self.consume_ability_charge(caster, Ab::DEMONIC_PURGE)?
        };
        let idx = level.min(2);
        let data = &SHADOW_DEMON_DEMONIC_PURGE_V;
        let mut purge = DemonicPurgeEntry {
            caster,
            target: on,
            is_cleanse: false,
            total_ticks: 0,
            ticks_left: 0,
            end_amount: self.lv_int(caster, &data.purge_damage, idx),
            max_slow: self.lv_int(caster, &data.max_slow, idx) as i16,
            min_slow: self.lv_int(caster, &data.min_slow, idx) as i16,
            applies_break: self.has_scepter(caster),
            apply_poison: self.lv_int(caster, &data.apply_poison_stacks, idx) > 0,
        };
        let duration = self.lv_ticks(caster, &data.ability_duration, idx);
        let amp = self.stats.get(caster).map_or(0, |s| s.debuff_amp_pct)
            + i32::from(self.item_wave_c.reflect_debuff_amp_pct);
        let resisted = super::modifiers::resisted_with_amp(
            self.stats.get(on),
            purge.modifier(self.purge_delta(purge, (0, 0))),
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

    pub(crate) fn tick_shadow_demon(&mut self) {
        self.tick_disruptions();
        self.tick_poison_tracks();
        self.tick_demonic_purges();
        self.tick_disseminates();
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
        self.ensure_stats(entry.target);
        if let Some(at) = self.pos(entry.target) {
            let landing = self.resolve_landing_for(entry.target, at).at;
            if let Some(tr) = self.transform.get_mut(entry.target) {
                tr.step_to(landing);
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
        let data = &SHADOW_DEMON_DISRUPTION_V;
        let duration = self.lv_ticks(entry.caster, &data.illusion_duration, idx);
        let out_pct = 100 + self.lv_int(entry.caster, &data.illusion_outgoing_damage, idx);
        let in_pct = 100 + self.lv_int(entry.caster, &data.illusion_incoming_damage, idx);
        let damage = self.lv_int(entry.caster, &data.illusion_flat_damage, idx) as i16;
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
            }) && damage != 0
            {
                let bonus = self
                    .stat_bonus
                    .get_or_insert_with(illusion, Default::default);
                bonus.damage = bonus.damage.saturating_add(i32::from(damage));
                self.ensure_stats(illusion);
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

    /// What `entry` does to its target's stats at `age` (ticks gone, ticks in all): Demonic
    /// Purge's slow from the numbers it took at the cast; a Cleanse changes nothing.
    fn purge_delta(&self, entry: DemonicPurgeEntry, age: (u32, u32)) -> StatDelta {
        if entry.is_cleanse {
            return StatDelta::ZERO;
        }
        let kept = [i32::from(entry.max_slow), i32::from(entry.min_slow)];
        let values = self.caster_values(entry.caster);
        let laying = Laying::new(0, &values)
            .with_kept(&kept)
            .with_age(age.0, age.1);
        Self::effect_stat(Ef::SHADOW_DEMON_PURGE_SLOW, &laying).delta
    }

    fn update_purge_modifier(&mut self, entry: DemonicPurgeEntry) {
        let elapsed = u32::from(entry.total_ticks - entry.ticks_left);
        let age = (elapsed, u32::from(entry.total_ticks));
        self.apply_ability_stat_mod(
            entry.target,
            entry.modifier(self.purge_delta(entry, age)),
            Some(entry.caster),
            entry.ability(),
            None,
        );
    }

    fn remove_demonic_purge(&mut self, entry: DemonicPurgeEntry, reason: RemovalReason) {
        self.remove_shadow_demon_effect(entry.target, entry.caster, entry.effect(), reason);
        if reason != RemovalReason::Expired {
            return;
        }
        if entry.is_cleanse {
            self.heal_from_ability(
                entry.caster,
                entry.target,
                Ab::DEMONIC_CLEANSE,
                Fixed::from_int(entry.end_amount),
            );
        } else {
            self.hits.push_back(
                Hit::spell(
                    Some(entry.caster),
                    Some(Inflictor::Ability(Ab::DEMONIC_PURGE)),
                    entry.target,
                    entry.end_amount,
                    Dk::Magical,
                    self.outgoing_spell_amp_bp(Some(entry.caster), Dk::Magical),
                )
                .with_flags(DamageFlags::HITS_DISRUPTED)
                .with_pierces_immunity(true),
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
    }
}
