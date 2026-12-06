//! Silencer (`npc_dota_hero_silencer`) abilities: Arcane Curse, Glaives of Wisdom,
//! Last Word, Brain Drain (innate), and Global Silence.

use bota_core::{ModFlags, ModifierKind, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target};

use crate::game::carriers::Carrier;
use crate::game::{
    Entity, HitEffect, InstantAttackSpec, Modifier, Modifiers, RemovalReason, Table, World,
    has_debuff_immunity, wire_id,
};
use bota_core::heroes::silencer::data::{
    SILENCER_BRAIN_DRAIN_V, SILENCER_CURSE_OF_THE_SILENT_V, SILENCER_GLAIVES_OF_WISDOM_V,
    SILENCER_GLOBAL_SILENCE_V, SILENCER_LAST_WORD_V,
};

fn is_direct_curse(held: &Modifier) -> bool {
    held.kind.effect_id() == EffectId::ARCANE_CURSE
        && held.inflictor == Some(Inflictor::Ability(AbilityId::ARCANE_CURSE))
}

pub(super) fn scepter_curse_overlapped(held: &Modifier, modifiers: Option<&Modifiers>) -> bool {
    held.kind.effect_id() == EffectId::ARCANE_CURSE
        && held.inflictor == Some(Inflictor::Ability(AbilityId::GLOBAL_SILENCE))
        && modifiers.is_some_and(|mods| mods.active().any(is_direct_curse))
}

pub(super) fn glaives_transfer_active(
    wearer: Entity,
    held: &Modifier,
    modifiers: &Table<Modifiers>,
    entities: &crate::game::EntityAllocator,
) -> bool {
    let ModifierKind::GlaivesTransfer {
        partner,
        expires_at,
        amount,
    } = held.kind
    else {
        return false;
    };
    let Some(partner) = entities.resolve(crate::game::Index(partner.idx), partner.generation)
    else {
        return false;
    };
    let victim = if amount > 0 { partner } else { wearer };
    !modifiers.get(victim).is_some_and(has_debuff_immunity)
        && modifiers.get(partner).is_some_and(|mods| {
            mods.active().any(|other| {
                other.kind
                    == ModifierKind::GlaivesTransfer {
                        partner: wire_id(wearer),
                        expires_at,
                        amount: -amount,
                    }
            })
        })
}

impl World {
    /// Removes both sides of temporary transfers when either unit leaves play.
    pub(crate) fn teardown_silencer(&mut self, entity: Entity, full: bool) {
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |held| {
            matches!(held.kind, ModifierKind::GlaivesTransfer { .. })
                || (full
                    && matches!(
                        held.kind.effect_id(),
                        EffectId::BRAIN_DRAIN_GAIN | EffectId::BRAIN_DRAIN_LOSS
                    ))
        });
    }

    /// Casts Arcane Curse (`silencer_curse_of_the_silent`): AoE instant Magical damage + DoT
    /// and movement slow whose duration pauses while silenced and extends on spell cast.
    pub(crate) fn cast_arcane_curse(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::ARCANE_CURSE, target, None)
        else {
            return false;
        };
        let radius = self.lv_int(caster, &SILENCER_CURSE_OF_THE_SILENT_V.radius, level);
        let dur_ticks = self.lv_ticks(caster, &SILENCER_CURSE_OF_THE_SILENT_V.duration, level);
        let enemies = self.enemy_area_targets(caster, aim, crate::game::Radius::aoe(radius), true);
        for enemy in enemies {
            self.apply_arcane_curse_to(caster, enemy, level, dur_ticks, AbilityId::ARCANE_CURSE);
        }
        true
    }

    fn apply_arcane_curse_to(
        &mut self,
        caster: Entity,
        enemy: Entity,
        level: usize,
        dur_ticks: u32,
        origin: AbilityId,
    ) {
        let app_dmg = self.lv_int(
            caster,
            &SILENCER_CURSE_OF_THE_SILENT_V.application_damage,
            level,
        );
        let dps = self.lv_int(caster, &SILENCER_CURSE_OF_THE_SILENT_V.damage, level);
        let slow = self.lv_int(caster, &SILENCER_CURSE_OF_THE_SILENT_V.movespeed, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        if app_dmg > 0 {
            self.push_spell_hit(
                Some(caster),
                AbilityId::ARCANE_CURSE,
                enemy,
                app_dmg,
                DamageKind::Magical,
                amp,
            );
        }
        self.apply_ability_stat_mod(
            enemy,
            ModifierKind::Periodic {
                effect: EffectId::ARCANE_CURSE,
                interval_ticks: rules::TICKS_PER_SECOND as u16,
                amount: dps,
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: true,
                delta: bota_core::PeriodicStats {
                    move_speed_pct: slow as i16,
                    ..bota_core::PeriodicStats::ZERO
                },
                flags: ModFlags::NONE,
                since: self.tick,
            },
            Some(caster),
            origin,
            Some(dur_ticks),
        );
    }

    /// Manual cast of Glaives of Wisdom (`silencer_glaives_of_wisdom`): orb-empowered attack
    /// obeying `action.attack_cooldown` and attack legality.
    pub(crate) fn cast_glaives_of_wisdom(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        if !self.alive(caster)
            || self.disarmed(caster)
            || !self.foes(caster, on)
            || !self.can_see_of(caster, on)
            || self.attack_immune(on)
            || !self.open_to_attack_from(caster, on)
            || !self.struck_by_area_spells(on)
        {
            return false;
        }
        if self
            .action
            .get(caster)
            .is_some_and(|a| a.attack_cooldown > 0)
        {
            return false;
        }
        let reach = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |s| s.attack_range)
            + rules::units(rules::CAST_RANGE_MOTION_BUFFER);
        if !self.within_reach(caster, on, reach) {
            return false;
        }
        let bounce_left = self
            .lv_int(caster, &SILENCER_GLAIVES_OF_WISDOM_V.bounce_count, level)
            .clamp(0, u8::MAX as i32) as u8;
        let fx = HitEffect::GlaivesOfWisdom {
            level: level as u8,
            bounce_left,
        };
        self.launch_orb_attack(caster, on, fx);
        self.set_orb_attack_cooldown(caster);
        true
    }

    /// Autocast Glaives of Wisdom hook on a normal swing.
    pub(crate) fn maybe_consume_glaives_of_wisdom(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = AbilityId::GLAIVES_OF_WISDOM;
        let lvl = self.carried_level(by, ab);
        if lvl == 0
            || self.wears_illusion(by)
            || self.silenced(by)
            || !self.foes(by, on)
            || !self.ability_auto_cast(by, ab)
            || !self.struck_by_area_spells(on)
        {
            return HitEffect::None;
        }
        if !self.pay_attack_modifier_cost(by, ab, lvl) {
            return HitEffect::None;
        }
        let idx = usize::from(lvl - 1);
        let bounce_left = self
            .lv_int(by, &SILENCER_GLAIVES_OF_WISDOM_V.bounce_count, idx)
            .clamp(0, u8::MAX as i32) as u8;
        HitEffect::GlaivesOfWisdom {
            level: idx as u8,
            bounce_left,
        }
    }

    /// Hooks into `land_strikes`: applies Glaives of Wisdom temporary INT steal, bonus Magical
    /// damage (per VPK 6989), and Shard bounce. Never procs on misses.
    pub(crate) fn on_attack_landed_silencer(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        let HitEffect::GlaivesOfWisdom { level, bounce_left } = fx else {
            return;
        };
        if !self.alive(by) || !self.foes(by, on) {
            return;
        }
        let level_index = usize::from(level);
        if self.alive(on) {
            self.steal_glaives_intelligence(by, on, level_index);
            let int_pct = self.lv_int(
                by,
                &SILENCER_GLAIVES_OF_WISDOM_V.intellect_damage_pct,
                level_index,
            );
            let caster_int = self
                .stats
                .get(by)
                .map_or(0, |s| s.attributes.intelligence.to_int());
            let bonus = caster_int * int_pct / 100;
            if bonus > 0 {
                let amp = self.outgoing_spell_amp_bp(Some(by), DamageKind::Magical);
                self.push_spell_hit(
                    Some(by),
                    AbilityId::GLAIVES_OF_WISDOM,
                    on,
                    bonus,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
        if bounce_left > 0 {
            self.bounce_glaive(by, on, level, bounce_left - 1);
        }
    }

    fn bounce_glaive(&mut self, by: Entity, on: Entity, level: u8, bounce_left: u8) {
        let Some(origin) = self.pos(on) else {
            return;
        };
        let radius = self.lv_int(
            by,
            &SILENCER_GLAIVES_OF_WISDOM_V.bounce_range,
            usize::from(level),
        );
        let mut candidates =
            self.enemy_area_targets(by, origin, crate::game::Radius::aoe(radius), true);
        candidates.retain(|&enemy| {
            enemy != on
                && self.can_see_of(by, enemy)
                && self.open_to_attack_from(by, enemy)
                && !self.attack_immune(enemy)
        });
        if candidates.is_empty() {
            return;
        }
        let mut roll = self
            .rng
            .for_glaives_bounce(wire_id(by), wire_id(on), self.tick);
        let target = candidates[roll.below(candidates.len() as u32) as usize];
        let speed = self
            .stats
            .get(by)
            .and_then(|stats| stats.projectile_speed)
            .unwrap_or(rules::units(1000));
        self.perform_instant_attack(InstantAttackSpec {
            projectile_speed: Some(speed),
            projectile_origin: Some(origin),
            hit_effect: HitEffect::GlaivesOfWisdom { level, bounce_left },
            ..InstantAttackSpec::plain(by, target)
        });
    }

    fn steal_glaives_intelligence(&mut self, by: Entity, on: Entity, level: usize) {
        if !self.is_non_illusion_hero(on) || self.wears_illusion(by) {
            return;
        }
        let steal = self.lv_int(by, &SILENCER_GLAIVES_OF_WISDOM_V.int_steal, level);
        let target_int = self
            .stats
            .get(on)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let ticks = self.lv_ticks(by, &SILENCER_GLAIVES_OF_WISDOM_V.int_steal_duration, level);
        let Some((victim, caster)) = self.modifiers.get(on).zip(self.modifiers.get(by)) else {
            return;
        };
        let dormant_loss: i32 = if has_debuff_immunity(victim) {
            victim
                .active()
                .filter_map(|held| match held.kind {
                    ModifierKind::GlaivesTransfer { amount, .. } if amount < 0 => {
                        Some(-i32::from(amount))
                    }
                    _ => None,
                })
                .sum()
        } else {
            0
        };
        let amount = steal.min(target_int - 1 - dormant_loss).max(0) as i16;
        if amount == 0 || ticks == 0 {
            return;
        }
        let expires_at = self.tick.saturating_add(ticks);
        let previous = victim.active().find_map(|held| match held.kind {
            ModifierKind::GlaivesTransfer {
                partner,
                expires_at: expiry,
                amount,
            } if partner == wire_id(by) && expiry == expires_at && amount < 0 => Some(-amount),
            _ => None,
        });
        if previous.is_none()
            && [victim, caster]
                .iter()
                .any(|mods| mods.0.len() >= rules::MAX_MODIFIERS_PER_UNIT)
        {
            return;
        }
        let total = previous.unwrap_or(0).saturating_add(amount);
        for (wearer, partner, delta) in [(on, by, -total), (by, on, total)] {
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(wearer),
                Modifier::new(
                    ModifierKind::GlaivesTransfer {
                        partner: wire_id(partner),
                        expires_at,
                        amount: delta,
                    },
                    Some(by),
                    Some(Inflictor::Ability(AbilityId::GLAIVES_OF_WISDOM)),
                    Some(ticks),
                ),
            );
        }
        self.ensure_stats(on);
        self.ensure_stats(by);
    }

    pub(super) fn remove_glaives_partner(&mut self, wearer: Entity, removed: &Modifier) {
        let ModifierKind::GlaivesTransfer {
            partner,
            expires_at,
            amount,
        } = removed.kind
        else {
            return;
        };
        let Some(partner) = self.of_wire(partner) else {
            return;
        };
        let count = self.remove_modifiers_where(partner, RemovalReason::Teardown, |held| {
            held.kind
                == ModifierKind::GlaivesTransfer {
                    partner: wire_id(wearer),
                    expires_at,
                    amount: -amount,
                }
        });
        if count != 0 {
            self.ensure_stats(partner);
        }
    }

    /// Casts Last Word (`silencer_last_word`): enchants the target (or 250 AoE with L20L talent)
    /// for 4s, dealing INT-difference Magical damage and silencing when they cast a spell or when
    /// the timer expires.
    pub(crate) fn cast_last_word(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let dur_ticks = self.lv_ticks(caster, &SILENCER_LAST_WORD_V.debuff_duration, level);
        let aoe = self.lv_int(caster, &SILENCER_LAST_WORD_V.radius, level);
        let (side, targets) = if aoe > 0 {
            let Some((_, at, side)) =
                self.validate_point_cast(caster, AbilityId::LAST_WORD, target, None)
            else {
                return false;
            };
            (
                side,
                self.enemy_area_targets(caster, at, crate::game::Radius::aoe(aoe), true),
            )
        } else {
            let Some(cast) =
                self.validate_unit_cast(caster, AbilityId::LAST_WORD, target, None, false)
            else {
                return false;
            };
            if self.item_wave_c.reflecting
                && !self.resolve_unit_spell_target(caster, cast.target, AbilityId::LAST_WORD, true)
            {
                return true;
            }
            (cast.side, self.area_targets_from([cast.target]))
        };
        for enemy in targets {
            self.apply_ability_stat_mod(
                enemy,
                ModifierKind::LastWord {
                    level: level as u8,
                    side,
                },
                Some(caster),
                AbilityId::LAST_WORD,
                Some(dur_ticks),
            );
        }
        true
    }

    /// Triggers Last Word's damage and silence on `target` (called on spell cast or expiry).
    pub(crate) fn trigger_last_word(&mut self, target: Entity, caster: Option<Entity>, level: u8) {
        if !self.alive(target) {
            return;
        }
        let Some(caster) = caster.filter(|&c| self.entities.contains(c)) else {
            return;
        };
        let idx = usize::from(level);
        let base_dmg = self.lv_int(caster, &SILENCER_LAST_WORD_V.damage, idx);
        let int_mult_milli = self.lv(caster, &SILENCER_LAST_WORD_V.int_multiplier, idx).0;
        let caster_int = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let target_int = self
            .stats
            .get(target)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let diff = (caster_int - target_int).max(0);
        let total_dmg = base_dmg.saturating_add(diff * int_mult_milli / 1000);
        let silence_ticks = self.lv_ticks(caster, &SILENCER_LAST_WORD_V.duration, idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.push_spell_hit(
            Some(caster),
            AbilityId::LAST_WORD,
            target,
            total_dmg,
            DamageKind::Magical,
            amp,
        );
        self.apply_ability_stat_mod(
            target,
            ModifierKind::state(EffectId::LAST_WORD_SILENCE, ModFlags::SILENCED),
            Some(caster),
            AbilityId::LAST_WORD,
            Some(silence_ticks),
        );
    }

    /// Casts Global Silence (`silencer_global_silence`): globally silences all enemy heroes
    /// (and units) piercing Debuff Immunity; with Scepter also applies Arcane Curse to enemy heroes.
    pub(crate) fn cast_global_silence(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur_ticks = self.lv_ticks(caster, &SILENCER_GLOBAL_SILENCE_V.ability_duration, level);
        let applies_curse =
            self.lv_int(caster, &SILENCER_GLOBAL_SILENCE_V.applies_curse, level) > 0;
        let curse_lvl = usize::from(self.carried_level(caster, AbilityId::ARCANE_CURSE).max(1) - 1);

        let enemies: Vec<(Entity, bool)> = self
            .entities
            .iter()
            .filter_map(|e| {
                (self.alive(e)
                    && self.foes(caster, e)
                    && !self.is_out_of_world(e)
                    && self.struck_by_area_spells(e))
                .then_some((e, self.is_hero(e)))
            })
            .collect();
        for (enemy, is_hero) in enemies {
            self.apply_ability_mod(
                enemy,
                ModifierKind::state(EffectId::GLOBAL_SILENCE, ModFlags::SILENCED),
                Some(caster),
                AbilityId::GLOBAL_SILENCE,
                Some(dur_ticks),
            );
            if applies_curse && is_hero {
                self.apply_arcane_curse_to(
                    caster,
                    enemy,
                    curse_lvl,
                    dur_ticks,
                    AbilityId::GLOBAL_SILENCE,
                );
            }
        }
        true
    }

    /// Direct Arcane Curse gains a penalty duration when its target casts.
    pub(crate) fn extend_arcane_curse_on_cast(&mut self, caster: Entity) {
        let immune = self.is_debuff_immune(caster);
        let curse_source = self.modifiers.get(caster).and_then(|m| {
            m.active().find_map(|h| {
                (is_direct_curse(h) && !crate::game::modifier_suppressed_by_immunity(h, immune))
                    .then_some(h.source)
                    .flatten()
            })
        });
        if let Some(src) = curse_source {
            let lvl = usize::from(self.carried_level(src, AbilityId::ARCANE_CURSE).max(1) - 1);
            let penalty = self.lv_ticks(src, &SILENCER_CURSE_OF_THE_SILENT_V.penalty_duration, lvl);
            if let Some(mods) = self.modifiers.get_mut(caster) {
                for h in &mut mods.0 {
                    if is_direct_curse(h) {
                        h.prolong(penalty);
                    }
                }
            }
        }
    }

    pub(super) fn trigger_last_word_after_channel(&mut self, caster: Entity, ability: AbilityId) {
        if bota_core::ability_def(ability).is_some_and(|def| def.procs_magic_stick && !def.toggle())
        {
            self.trigger_last_word_on_cast(caster);
        }
    }

    pub(crate) fn trigger_last_word_on_cast(&mut self, caster: Entity) {
        if !self.alive(caster) {
            return;
        }
        let enchantment = self.modifiers.get(caster).and_then(|mods| {
            mods.active().find_map(|held| match held.kind {
                ModifierKind::LastWord { level, .. } => Some((held.source, level)),
                _ => None,
            })
        });
        if let Some((source, level)) = enchantment {
            self.remove_modifiers_where(caster, RemovalReason::Consumed, |held| {
                matches!(held.kind, ModifierKind::LastWord { .. })
            });
            self.trigger_last_word(caster, source, level);
        }
    }

    /// Per-tick Silencer maintenance: pauses Arcane Curse timer while the target is Silenced.
    pub(crate) fn tick_silencer(&mut self) {
        // Only a unit wearing Arcane Curse can have its curse paused.
        if !self.has_carriers(&[Carrier::Effect(EffectId::ARCANE_CURSE)]) {
            return;
        }
        let cursed = self.snapshot_carrier(Carrier::Effect(EffectId::ARCANE_CURSE), false);
        let paused: Vec<Entity> = cursed
            .iter()
            .copied()
            .filter(|&e| {
                self.alive(e)
                    && self.silenced(e)
                    && self
                        .modifiers
                        .get(e)
                        .is_some_and(|m| m.active().any(is_direct_curse))
            })
            .collect();
        self.recycle_entity_snapshot(cursed);
        for e in paused {
            if let Some(mods) = self.modifiers.get_mut(e) {
                for h in &mut mods.0 {
                    if is_direct_curse(h) {
                        h.prolong(1);
                    }
                }
            }
        }
    }

    /// Innate Brain Drain (`silencer_brain_drain`): permanently steals Intelligence when an enemy
    /// real hero dies within aura range, killed by Silencer, or debuffed by Silencer.
    /// Must be called BEFORE `teardown_unit_combat_state` strips the victim's debuffs.
    pub(crate) fn on_hero_death_silencer(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let victim = fall.body;
        let Some(victim_pos) = self.pos(victim) else {
            return;
        };
        let victim_silenced = self.silenced(victim);
        let stealers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&stealer| self.can_steal_brain_drain(stealer, victim, victim_pos, killer))
            .collect();
        for stealer in stealers {
            let base = self.lv_int(
                stealer,
                &SILENCER_BRAIN_DRAIN_V.permanent_int_steal_amount,
                0,
            );
            let bonus = if victim_silenced {
                self.lv_int(
                    stealer,
                    &SILENCER_BRAIN_DRAIN_V.silenced_bonus_int_steal_amount,
                    0,
                )
            } else {
                0
            };
            let victim = fall.root;
            let levels = self
                .level
                .get(victim)
                .map_or(0, |level| i32::from(level.0.saturating_sub(1)));
            let growth = self.def.get(victim).map_or(Fixed::ZERO, |def| {
                def.0.attributes.intelligence
                    + def.0.per_level.attributes.intelligence * Fixed::from_int(levels)
            });
            let learned = self.abilities.get(victim).map_or(0, |book| {
                rules::ATTRIBUTE_BONUS_POINTS * i32::from(book.attribute_bonus)
            });
            let stolen = self.modifiers.get(victim).map_or(0, |mods| {
                mods.active()
                    .filter_map(|held| match held.kind {
                        ModifierKind::Counter {
                            effect: EffectId::BRAIN_DRAIN_LOSS,
                            count,
                        } => Some(count),
                        _ => None,
                    })
                    .sum::<u32>() as i32
            });
            let victim_int = growth.to_int() + learned - stolen;
            let amount = (base + bonus).min(victim_int - 1).max(0) as u32;
            if amount == 0 {
                continue;
            }
            self.add_brain_drain_counter(stealer, stealer, EffectId::BRAIN_DRAIN_GAIN, amount);
            self.add_brain_drain_counter(fall.root, stealer, EffectId::BRAIN_DRAIN_LOSS, amount);
            self.ensure_stats(stealer);
            self.ensure_stats(fall.root);
        }
    }

    fn can_steal_brain_drain(
        &self,
        stealer: Entity,
        victim: Entity,
        victim_pos: bota_proto::Vec2,
        killer: Option<Entity>,
    ) -> bool {
        if !self.foes(stealer, victim)
            || self.wears_illusion(stealer)
            || !self.has_ability_or_innate(stealer, AbilityId::BRAIN_DRAIN)
        {
            return false;
        }
        if killer == Some(stealer) {
            return true;
        }
        let debuffed_by_stealer = self.modifiers.get(victim).is_some_and(|mods| {
            mods.active().any(|held| {
                let effect = held.kind.effect_id();
                held.source == Some(stealer)
                    && effect != EffectId::BRAIN_DRAIN_LOSS
                    && bota_core::effect_def(effect).is_some_and(|def| def.harmful)
            })
        });
        if debuffed_by_stealer {
            return true;
        }
        if !self.alive(stealer) {
            return false;
        }
        let range = self.widened_of(
            stealer,
            self.lv_int(
                stealer,
                &SILENCER_BRAIN_DRAIN_V.permanent_int_steal_range,
                0,
            ),
        );
        self.pos(stealer)
            .is_some_and(|pos| pos.within(victim_pos, range))
    }

    fn add_brain_drain_counter(
        &mut self,
        bearer: Entity,
        stealer: Entity,
        effect: EffectId,
        amount: u32,
    ) {
        let previous = self
            .modifiers
            .get(bearer)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::Counter {
                        effect: held_effect,
                        count,
                    } if held_effect == effect => Some(count),
                    _ => None,
                })
            })
            .unwrap_or(0);
        self.apply_ability_mod(
            bearer,
            ModifierKind::Counter {
                effect,
                count: previous.saturating_add(amount),
            },
            Some(stealer),
            AbilityId::BRAIN_DRAIN,
            None,
        );
    }

    /// Brain Drain "Suffer in Silence" damage bonus/reduction in basis points (`5 + 0.5*lvl + 7` percent
    /// with L10L talent) for `unit` if it owns non-broken `BRAIN_DRAIN`.
    pub(crate) fn brain_drain_damage_bp(&self, unit: Entity) -> i32 {
        if !self.alive(unit)
            || self.wears_illusion(unit)
            || self.broken(unit)
            || !self.has_ability_or_innate(unit, AbilityId::BRAIN_DRAIN)
        {
            return 0;
        }
        self.lv(unit, &SILENCER_BRAIN_DRAIN_V.damage_pct, 0).0 / 10
    }
}
