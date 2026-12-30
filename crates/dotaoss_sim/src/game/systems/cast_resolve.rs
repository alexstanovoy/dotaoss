//! What a cast does once admitted: the spell shield it meets, its effect, redirects and what follows.

use dotaoss_proto::{AbilityId, Fixed, Target};

use crate::game::{Entity, World};

use super::cast::CastOutcome;
use super::spell_block::SpellShield;

impl World {
    pub fn block_aimed_ability(
        &mut self,
        caster: Entity,
        def: &dotaoss_core::AbilityDef,
        target: Target,
        redirected: bool,
    ) -> Option<SpellShield> {
        if self.refuses_target_on_commit(Some(caster), def, target) {
            return None;
        }
        let def = self.targeting(caster, def, false);
        let policy = dotaoss_core::ShieldPolicy::of(&def);
        if policy.block != dotaoss_core::BlockTiming::Cast {
            return Some(SpellShield::default());
        }
        let reflect = policy.reflect_on_cast();
        let mut shield = if redirected {
            self.block_redirected_target(caster, target, reflect)?
        } else {
            self.block_cast_target(caster, &def, target, reflect)?
        };
        if policy.echo_needs_arrival && shield.blocked {
            shield.reflection = None;
        }
        Some(shield)
    }

    /// The shields of the unit a cast was redirected to, which its caster never chose.
    fn block_redirected_target(
        &mut self,
        caster: Entity,
        target: Target,
        reflect: dotaoss_core::ReflectPolicy,
    ) -> Option<SpellShield> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self
            .of_wire(id)
            .filter(|&unit| self.alive(unit) && !self.is_untargetable(unit))?;
        let side = self
            .team
            .get(caster)
            .copied()
            .unwrap_or(dotaoss_proto::Team::Neutral);
        Some(self.resolve_spell_shield(caster, on, side, reflect, true))
    }

    pub fn finish_ability_cast(
        &mut self,
        entity: Entity,
        (at, ability, def): (usize, crate::game::AbilityState, &dotaoss_core::AbilityDef),
        target: Target,
        redirected: bool,
        shield: SpellShield,
    ) -> CastOutcome {
        let blocked = shield.blocked;
        let committed = self.cast_commit(entity, ability.id, target);
        let cost = self.ability_mana_cost(entity, ability.id, ability.level);
        let refund_rune_lick = !blocked && self.rune_lick_refunds_mana(entity, ability.id, target);
        let cooldown = self.ability_cooldown(entity, ability.id, ability.level);
        // Phase 1: Pre-effect Nether Ward zap — spend mana and resolve ward hits before the
        // spell effect fires; if the zap kills the caster, put on cooldown and abort (`C21`).
        let plan = dotaoss_core::cast_plan::cast_plan(def);
        let edge = match plan.class {
            dotaoss_core::cast_plan::CastClass::AttackModifier => {
                dotaoss_core::cast_plan::At::AttackRelease
            }
            _ => dotaoss_core::cast_plan::At::CastPoint,
        };
        let owes_mana = plan.pays == edge && cost > 0 && !self.has_blood_magic(entity);
        let mut pre_paid_mana = None;
        let mut set_aside = Fixed::ZERO;
        if owes_mana && self.has_enemy_nether_ward_in_range(entity) {
            pre_paid_mana = Some(self.spend_mana(entity, Fixed::from_int(cost)));
            self.on_ability_mana_spent_glacial_guard(entity, cost);
            self.on_mana_spent_nether_ward(entity, cost);
            self.on_mana_spent_largo(entity, cost);
            if !self.alive(entity) {
                self.set_ability_cooldown(entity, at, ability.id, Some(cooldown));
                self.tell_cast(committed, Some(ability.level));
                return CastOutcome::Applied;
            }
        } else if owes_mana {
            set_aside = self.set_cast_mana_aside(entity, cost);
        }
        // Resolve an existing Last Word before reflection so a Last Word sent back
        // at Silencer waits for the next cast.
        let counts_as_cast = self.counts_as_cast(entity, ability.id);
        if def.procs_magic_stick
            && counts_as_cast
            && (blocked || self.ability_channel_duration(entity, ability, target) == 0)
        {
            self.trigger_last_word_on_cast(entity);
        }
        // The shield's copy lands first, then the original (Dota 7.42a: Nether Swap reflected
        // by a Lotus Orb swaps and shields its wearer before the caster's own swap lands).
        if counts_as_cast && let Some(reflection) = shield.reflection {
            self.reflect_ability(entity, ability.id, ability.level, target, reflection);
        }
        let mut absorbed = false;
        let adjust = if blocked {
            self.go_on_past_block(entity, ability.id, target, redirected);
            self.spend_blocked_cast(entity, ability)
        } else if let Some(adj) = self.apply_redirectable_cast(entity, ability, target, redirected)
        {
            Some(adj)
        } else if redirected {
            absorbed = true;
            self.spend_blocked_cast(entity, ability)
        } else {
            None
        };
        self.return_cast_mana(entity, set_aside);
        let Some(cooldown_adjust) = adjust else {
            return CastOutcome::Refused;
        };
        // A channel whose caster is held as it begins lets go at once, before anything ticks
        // (Dota 7.42a: the Fiend's Grip a Lotus Orb sends back stuns Bane, and his own grip
        // releases its victim after one pulse while the wearer's copy holds on).
        if !blocked
            && !absorbed
            && self.channel_held(entity)
            && self.ability_channel_duration(entity, ability, target) > 0
            && let Some(hooks) = crate::game::ability_hooks(ability.id)
        {
            (hooks.on_cancel)(self, entity, target);
        }
        let bill = super::cast_settle::CastBill {
            at,
            held: ability,
            cost,
            cooldown,
            adjust: cooldown_adjust,
            pre_paid_mana,
        };
        let paid = self.settle_cast(committed, bill);
        if refund_rune_lick {
            self.restore_mana(entity, paid, None);
        }
        self.record_warp_payment(entity, ability.id, paid);
        self.on_visible_cast(entity, ability.id, def);
        self.queue_morph_echoes(entity, at, ability.id, target);
        if !blocked && !absorbed {
            self.finish_successful_slot_cast(entity, ability.id, target);
        }
        if counts_as_cast {
            self.on_ability_cast_warpath(entity, ability.id);
            if !blocked
                && !absorbed
                && def.block != dotaoss_core::BlockTiming::Impact
                && let Some(on) = committed.unit
            {
                self.on_unit_spell_impact(entity, on, ability.id);
            }
            self.maybe_duplicate_soulbind_ability(entity, ability.id, ability.level, target);
        }
        if !blocked && !absorbed && ability.id == AbilityId::REINCARNATION {
            self.finish_wk_reincarnation_cast(entity, usize::from(ability.level.saturating_sub(1)));
        }
        if blocked {
            CastOutcome::Blocked
        } else if absorbed {
            CastOutcome::Applied
        } else {
            self.encore_repeat(entity, ability.id, target);
            CastOutcome::Applied
        }
    }

    pub fn on_unit_spell_impact(&mut self, caster: Entity, target: Entity, ability: AbilityId) {
        if self.alive(target)
            && dotaoss_core::ability_def(ability)
                .is_some_and(dotaoss_core::AbilityDef::unit_targeted)
        {
            self.trigger_spell_impact_proc(caster, target, ability);
            self.trigger_hoodwink_decoy(caster, target);
        }
    }

    fn finish_successful_slot_cast(&mut self, entity: Entity, ability: AbilityId, target: Target) {
        if self.counts_as_cast(entity, ability) {
            self.brew_up_on_cast(entity);
        }
        self.finish_phoenix_slot_cast(entity, ability);
        self.finish_pangolier_slot_cast(entity, ability);
        self.finish_bex_slot_cast(entity, ability);
        match ability {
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

    fn on_visible_cast(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        def: &dotaoss_core::AbilityDef,
    ) {
        if !def.behavior.has(dotaoss_core::Behavior::IGNORE_INVISIBLE)
            && ability != AbilityId::SILENT_AS_THE_GRAVE
            && self.counts_as_cast(entity, ability)
        {
            self.break_silent_as_the_grave(entity);
        }
    }

    fn apply_redirectable_cast(
        &mut self,
        entity: Entity,
        ability: crate::game::AbilityState,
        target: Target,
        redirected: bool,
    ) -> Option<crate::game::CooldownAdjust> {
        if !redirected || self.is_reflecting_cast() {
            return self.apply_ability_cast(entity, ability.id, ability.level, target);
        }
        // Handlers validate their specific targets before spending a charge.
        // Keep the redirect's targeting rules active during that validation.
        self.planar_redirect = Some((entity, ability.id));
        let result = self.with_reflected_cast(|world| {
            world.apply_ability_cast(entity, ability.id, ability.level, target)
        });
        self.planar_redirect = None;
        result
    }

    /// Runs what is left of a cast that a spell block stopped. From a target its caster never
    /// chose it goes on out of the caster's sight and reach, as the cast would have landed there;
    /// it stays the caster's own, which a copy sent back is not.
    fn go_on_past_block(
        &mut self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
        redirected: bool,
    ) {
        let Some(hooks) = crate::game::ability_hooks(ability) else {
            return;
        };
        let outer = (self.planar_redirect, self.planar_item_redirect);
        if redirected {
            self.planar_redirect = Some((caster, ability));
            self.planar_item_redirect = true;
        }
        let cast = crate::game::CastCx::of(self, caster, ability, target);
        (hooks.on_blocked)(self, cast);
        (self.planar_redirect, self.planar_item_redirect) = outer;
    }

    fn spend_blocked_cast(
        &mut self,
        entity: Entity,
        ability: crate::game::AbilityState,
    ) -> Option<crate::game::CooldownAdjust> {
        self.consume_ability_charge(entity, ability.id)
    }
}
