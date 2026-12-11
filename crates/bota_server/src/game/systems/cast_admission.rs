//! Whether a cast may begin: which targets, states and ability-specific rules refuse it.

use bota_core::ability_def;
use bota_proto::{AbilityId, RejectReason, Target};

use crate::game::{Entity, World};

impl World {
    pub(super) fn cast_target_allowed(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        target: Target,
    ) -> bool {
        if self.drafted_kits.enabled
            && ability.id == AbilityId::POOF
            && self.poof_destination(entity, target).is_none()
        {
            return false;
        }
        if ability.id == AbilityId::LITTLE_FRIENDS && !self.has_scepter(entity) {
            return false;
        }
        if ability.id == AbilityId::ENCHANT {
            let level = usize::from(ability.level.saturating_sub(1));
            if !self
                .unit_aimed_at(target)
                .is_some_and(|on| self.enchant_target_eligible(entity, on, level))
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn refuses_immune_target(
        &self,
        def: &bota_core::AbilityDef,
        target: Target,
    ) -> bool {
        self.unit_aimed_at(target).is_some_and(|on| {
            (def.refuses_debuff_immune && self.blocks_instant_effect(on, false))
                || (def.id == AbilityId::FORTUNES_END
                    && self.stats.get(on).is_some_and(|s| {
                        bota_core::ability_blocked_by_invulnerability(
                            def.id,
                            s.invulnerable,
                            s.song_sleep_only,
                        )
                    }))
        })
    }

    pub(crate) fn pending_refuses_immune_target(
        &self,
        caster: Entity,
        pending: crate::game::PendingCast,
    ) -> bool {
        let crate::game::PendingCast::Ability { slot, target } = pending else {
            return false;
        };
        ability_def(self.ability_in(caster, slot))
            .is_some_and(|def| self.refuses_immune_target(def, target))
    }

    /// What keeps an ability in a slot from going off at all right now,
    /// whoever asks: an order taken for it, or the cast itself. A passive one,
    /// or any one of an illusion (which casts nothing, and uses no item), one
    /// not learned or still cooling down, any one of a stunned or feared
    /// caster but what may be cast while stunned, and one Dota marks
    /// `ROOT_DISABLES` while its caster is rooted.
    /// Mana is asked last, by [`World::short_of_mana_for_cast`].
    /// Whether an ability slot is currently enabled/activatable by the simulation's own rules
    /// (excluding transient cooldown, mana and silence, which the view already reports separately).
    pub(crate) fn ability_enabled(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
    ) -> bool {
        if ability.level == 0 {
            return false;
        }
        if self.wears_illusion(entity) && !self.is_vengeance_illusion(entity) {
            return false;
        }
        if bota_core::ability_passive(ability.id, self.effective_upgrades_of(entity)) {
            return false;
        }
        self.linked_command_active(entity, ability.id)
            && self.ability_slot_available(entity, ability)
            && self.ability_upgrade_enabled(entity, ability.id)
            && self.ability_specific_refusal(entity, ability.id).is_none()
            && self.companion_slot_enabled(entity, ability.id)
    }

    pub(crate) fn cast_blocked(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &bota_core::AbilityDef,
    ) -> Option<RejectReason> {
        if !self.ability_upgrade_enabled(entity, ability.id) {
            return Some(RejectReason::NotCastable);
        }
        if let Some(reason) = self.ability_specific_refusal(entity, ability.id) {
            return Some(reason);
        }
        let ignores_disable = self.cast_ignores_disable(entity, ability.id);
        let oo_in_duel = self.can_cast_overwhelming_odds_in_duel(entity, ability.id);
        if ability.id == AbilityId::BERSERKERS_BLOOD && !self.has_shard(entity) {
            return Some(RejectReason::NotCastable);
        }
        let effective_def = bota_core::AbilityDef {
            passive: bota_core::ability_passive(ability.id, self.effective_upgrades_of(entity)),
            ..*def
        };
        bota_core::cast_refusal(
            &effective_def,
            bota_core::CastConditions {
                illusion: self.wears_illusion(entity) && !self.is_vengeance_illusion(entity),
                level: ability.level,
                cooldown: if ability.id == AbilityId::SUMMON_FAMILIARS && ability.auto_cast {
                    0
                } else {
                    self.cast_wait(entity, ability, def)
                },
                held: self.held(entity)
                    && !ignores_disable
                    && !self.can_smash_while_petrified(entity, ability.id),
                feared: (self.feared(entity) && !ignores_disable)
                    || (self.command_locked(entity) && !oo_in_duel && !ignores_disable),
                rooted: self.rooted(entity) || self.leashed(entity),
                muted: self.muted(entity),
            },
        )
    }

    fn ability_specific_refusal(&self, entity: Entity, ability: AbilityId) -> Option<RejectReason> {
        if let Some(reason) = self.summon_druid_refusal(entity, ability) {
            return Some(reason);
        }
        if self.drafted_kits.enabled
            && matches!(
                ability,
                AbilityId::SUN_RAY_TOGGLE_MOVE | AbilityId::SWITCH_DISCIPLINE
            )
        {
            return Some(RejectReason::Disabled);
        }
        if self.is_supernova_passenger(entity) && !self.supernova_allows_cast(entity, ability) {
            return Some(RejectReason::Disabled);
        }
        if Self::is_ringmaster_souvenir(ability) && self.current_souvenir(entity) != Some(ability) {
            return Some(RejectReason::NotCastable);
        }
        if (Self::is_largo_song(ability) && !self.is_in_amphibian_rhapsody(entity))
            || (ability == AbilityId::TAME_THE_BEASTS_CRACK
                && !self.is_channeling_tame_the_beasts(entity))
        {
            return Some(RejectReason::NotCastable);
        }
        if ability == AbilityId::SOLAR_BIND
            && let Some(reason) = self.solar_bind_refusal(entity)
        {
            return Some(reason);
        }
        if matches!(
            ability,
            AbilityId::ILLUMINATE_END | AbilityId::MOVE_SPIRIT | AbilityId::RETURN_SPIRIT
        ) && !self.linked_command_active(entity, ability)
        {
            return Some(RejectReason::Disabled);
        }
        if ability == AbilityId::BRISTLEBACK && !self.has_scepter(entity) {
            return Some(RejectReason::NotCastable);
        }
        if ability == AbilityId::MUTUALLY_ASSURED_DESTRUCTION && !self.has_shard(entity) {
            return Some(RejectReason::NotCastable);
        }
        if ability == AbilityId::ECLIPSE
            && !self.drafted_kits.enabled
            && self.carried_level(entity, AbilityId::LUCENT_BEAM) == 0
        {
            return Some(RejectReason::NotLearned);
        }
        if ability == AbilityId::DEMON_ZEAL && self.demon_zeal_locked(entity) {
            return Some(RejectReason::Disabled);
        }
        if ability == AbilityId::ARMAGEDDON && !self.armageddon_available(entity) {
            return Some(RejectReason::NotReady);
        }
        if ability == AbilityId::BALL_LIGHTNING && self.is_ball_lightning_active(entity) {
            return Some(RejectReason::Disabled);
        }
        if let Some(reason) = self.juggernaut_refusal(entity, ability) {
            return Some(reason);
        }
        if ability == AbilityId::DISPERSION && !self.has_shard(entity) {
            return Some(RejectReason::NotLearned);
        }
        if ability == AbilityId::WISP_RELOCATE && !self.can_teleport(entity) {
            return Some(RejectReason::Disabled);
        }
        if ability == AbilityId::WISP_TETHER_BREAK && !self.is_wisp_tethered(entity) {
            return Some(RejectReason::NotCastable);
        }
        None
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
}
