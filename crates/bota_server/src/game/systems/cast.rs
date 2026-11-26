//! Casting abilities: the checks, the cost, and the charges a cast hands
//! enemy items.

use bota_core::{NeutralAbility, ability_def, at_base_shop, item_def, rules};
use bota_proto::{AbilityId, AbilitySlot, Fixed, RejectReason, Target, UnitKind};

use crate::game::{Entity, World, ability_hooks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CastOutcome {
    Refused,
    Applied,
    Blocked,
}
impl CastOutcome {
    pub fn went(self) -> bool {
        self != Self::Refused
    }
}

impl World {
    pub(crate) fn ability_is_toggle(&self, entity: Entity, id: AbilityId) -> bool {
        ability_def(id).is_some_and(|def| def.toggle)
            || (id == AbilityId::ARCTIC_BURN && self.has_scepter(entity))
    }

    /// Whether an entity stands at either base shop.
    pub fn at_shop(&self, entity: Entity) -> bool {
        if self.kind.get(entity) == Some(&UnitKind::Courier) {
            return self
                .pos(entity)
                .zip(self.hull.get(entity))
                .is_some_and(|(at, hull)| bota_core::reaches_stash(self.map, at, hull.bound));
        }
        self.pos(entity)
            .is_some_and(|at| at_base_shop(self.map, at))
    }

    /// Any shop location, for selling and backpack inactivity.
    pub fn at_any_shop(&self, entity: Entity) -> bool {
        if self.kind.get(entity) == Some(&UnitKind::Courier) {
            return self.at_shop(entity)
                || self
                    .pos(entity)
                    .zip(self.hull.get(entity))
                    .is_some_and(|(pos, hull)| {
                        bota_core::at_secret_shop(self.map, pos, hull.bound)
                    });
        }
        self.pos(entity)
            .zip(self.hull.get(entity))
            .is_some_and(|(pos, hull)| bota_core::at_any_shop(self.map, pos, hull.bound))
    }

    /// Casts one of an entity's abilities to the moment it has gone off:
    /// the checks, the ability's own work, and the cost.
    ///
    /// False when it did not go off, and then nothing was spent: the ability
    /// must be active and learned, the cooldown run out, the mana be there,
    /// and the ability itself must have found something to do.
    pub fn begin_ability(&mut self, entity: Entity, slot: AbilitySlot, target: Target) -> bool {
        self.begin_ability_outcome(entity, slot, target).went()
    }

    pub(crate) fn ability_cast_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Target {
        if (ability == AbilityId::ELECTRIC_VORTEX
            && self.has_scepter(caster)
            && matches!(target, Target::Unit(_)))
            || (ability == AbilityId::STATIC_REMNANT
                && target == Target::Unit(crate::game::wire_id(caster)))
        {
            Target::None
        } else {
            target
        }
    }

    pub(crate) fn begin_ability_outcome(
        &mut self,
        entity: Entity,
        slot: AbilitySlot,
        target: Target,
    ) -> CastOutcome {
        let at = usize::from(slot.0);
        let Some(ability) = self
            .abilities
            .get(entity)
            .and_then(|book| book.slots.get(at))
            .copied()
        else {
            return CastOutcome::Refused;
        };
        let Some(def) = ability_def(ability.id) else {
            return CastOutcome::Refused;
        };
        if self.cast_blocked(entity, ability, def).is_some()
            || self.short_of_mana_for_cast(entity, ability)
        {
            return CastOutcome::Refused;
        }
        if self.silenced(entity)
            && !def.cast_while_silenced
            && !self.can_cast_overwhelming_odds_in_duel(entity, ability.id)
        {
            return CastOutcome::Refused;
        }
        let cost = self.ability_mana_cost(entity, ability.id, ability.level);
        let cooldown = self.ability_cooldown(entity, ability.id, ability.level);
        let target = self.ability_cast_target(entity, ability.id, target);
        let redirected = self.redirect_planar_pocket(entity, ability.id, target);
        let target = redirected.unwrap_or(target);
        let blocked = if matches!(def.block, bota_core::BlockTiming::Cast) {
            if redirected.is_some() {
                let Target::Unit(id) = target else {
                    return CastOutcome::Refused;
                };
                let Some(sb) = self.of_wire(id).filter(|&u| self.alive(u)) else {
                    return CastOutcome::Refused;
                };
                let side = self
                    .team
                    .get(entity)
                    .copied()
                    .unwrap_or(bota_proto::Team::Neutral);
                if self.is_untargetable(sb) {
                    return CastOutcome::Refused;
                }
                self.try_spell_block(sb, side)
            } else {
                let Some(blocked) = self.block_cast_target(entity, ability.id, target) else {
                    return CastOutcome::Refused;
                };
                blocked
            }
        } else {
            false
        };
        let adjust = if blocked {
            if ability.id == AbilityId::SPIRIT_SIPHON {
                self.spend_blocked_spirit_siphon(
                    entity,
                    usize::from(ability.level.saturating_sub(1)),
                )
            } else if ability.id == AbilityId::PHANTOM_STRIKE {
                self.spend_blocked_phantom_strike(entity)
            } else if ability.id == AbilityId::RUPTURE {
                self.spend_blocked_rupture(entity)
            } else if ability.id == AbilityId::DISRUPTION {
                self.spend_blocked_disruption(entity, usize::from(ability.level.saturating_sub(1)))
            } else if ability.id == AbilityId::DEMONIC_PURGE {
                self.spend_blocked_demonic_purge(entity)
            } else {
                Some(crate::game::CooldownAdjust::None)
            }
        } else {
            match NeutralAbility::of(ability.id) {
                Some(spell) => self
                    .cast_spell(entity, spell, ability.level, target)
                    .then_some(crate::game::CooldownAdjust::None),
                None => {
                    let prev_reflecting = self.item_wave_c.reflecting;
                    if redirected.is_some() {
                        self.item_wave_c.reflecting = true;
                    }
                    let res = ability_hooks(ability.id)
                        .and_then(|hooks| (hooks.on_cast)(self, entity, target));
                    self.item_wave_c.reflecting = prev_reflecting;
                    res
                }
            }
        };
        let Some(cooldown_adjust) = adjust else {
            return CastOutcome::Refused;
        };
        let cooldown = if ability.cooldown > 0 && !def.toggle {
            self.consume_oblivion_savant_charge(entity);
            None
        } else {
            cooldown_adjust.apply(cooldown)
        };
        if !def.toggle {
            self.record_oblivion_cast(entity, ability.id);
        }
        self.pay_for_ability(entity, at, ability.id, cost, cooldown, target);
        if !blocked {
            match ability.id {
                AbilityId::TIME_LAPSE => self.apply_time_lapse_to(entity),
                AbilityId::TIME_LAPSE_ALLY => {
                    if let Target::Unit(id) = target
                        && let Some(unit) = self.of_wire(id)
                    {
                        self.apply_time_lapse_to(unit);
                    }
                }
                _ => {}
            }
        }
        if def.procs_magic_stick
            && !def.toggle
            && (blocked || self.ability_channel_duration(entity, ability, target) == 0)
        {
            self.trigger_last_word_on_cast(entity);
        }
        if !self.ability_is_toggle(entity, ability.id) {
            self.on_ability_cast_warpath(entity);
            self.trigger_spell_cast_proc(entity, ability.id, target);
            if matches!(target, Target::Unit(_))
                && ability.id != AbilityId::DEATH_SEEKER
                && !(ability.id == AbilityId::VOID && self.has_shard(entity))
                && matches!(def.block, bota_core::BlockTiming::Cast)
            {
                self.reflect_ability_if_echo_shell(entity, ability.id, ability.level, target);
            }
        }
        if !blocked && ability.id == AbilityId::REINCARNATION {
            self.finish_wk_reincarnation_cast(entity, usize::from(ability.level.saturating_sub(1)));
        }
        if blocked {
            CastOutcome::Blocked
        } else {
            CastOutcome::Applied
        }
    }

    fn pay_for_ability(
        &mut self,
        entity: Entity,
        at: usize,
        ability: AbilityId,
        cost: i32,
        cooldown: Option<u32>,
        target: Target,
    ) {
        self.expose_caster(entity, target);
        if !matches!(ability, AbilityId::SPIKED_CARAPACE | AbilityId::VENDETTA) {
            self.break_vendetta(entity);
        }
        self.on_ability_cast_weaver(entity, ability);
        // A toggle charges no Magic Stick (Liquipedia, *Magic Stick*).
        if ability_def(ability).is_some_and(|def| def.procs_magic_stick)
            && !self.ability_is_toggle(entity, ability)
        {
            self.charge_nearby_items(entity);
            self.on_targeted_by_spell_storm_surge(entity, target);
            self.on_ability_cast_legion_commander(entity, ability);
            self.on_targeted_by_spell_cold_blooded(entity, target);
            self.on_ability_cast_windrunner(entity);
            self.on_ability_cast_overload(entity, ability);
            self.extend_arcane_curse_on_cast(entity);
            self.on_spell_cast_equilibrium(entity, ability);
        }
        if !self.pay_blood_magic_cost(entity, cost) {
            if let Some(mana) = self.mana.get_mut(entity) {
                mana.mana = (mana.mana - Fixed::from_int(cost)).max(Fixed::ZERO);
            }
            self.consume_temp_mana(entity, cost);
        }
        if cost > 0 {
            self.on_ability_mana_spent_glacial_guard(entity, cost);
            self.on_mana_spent_nether_ward(entity, cost);
        }
        self.on_spell_cast_neutral(entity, cost);
        if let Some(cooldown) = cooldown
            && let Some(book) = self.abilities.get_mut(entity)
            && let Some(ability) = book.slots.get_mut(at)
        {
            ability.cooldown = cooldown;
        }
        self.tell_ability_triggered(entity, ability);
    }

    /// What keeps an ability in a slot from going off at all right now,
    /// whoever asks: an order taken for it, or the cast itself. A passive one,
    /// or any one of an illusion (which casts nothing, and uses no item), one
    /// not learned or still cooling down, any one of a stunned or feared
    /// caster but what may be cast while stunned, and one Dota marks
    /// `ROOT_DISABLES` while its caster is rooted.
    /// Mana is asked last, by [`World::short_of_mana_for_cast`].
    pub(crate) fn cast_blocked(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &bota_core::AbilityDef,
    ) -> Option<RejectReason> {
        if ability.id == AbilityId::BRISTLEBACK && !self.has_scepter(entity) {
            return Some(RejectReason::NotCastable);
        }
        if ability.id == AbilityId::ECLIPSE
            && !self.drafted_kits.enabled
            && self.carried_level(entity, AbilityId::LUCENT_BEAM) == 0
        {
            return Some(RejectReason::NotLearned);
        }
        if ability.id == AbilityId::ARMAGEDDON && !self.armageddon_available(entity) {
            return Some(RejectReason::NotReady);
        }
        if ability.id == AbilityId::BALL_LIGHTNING && self.is_ball_lightning_active(entity) {
            return Some(RejectReason::Disabled);
        }
        if ability.id == AbilityId::DISPERSION && !self.has_shard(entity) {
            return Some(RejectReason::NotLearned);
        }
        let scepter_enrage = ability.id == AbilityId::URSA_ENRAGE && self.has_scepter(entity);
        let shard_refraction = self.can_cast_refraction_while_disabled(entity, ability.id);
        let oo_in_duel = self.can_cast_overwhelming_odds_in_duel(entity, ability.id);
        if ability.id == AbilityId::BERSERKERS_BLOOD && !self.has_shard(entity) {
            return Some(RejectReason::NotCastable);
        }
        let effective_def = if ability.id == AbilityId::OVERLOAD && self.has_shard(entity) {
            bota_core::AbilityDef {
                passive: false,
                ..*def
            }
        } else {
            *def
        };
        bota_core::cast_refusal(
            &effective_def,
            bota_core::CastConditions {
                illusion: self.wears_illusion(entity) && !self.is_vengeance_illusion(entity),
                level: ability.level,
                cooldown: self.cast_wait(entity, ability, def),
                held: self.held(entity) && !scepter_enrage && !shard_refraction,
                feared: self.feared(entity) || (self.taunted(entity) && !oo_in_duel),
                rooted: self.rooted(entity) || self.leashed(entity),
            },
        )
    }

    /// Ticks before the slot can cast, including a possible Scepter recast.
    pub(crate) fn cast_wait(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &bota_core::AbilityDef,
    ) -> u32 {
        if ability.cooldown == 0 || def.toggle {
            return ability.cooldown;
        }
        self.oblivion_recast_wait(entity, ability.id)
            .map_or(ability.cooldown, |wait| wait.min(ability.cooldown))
    }

    /// Whether an entity has less mana than a cast of the ability in a slot
    /// costs.
    pub(crate) fn short_of_mana_for_cast(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
    ) -> bool {
        if self.has_blood_magic(entity) {
            return false;
        }
        let cost = self.ability_mana_cost(entity, ability.id, ability.level);
        self.mana.get(entity).map_or(0, |m| m.mana.to_int()) < cost
    }

    /// Gives every visible enemy cast's nearby real heroes one charge on their
    /// highest-priority active stick/wand in main inventory.
    fn charge_nearby_items(&mut self, caster: Entity) {
        if self.kind.get(caster).copied() != Some(UnitKind::Hero) {
            return;
        }
        let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        for other in self.entities.iter() {
            let Some(other_side) = self.team.get(other).copied() else {
                continue;
            };
            if other_side == side || !self.is_real_hero(other) || !self.shows(other_side, caster) {
                continue;
            }
            let Some(from) = self.pos(other) else {
                continue;
            };
            let bonus = self.aoe_bonus_of(other);
            let Some(bag) = self.inventory.get_mut(other) else {
                continue;
            };
            let mut best: Option<(usize, u8)> = None;
            for (slot, stack) in bag
                .slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .filter_map(|(idx, held)| held.as_ref().map(|s| (idx, s)))
            {
                if stack.mute > 0 {
                    continue;
                }
                let Some(def) = item_def(stack.id) else {
                    continue;
                };
                if def.cast_charges == 0 || stack.charges >= def.cast_charges {
                    continue;
                }
                // The stick's radius is its carrier's, widened by the carrier's AoE bonus.
                let reach = bota_core::widened(def.charge_radius().unwrap_or(0), bonus);
                if !from.within(at, rules::units(reach)) {
                    continue;
                }
                if best.is_none_or(|(_, cap)| def.cast_charges > cap) {
                    best = Some((slot, def.cast_charges));
                }
            }
            if let Some((slot, cap)) = best
                && let Some(stack) = bag.slots[slot].as_mut()
            {
                stack.charges = stack.charges.saturating_add(1).min(cap);
            }
        }
    }

    /// Which ability sits in one of an entity's slots; `AbilityId(u16::MAX)`
    /// when there is none.
    pub fn ability_in(&self, entity: Entity, slot: AbilitySlot) -> AbilityId {
        self.abilities
            .get(entity)
            .and_then(|book| book.slots.get(usize::from(slot.0)))
            .map_or(AbilityId(u16::MAX), |held| held.id)
    }
}
