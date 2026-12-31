//! Whether a cast may begin: which targets, states and ability-specific rules refuse it.

use dotaoss_core::{ability_def, admission};
use dotaoss_proto::{AbilityId, RejectReason, Target};

use crate::game::{Entity, World};

impl World {
    pub fn cast_target_allowed(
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

    /// Whether the unit a cast names is refused when the cast commits: invulnerable unless its
    /// data reaches one, or debuff immune for a spell that refuses that. Callers without a
    /// caster at hand ask this; [`World::cast_target_refusal`] asks the whole target stage.
    pub fn refuses_immune_target(&self, def: &dotaoss_core::AbilityDef, target: Target) -> bool {
        self.refuses_target_on_commit(None, def, target)
    }

    /// [`World::refuses_immune_target`] for a cast by `caster`.
    pub fn refuses_target_on_commit(
        &self,
        caster: Option<Entity>,
        def: &dotaoss_core::AbilityDef,
        target: Target,
    ) -> bool {
        let def = caster.map_or(*def, |caster| self.targeting(caster, def, false));
        self.unit_aimed_at(target).is_some_and(|on| {
            let spec = admission::TargetSpec::of_ability(&def);
            let spec = admission::TargetSpec {
                native: admission::NativeFilter {
                    self_target: admission::Native::Default,
                    needs: match spec.native.needs {
                        Some(admission::Need::StealHistory) => None,
                        other => other,
                    },
                    ..spec.native
                },
                ..spec
            };
            let facts = admission::TargetFacts {
                self_target: caster == Some(on),
                illusion: Some(self.wears_illusion(on)),
                invulnerable: Some(self.invulnerable_to(def.id, on)),
                untargetable: Some(
                    self.is_untargetable(on)
                        && !self.can_target_disrupted(def.id, on)
                        && !self.ensnare_targets_sleeping(def.id, on),
                ),
                debuff_immune: Some(self.is_debuff_immune(on)),
                magic_immune: Some(self.magic_immune(on)),
                has_mana: Some(
                    self.stats
                        .get(on)
                        .is_some_and(|s| s.max_mana > dotaoss_proto::Fixed::ZERO),
                ),
                ..admission::TargetFacts::default()
            };
            admission::admit_target(spec, facts).refusal().is_some()
        })
    }

    /// Whether a unit is invulnerable to a cast of `ability`.
    fn invulnerable_to(&self, ability: AbilityId, on: Entity) -> bool {
        !self.can_target_disrupted(ability, on)
            && self.stats.get(on).is_some_and(|stats| {
                dotaoss_core::ability_blocked_by_invulnerability(
                    ability,
                    stats.invulnerable,
                    stats.song_sleep_only,
                )
            })
    }

    /// The target stage of admission for a unit a cast of `def` names: Dota's target flags
    /// and the spell's native filter, read from exact facts.
    pub fn cast_target_refusal(
        &self,
        caster: Entity,
        def: &dotaoss_core::AbilityDef,
        on: Entity,
    ) -> Option<RejectReason> {
        let spec = admission::TargetSpec::of_ability(def);
        let facts = admission::TargetFacts {
            self_target: on == caster,
            illusion: Some(self.wears_illusion(on)),
            allied: self.team.get(on).is_some() && self.team.get(on) == self.team.get(caster),
            invulnerable: Some(self.invulnerable_to(def.id, on)),
            untargetable: Some(
                self.is_untargetable(on)
                    && !self.can_target_disrupted(def.id, on)
                    && !self.ensnare_targets_sleeping(def.id, on),
            ),
            debuff_immune: Some(self.is_debuff_immune(on)),
            magic_immune: Some(self.magic_immune(on)),
            steal_history: Some(self.rubick.source_of(on).is_some()),
            has_mana: Some(
                self.stats
                    .get(on)
                    .is_some_and(|s| s.max_mana > dotaoss_proto::Fixed::ZERO),
            ),
        };
        admission::admit_target(spec, facts).refusal()
    }

    /// The target stage of admission for a unit an item use names.
    pub fn item_target_refusal(
        &self,
        user: Entity,
        def: &dotaoss_core::ItemDef,
        on: Entity,
    ) -> Option<RejectReason> {
        let facts = admission::TargetFacts {
            self_target: on == user,
            illusion: Some(self.wears_illusion(on)),
            allied: self.team.get(on).is_some() && self.team.get(on) == self.team.get(user),
            invulnerable: Some(self.stats.get(on).is_some_and(|stats| stats.invulnerable)),
            untargetable: Some(self.is_untargetable(on)),
            debuff_immune: Some(self.is_debuff_immune(on)),
            magic_immune: Some(self.magic_immune(on)),
            steal_history: None,
            has_mana: None,
        };
        admission::admit_target(admission::TargetSpec::of_item(def), facts).refusal()
    }

    /// Magic immune by its kind (couriers), as opposed to debuff immune by a modifier.
    pub fn magic_immune(&self, on: Entity) -> bool {
        self.def.get(on).is_some_and(|def| def.0.spell_immune)
    }

    /// The re-check of a pending cast's target on the authoritative commit.
    pub fn pending_refuses_immune_target(
        &self,
        caster: Entity,
        pending: crate::game::PendingCast,
    ) -> bool {
        let crate::game::PendingCast::Ability { slot, target } = pending else {
            return false;
        };
        let Some(def) = ability_def(self.ability_in(caster, slot)) else {
            return false;
        };
        let def = self.targeting(caster, def, false);
        self.unit_aimed_at(target)
            .is_some_and(|on| self.cast_target_refusal(caster, &def, on).is_some())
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
    /// Upgrade grant check that routes Spirit Bear's Fetch to the bear's own Shard.
    pub fn ability_upgrade_satisfied(&self, entity: Entity, ability: AbilityId) -> bool {
        self.bear_ability_upgrade_override(entity, ability)
            .unwrap_or_else(|| self.ability_upgrade_enabled(entity, ability))
    }

    pub fn ability_enabled(&self, entity: Entity, ability: crate::game::AbilityState) -> bool {
        if ability.level == 0 {
            return false;
        }
        if self.wears_illusion(entity) && !self.is_vengeance_illusion(entity) {
            return false;
        }
        if dotaoss_core::ability_passive(ability.id, self.effective_upgrades_of(entity)) {
            return false;
        }
        self.linked_command_active(entity, ability.id)
            && self.ability_slot_available(entity, ability)
            && self.ability_upgrade_satisfied(entity, ability.id)
            && self.ability_specific_refusal(entity, ability.id).is_none()
            && self.companion_slot_enabled(entity, ability.id)
    }

    pub fn cast_blocked(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
    ) -> Option<RejectReason> {
        self.cast_order_refusal(entity, ability, def).or_else(|| {
            (self.held(entity) && !self.casts_through_stun(entity, ability.id))
                .then_some(RejectReason::Disabled)
        })
    }

    /// Whether `entity` casts `id` though it is stunned.
    pub fn casts_through_stun(&self, entity: Entity, id: AbilityId) -> bool {
        self.cast_ignores_disable(entity, id) || self.can_smash_while_petrified(entity, id)
    }

    /// What refuses an order to cast an ability, whatever it is aimed at and before its mana is
    /// asked. A stun does not: the order waits for it to end.
    pub fn cast_order_refusal(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
    ) -> Option<RejectReason> {
        if !self.ability_upgrade_satisfied(entity, ability.id) {
            return Some(RejectReason::NotCastable);
        }
        if let Some(reason) = self.ability_specific_refusal(entity, ability.id) {
            return Some(reason);
        }
        if let Some(reason) = self.elder_titan_spirit_stomp_refusal(entity, ability.id) {
            return Some(reason);
        }
        let ignores_disable = self.cast_ignores_disable(entity, ability.id);
        let oo_in_duel = self.can_cast_overwhelming_odds_in_duel(entity, ability.id);
        if ability.id == AbilityId::BERSERKERS_BLOOD && !self.has_shard(entity) {
            return Some(RejectReason::NotCastable);
        }
        let effective_def = dotaoss_core::AbilityDef {
            passive: dotaoss_core::ability_passive(ability.id, self.effective_upgrades_of(entity)),
            ..*def
        };
        dotaoss_core::cast_refusal(
            &effective_def,
            dotaoss_core::CastConditions {
                illusion: self.wears_illusion(entity) && !self.is_vengeance_illusion(entity),
                level: ability.level,
                cooldown: if ability.id == AbilityId::SUMMON_FAMILIARS && ability.auto_cast {
                    0
                } else {
                    self.cast_wait(entity, ability, def)
                },
                feared: self.feared(entity) && !ignores_disable,
                hexed: self.hexed(entity),
                rooted: self.rooted(entity) || self.leashed(entity),
                muted: self.muted(entity),
                silenced: !oo_in_duel && self.cast_silence_blocks(entity, ability.id),
            },
        )
    }

    fn ability_specific_refusal(&self, entity: Entity, ability: AbilityId) -> Option<RejectReason> {
        if let Some(reason) = self
            .summon_druid_refusal(entity, ability)
            .or_else(|| self.nothl_soul_refusal(entity, ability))
        {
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
        if ability == AbilityId::DEMON_ZEAL && self.demon_zeal_locked(entity) {
            return Some(RejectReason::Disabled);
        }
        if ability == AbilityId::ARMAGEDDON && !self.armageddon_available(entity) {
            return Some(RejectReason::NotReady);
        }
        if ability == AbilityId::BALL_LIGHTNING && self.is_ball_lightning_active(entity) {
            return Some(RejectReason::Disabled);
        }
        if dotaoss_core::admission::recast_blocking_effect(ability)
            .is_some_and(|effect| self.has_effect(entity, effect))
        {
            return Some(RejectReason::Disabled);
        }
        if let Some(reason) = self.juggernaut_refusal(entity, ability) {
            return Some(reason);
        }
        if let Some(reason) = self.dark_willow_refusal(entity, ability) {
            return Some(reason);
        }
        if ability == AbilityId::DISPERSION && !self.has_shard(entity) {
            return Some(RejectReason::NotLearned);
        }
        if ability == AbilityId::WISP_TETHER_BREAK && !self.is_wisp_tethered(entity) {
            return Some(RejectReason::NotCastable);
        }
        if let Some(reason) = self.bex_refusal(entity, ability) {
            return Some(reason);
        }
        None
    }

    /// Whether an entity has less mana than a cast of the ability in a slot
    /// costs.
    pub fn short_of_mana_for_cast(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
    ) -> bool {
        if let Some(short) = self.elder_titan_spirit_mana_short(entity, ability.id) {
            return short;
        }
        if self.has_blood_magic(entity) {
            return false;
        }
        let cost = self.ability_mana_cost(entity, ability.id, ability.level);
        self.mana.get(entity).map_or(0, |m| m.mana.to_int()) < cost
    }
}
