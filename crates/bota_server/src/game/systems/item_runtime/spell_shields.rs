//! Spell-block and reflection handling shared by items and abilities.

use bota_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;
use bota_core::{ModifierKind, ReflectPolicy, SpellShieldSpec, ability_def, item_def, rules};
use bota_proto::{EffectId, ItemId, Target, Team, Vec2};

use super::super::spell_block::SpellReflection;
use crate::game::{Dispel, DispelPower, Entity, World, wire_id};

/// Whether an active Anti-Mage Counterspell shields its wearer.
pub(crate) fn wears_counterspell(on_it: &crate::game::Modifiers) -> bool {
    on_it
        .active()
        .any(|held| held.kind.effect_id() == EffectId::COUNTERSPELL)
}

impl World {
    pub(crate) fn use_spell_shield(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: SpellShieldSpec,
        reach: i32,
    ) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        if !self.is_hero(on) || !self.alive(on) || !self.item_ally_in_reach(user, on, reach) {
            return false;
        }
        match spec {
            SpellShieldSpec::Block { duration } => {
                // Linken's Sphere active only transfers to an allied hero, not self.
                if on == user {
                    return false;
                }
                let effective = self.item_cooldown(user, item);
                let ticks = if effective > 0 { effective } else { duration };
                self.put_item_modifier(user, item, on, ModifierKind::SpellBlock, ticks);
                true
            }
            SpellShieldSpec::Reflect { duration } => {
                self.dispel(on, Dispel::Debuffs, DispelPower::Basic);
                self.put_item_modifier(user, item, on, ModifierKind::EchoShell, duration);
                true
            }
        }
    }

    /// Consumes a transferred `ModifierKind::SpellBlock` or passive carried Linken's Sphere
    /// on `target` against a hostile cast from `from`.
    pub(crate) fn absorb_linkens(&mut self, target: Entity, from: Team) -> bool {
        if self.team.get(target).is_none_or(|&side| side == from) {
            return false;
        }
        // 0. Active Anti-Mage Counterspell blocks all enemy unit-targeted spells during its window
        // without expiring or consuming Linken's Sphere.
        if self.has_effect(target, EffectId::COUNTERSPELL) {
            return true;
        }
        // 1. Transferred Linken's buff takes priority.
        let mut took_block = false;
        self.remove_modifiers_where(target, crate::game::RemovalReason::Consumed, |m| {
            if !took_block && m.kind == ModifierKind::SpellBlock && m.ticks_left != Some(0) {
                took_block = true;
                true
            } else {
                false
            }
        });
        if took_block {
            self.tell_item_proc(ItemId::LINKENS_SPHERE, target, None);
            return true;
        }
        // 2. Passive carried Linken's Sphere (real heroes only, unmuted, off cooldown).
        if !self.is_non_illusion_hero(target) || self.owes_wait(target, ItemId::LINKENS_SPHERE) {
            return false;
        }
        let ready_slot = self.inventory.get(target).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .position(|held| {
                    held.is_some_and(|stack| {
                        stack.id == ItemId::LINKENS_SPHERE
                            && stack.mute == 0
                            && stack.cooldown == 0
                            && !self.item_muted_for(target, &stack)
                    })
                })
        });
        let Some(slot) = ready_slot else {
            return false;
        };
        let cooldown = self.item_cooldown(target, ItemId::LINKENS_SPHERE);
        if let Some(stack) = self
            .inventory
            .get_mut(target)
            .and_then(|bag| bag.slots[slot].as_mut())
        {
            stack.touched = true;
        }
        self.start_item_cooldown(target, ItemId::LINKENS_SPHERE, cooldown);
        self.tell_item_proc(ItemId::LINKENS_SPHERE, target, None);
        true
    }

    /// Whether `target` currently has an active Lotus Orb Echo Shell or Anti-Mage Counterspell.
    pub(crate) fn has_echo_shell(&self, target: Entity) -> bool {
        self.modifiers.get(target).is_some_and(|mods| {
            mods.active().any(|m| {
                m.kind == ModifierKind::EchoShell || m.kind.effect_id() == EffectId::COUNTERSPELL
            })
        })
    }

    /// Checks Lotus Orb reflection and Linken's Sphere block for a hostile unit-targeted item.
    ///
    /// Per Dota 7.42 rules, Lotus Orb's Echo Shell reflects the hostile cast back at `caster`
    /// WITHOUT blocking the original cast (so both effects occur unless Linken's Sphere is also
    /// active, in which case Echo Shell still reflects and Linken's Sphere blocks the incoming
    /// cast). Returns `true` only when Linken's Sphere blocked the incoming item.
    pub(crate) fn check_item_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        item: ItemId,
    ) -> bool {
        if bota_core::is_neutral_item(item) {
            return false;
        }
        let Some(from) = self.team.get(caster).copied() else {
            return false;
        };
        let shield = self.resolve_spell_shield(caster, target, from, ReflectPolicy::Reflect, false);
        if let Some(reflection) = shield.reflection
            && let Some(def) = item_def(item)
        {
            self.item_wave_c.reflecting = true;
            let _ = self.use_effect(target, 0, (item, def), Target::Unit(wire_id(caster)));
            self.item_wave_c.reflecting = false;
            self.finish_spell_reflection(caster, reflection);
        }
        shield.blocked
    }

    /// Unified Lotus Orb reflection + Linken's Sphere / Spell Block check for impact-timed
    /// ability projectiles. Tracks reflected missiles in [`ItemWaveCState::reflected_missiles`]
    /// so custom payload variants without a `reflected` field still reflect at most once.
    pub(crate) fn resolve_projectile_spell_shield(
        &mut self,
        missile: Entity,
        caster: Entity,
        target: Entity,
        ability_id: bota_proto::AbilityId,
        source_team: Team,
        payload_reflected: bool,
    ) -> bool {
        let reflected = payload_reflected | self.take_reflected_missile(missile);
        let level = self.carried_level(caster, ability_id).max(1);
        let blocked = self.check_ability_spell_shield(
            caster,
            target,
            ability_id,
            level,
            source_team,
            reflected,
        );
        if !blocked
            && ability_def(ability_id)
                .is_some_and(|def| def.block == bota_core::BlockTiming::Impact)
        {
            self.on_unit_spell_impact(caster, target, ability_id, reflected);
        }
        blocked
    }

    /// Checks Lotus Orb reflection and Linken's Sphere / Spell Block for a `BlockTiming::Impact`
    /// hostile unit-targeted ability projectile. Reflects back at `caster` on impact unless
    /// already `reflected`; returns `true` only if Spell Block / Linken's absorbed the impact.
    pub(crate) fn check_ability_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        source_team: Team,
        reflected: bool,
    ) -> bool {
        let policy = ability_def(ability_id).map_or(ReflectPolicy::Ignore, |def| def.reflect);
        let shield = self.resolve_spell_shield(caster, target, source_team, policy, reflected);
        if let Some(reflection) = shield.reflection {
            self.reflect_ability(
                caster,
                ability_id,
                level,
                Target::Unit(wire_id(target)),
                reflection,
            );
        }
        shield.blocked
    }

    pub(crate) fn reflect_ability_if_echo_shell(
        &mut self,
        caster: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        target: Target,
    ) {
        if let Some(on) = self.unit_aimed_at(target)
            && let (Some(&side), Some(def)) = (self.team.get(caster), ability_def(ability_id))
            && let Some(reflection) = self.spell_reflection(caster, on, side, def.reflect, false)
        {
            self.reflect_ability(caster, ability_id, level, target, reflection);
        }
    }

    pub(crate) fn reflect_ability(
        &mut self,
        caster: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        target: Target,
        reflection: SpellReflection,
    ) {
        if !self.alive(caster) {
            return;
        }
        let on = reflection.target;
        let level = if ability_id == bota_proto::AbilityId::SOLAR_BIND {
            self.carried_level(caster, bota_proto::AbilityId::SPIRIT_FORM)
                .max(1)
        } else {
            level
        };
        let bonus_debuff_amp = self.reflected_debuff_amp_of(on);
        let block_on_cast = bota_core::ability_def(ability_id)
            .is_some_and(|def| def.block == bota_core::BlockTiming::Cast);
        let absorbed = block_on_cast && self.try_spell_block(caster, reflection.side);
        if !absorbed {
            let back = self.reflected_target(caster, on, ability_id, target);
            self.item_wave_c.reflecting = true;
            self.item_wave_c.echo_cast = true;
            self.item_wave_c.reflect_debuff_amp_pct = bonus_debuff_amp;
            self.item_wave_c.reflect_source = Some((on, caster));
            self.apply_reflected_ability(caster, on, ability_id, level, back);
            self.item_wave_c.reflect_source = None;
        } else if ability_id == bota_proto::AbilityId::ARC_LIGHTNING {
            self.bounce_blocked_arc_lightning(
                on,
                usize::from(level.saturating_sub(1)),
                Target::Unit(wire_id(caster)),
            );
        }
        self.item_wave_c.reflecting = false;
        self.item_wave_c.echo_cast = false;
        self.item_wave_c.reflect_debuff_amp_pct = 0;
        self.finish_spell_reflection(caster, reflection);
    }

    pub(crate) fn finish_spell_reflection(&mut self, caster: Entity, reflection: SpellReflection) {
        if reflection.counterspell {
            self.on_counterspell_reflect(reflection.target, caster);
        } else {
            self.tell_item_proc(ItemId::LOTUS_ORB, reflection.target, Some(caster));
        }
    }

    fn reflected_target(
        &self,
        caster: Entity,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        target: Target,
    ) -> Target {
        if let Target::VectorUnit { end, .. } = target
            && bota_core::ability_def(ability_id)
                .is_some_and(|def| def.behavior.has(bota_core::Behavior::VECTOR_TARGETING))
            && let (Some(caster_pos), Some(on_pos)) = (self.pos(caster), self.pos(on))
        {
            let reflected_end = bota_core::clamp_to_map(Vec2 {
                x: caster_pos.x + (on_pos.x - end.x),
                y: caster_pos.y + (on_pos.y - end.y),
            });
            return Target::VectorUnit {
                unit: wire_id(caster),
                end: reflected_end,
            };
        }
        Target::Unit(wire_id(caster))
    }

    /// Marks `missile` as spawned by a spell reflection, pruning expired missiles.
    pub(crate) fn record_reflected_missile(&mut self, missile: Entity) {
        let tracking = &self.tracking;
        let missiles = &mut self.item_wave_c.reflected_missiles;
        missiles.retain(|&held| tracking.get(held).is_some());
        if !missiles.contains(&missile) {
            missiles.push(missile);
        }
    }

    /// Returns `true` and consumes the marker if `missile` was spawned by a reflection.
    pub(crate) fn take_reflected_missile(&mut self, missile: Entity) -> bool {
        let missiles = &mut self.item_wave_c.reflected_missiles;
        missiles
            .iter()
            .position(|&held| held == missile)
            .is_some_and(|at| {
                missiles.swap_remove(at);
                true
            })
    }

    /// The debuff duration bonus (%) a spell `reflector` sends back carries: its Counterspell's
    /// reflected debuff duration while Counterspell is active, nothing for a Lotus Orb.
    pub(crate) fn reflected_debuff_amp_of(&self, reflector: Entity) -> i16 {
        if !self.has_effect(reflector, EffectId::COUNTERSPELL) {
            return 0;
        }
        let rank = self
            .carried_level(reflector, bota_proto::AbilityId::COUNTERSPELL)
            .max(1)
            - 1;
        self.lv_int(
            reflector,
            &CS_V.reflected_debuff_duration_pct,
            usize::from(rank),
        ) as i16
    }

    /// Notes the debuff duration bonus a reflected tracking missile carries to its impact,
    /// forgetting those of missiles gone without one.
    pub(crate) fn record_reflected_debuff_amp(&mut self, missile: Entity, pct: i16) {
        let tracking = &self.tracking;
        let amps = &mut self.item_wave_c.reflected_debuff_amps;
        amps.retain(|&(held, _)| tracking.get(held).is_some());
        if pct != 0 {
            amps.push((missile, pct));
        }
    }

    /// Takes the debuff duration bonus a reflected tracking missile carried to its impact.
    pub(crate) fn take_reflected_debuff_amp(&mut self, missile: Entity) -> i16 {
        let amps = &mut self.item_wave_c.reflected_debuff_amps;
        amps.iter()
            .position(|&(held, _)| held == missile)
            .map_or(0, |at| amps.swap_remove(at).1)
    }

    fn apply_reflected_ability(
        &mut self,
        caster: Entity,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        back: Target,
    ) {
        if ability_id == bota_proto::AbilityId::SUNDER {
            let minimum = self.sunder_minimum(caster, usize::from(level.saturating_sub(1)));
            self.cast_sunder_with_minimum(on, back, minimum);
        } else if let Some(neutral) = bota_core::NeutralAbility::of(ability_id) {
            let _ = self.cast_spell(on, neutral, level, back);
        } else if ability_id == bota_proto::AbilityId::NIGHTMARE {
            self.reflect_nightmare(caster, on, level, back);
        } else if ability_id == bota_proto::AbilityId::FIENDS_GRIP {
            self.reflect_fiends_grip(caster, on, level);
        } else if ability_id == bota_proto::AbilityId::SOLAR_BIND {
            self.reflect_solar_bind(on, caster, level);
        } else {
            self.cast_reflected_hero_ability(caster, on, ability_id, level, back);
        }
    }

    fn cast_reflected_hero_ability(
        &mut self,
        caster: Entity,
        on: Entity,
        ability_id: bota_proto::AbilityId,
        level: u8,
        back: Target,
    ) {
        let Some(hooks) = crate::game::ability_hooks(ability_id) else {
            return;
        };
        // Inherit the original caster's talents (Dota 7.38+) alongside Scepter/Shard via
        // `reflect_source`, and temporarily grant `ability_id` at `level` on `on`'s book.
        let caster_talents = self.abilities.get(caster).map(|book| {
            let keys = if book.has_tree() {
                book.talent_keys
            } else {
                self.seats
                    .iter()
                    .find(|seat| seat.unit == Some(caster))
                    .and_then(|seat| bota_core::hero_talent_keys(seat.hero))
            };
            (book.tree, keys, book.talents)
        });
        let prev_talents = self
            .abilities
            .get(on)
            .map(|book| (book.tree, book.talent_keys, book.talents));
        let prev_level = self.abilities.get(on).and_then(|book| {
            book.slots
                .iter()
                .find(|s| s.id == ability_id)
                .map(|s| s.level)
        });
        let mut added_temp = false;
        if let Some(book) = self.abilities.get_mut(on) {
            if let Some((tree, keys, talents)) = caster_talents {
                book.tree = tree;
                book.talent_keys = keys;
                book.talents = talents;
            }
            if let Some(slot) = book.slots.iter_mut().find(|s| s.id == ability_id) {
                slot.level = level;
            } else {
                book.slots.push(crate::game::AbilityState {
                    id: ability_id,
                    level,
                    cooldown: 0,
                    auto_cast: false,
                });
                added_temp = true;
            }
        }
        let _ = (hooks.on_cast)(self, on, back);
        self.maybe_duplicate_soulbind_ability(on, ability_id, level, back);
        if let Some(book) = self.abilities.get_mut(on) {
            if let Some((tree, keys, talents)) = prev_talents {
                book.tree = tree;
                book.talent_keys = keys;
                book.talents = talents;
            }
            if added_temp {
                if let Some(pos) = book.slots.iter().rposition(|s| s.id == ability_id) {
                    book.slots.remove(pos);
                }
            } else if let Some(old) = prev_level
                && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ability_id)
            {
                slot.level = old;
            }
        }
    }
}
