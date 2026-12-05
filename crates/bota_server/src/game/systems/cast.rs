//! Casting abilities: the checks, the cost, and the charges a cast hands
//! enemy items.

use bota_core::{NeutralAbility, ability_def, at_base_shop, item_def, rules};
use bota_proto::{AbilityId, AbilitySlot, Fixed, Inflictor, RejectReason, Target, UnitKind, Vec2};

use crate::game::{CastOrigin, Entity, World, ability_hooks};

use super::spell_block::SpellShield;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CastOutcome {
    Refused,
    Applied,
    Blocked,
}

/// A cast's resolved geometry before payment or an effect moves either body.
#[derive(Clone, Copy)]
pub(super) struct CastCommit {
    pub caster: Entity,
    pub ability: AbilityId,
    pub unit: Option<Entity>,
    pub point: Option<Vec2>,
    pub vector_end: Option<Vec2>,
    pub distance_squared: Option<i64>,
    target: Target,
    facing: Option<bota_proto::Angle>,
    facing_told_to: crate::game::EventVisibility,
    side: Option<bota_proto::Team>,
}
impl CastOutcome {
    pub fn went(self) -> bool {
        self != Self::Refused
    }
}

impl World {
    pub(super) fn with_cast_origin<T>(
        &mut self,
        source: Entity,
        ability: AbilityId,
        origin: CastOrigin,
        dispatch: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.cast_origin.take();
        if origin != CastOrigin::Primary {
            self.cast_origin = Some((source, ability, origin));
        }
        let result = dispatch(self);
        self.cast_origin = previous;
        result
    }

    pub(super) fn cast_origin_for(
        &self,
        source: Option<Entity>,
        ability: Option<AbilityId>,
    ) -> CastOrigin {
        self.cast_origin
            .filter(|&(caster, id, _)| {
                source == Some(caster) && ability.is_none_or(|ability| ability == id)
            })
            .map_or(CastOrigin::Primary, |(_, _, origin)| origin)
    }

    pub(super) fn cast_commit(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> CastCommit {
        let unit = self.unit_aimed_at(target);
        let (point, vector_end) = match target {
            Target::None => (None, None),
            Target::Unit(_) => (unit.and_then(|unit| self.pos(unit)), None),
            Target::Pos(point) => (Some(bota_core::clamp_to_map(point)), None),
            Target::Vector { start, end } => (
                Some(bota_core::clamp_to_map(start)),
                Some(bota_core::clamp_to_map(end)),
            ),
            Target::VectorUnit { end, .. } => (
                unit.and_then(|unit| self.pos(unit)),
                Some(bota_core::clamp_to_map(end)),
            ),
        };
        let distance_squared = self
            .pos(caster)
            .zip(point)
            .map(|(from, to)| from.distance_squared(to));
        CastCommit {
            caster,
            ability,
            unit,
            point,
            vector_end,
            distance_squared,
            target,
            facing: self.transform.get(caster).map(|body| body.facing),
            facing_told_to: self.scene_actor_audience(caster),
            side: self.team.get(caster).copied(),
        }
    }

    pub(super) fn tell_cast(&mut self, commit: CastCommit, rank: Option<u8>) {
        use crate::game::{Event, EventVisibility, wire_id};
        use bota_proto::{EventKind, SceneAudience};
        let visible = self.scene_actor_audience(commit.caster);
        let own = commit
            .side
            .map_or(EventVisibility::Nobody, EventVisibility::OneTeam);
        let point = match commit.target {
            Target::Pos(_) | Target::Vector { .. } => commit.point,
            Target::VectorUnit { .. } => commit.vector_end,
            Target::None | Target::Unit(_) => None,
        };
        self.events.push(Event::Fact {
            kind: EventKind::AbilityCast {
                caster: wire_id(commit.caster),
                ability: commit.ability,
                point,
                target: commit.unit.map(|unit| Box::new(wire_id(unit))),
                facing: commit.facing,
                level: rank.filter(|&level| level > 0),
                audience: Some(SceneAudience {
                    event: visible.seen_by(),
                    source: commit.facing_told_to.seen_by(),
                    target: own.seen_by(),
                    point: own.seen_by(),
                    level: own.seen_by(),
                }),
            },
            visible_to: visible,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }

    pub(crate) fn ability_is_toggle(&self, entity: Entity, id: AbilityId) -> bool {
        ability_def(id).is_some_and(|def| def.toggle())
            || (id == AbilityId::ARCTIC_BURN && self.has_scepter(entity))
    }

    /// Whether an entity stands at either base shop.
    pub fn at_shop(&self, entity: Entity) -> bool {
        let shop = self.shop_geometry();
        if self.kind.get(entity) == Some(&UnitKind::Courier) {
            return self
                .pos(entity)
                .zip(self.hull.get(entity))
                .is_some_and(|(at, hull)| bota_core::reaches_stash(&shop, at, hull.bound));
        }
        self.pos(entity).is_some_and(|at| at_base_shop(&shop, at))
    }

    /// Any shop location, for selling and backpack inactivity.
    pub fn at_any_shop(&self, entity: Entity) -> bool {
        let shop = self.shop_geometry();
        if self.kind.get(entity) == Some(&UnitKind::Courier) {
            return self.at_shop(entity)
                || self
                    .pos(entity)
                    .zip(self.hull.get(entity))
                    .is_some_and(|(pos, hull)| bota_core::at_secret_shop(&shop, pos, hull.bound));
        }
        self.pos(entity)
            .zip(self.hull.get(entity))
            .is_some_and(|(pos, hull)| bota_core::at_any_shop(&shop, pos, hull.bound))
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

    pub(crate) fn targeting(
        &self,
        caster: Entity,
        def: &bota_core::AbilityDef,
        alt_cast: bool,
    ) -> bota_core::AbilityDef {
        let upgrades = bota_proto::HeroUpgrades {
            scepter_blessing: self.has_scepter(caster),
            shard: self.has_shard(caster),
            ..Default::default()
        };
        let book = self.abilities.get(caster);
        bota_core::effective_targeting(def, upgrades, alt_cast, |key| {
            book.is_some_and(|book| book.has_talent_key(key))
        })
    }

    pub(crate) fn ability_cast_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Target {
        bota_core::ability_cast_target(
            ability,
            self.has_scepter(caster),
            crate::game::wire_id(caster),
            target,
        )
    }

    pub(crate) fn begin_ability_outcome(
        &mut self,
        entity: Entity,
        slot: AbilitySlot,
        target: Target,
    ) -> CastOutcome {
        let Some(ability) = self.ability_state(entity, slot) else {
            return CastOutcome::Refused;
        };
        self.acting_as(Inflictor::Ability(ability.id), |world| {
            world.begin_ability_outcome_as_acting(entity, slot, target)
        })
    }

    fn begin_ability_outcome_as_acting(
        &mut self,
        entity: Entity,
        slot: AbilitySlot,
        target: Target,
    ) -> CastOutcome {
        let at = usize::from(slot.0);
        let Some(ability) = self.ability_state(entity, slot) else {
            return CastOutcome::Refused;
        };
        let Some(def) = ability_def(ability.id) else {
            return CastOutcome::Refused;
        };
        if slot == super::objective::FIENDS_GATE_SLOT {
            let commit = self.cast_commit(entity, ability.id, target);
            return if self.cast_blocked(entity, ability, def).is_none()
                && self.warp_begins(entity, target)
            {
                self.tell_cast(commit, Some(ability.level));
                CastOutcome::Applied
            } else {
                CastOutcome::Refused
            };
        }
        if self.cast_blocked(entity, ability, def).is_some()
            || self.short_of_mana_for_cast(entity, ability)
            || self.selects_escape_box(target)
        {
            return CastOutcome::Refused;
        }
        if !self.cast_control_allows(entity, ability.id, def) {
            return CastOutcome::Refused;
        }
        if ability.id == AbilityId::IMPETUS {
            return if self.start_impetus_attack(entity, slot, target) {
                CastOutcome::Applied
            } else {
                CastOutcome::Refused
            };
        }
        if !self.cast_target_allowed(entity, ability, target) {
            return CastOutcome::Refused;
        }
        let target = self.ability_cast_target(entity, ability.id, target);
        let redirected = self.redirect_planar_pocket(entity, ability.id, target);
        let target = redirected.unwrap_or(target);
        let Some(shield) = self.block_aimed_ability(entity, def, target, redirected.is_some())
        else {
            return CastOutcome::Refused;
        };
        self.finish_ability_cast(
            entity,
            (at, ability, def),
            target,
            redirected.is_some(),
            shield,
        )
    }

    fn cast_target_allowed(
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

    pub(super) fn block_aimed_ability(
        &mut self,
        caster: Entity,
        def: &bota_core::AbilityDef,
        target: Target,
        redirected: bool,
    ) -> Option<SpellShield> {
        if self.refuses_immune_target(def, target) {
            return None;
        }
        let def = self.targeting(caster, def, false);
        if def.block != bota_core::BlockTiming::Cast {
            return Some(SpellShield::default());
        }
        if !redirected {
            return self.block_cast_target(caster, &def, target);
        }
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
            .unwrap_or(bota_proto::Team::Neutral);
        Some(self.resolve_spell_shield(caster, on, side, def.reflect, true))
    }

    fn finish_ability_cast(
        &mut self,
        entity: Entity,
        (at, ability, def): (usize, crate::game::AbilityState, &bota_core::AbilityDef),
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
        let mut pre_paid_mana = None;
        if cost > 0 && !self.has_blood_magic(entity) && self.has_enemy_nether_ward_in_range(entity)
        {
            pre_paid_mana = Some(self.spend_mana(entity, Fixed::from_int(cost)));
            self.on_ability_mana_spent_glacial_guard(entity, cost);
            self.on_mana_spent_nether_ward(entity, cost);
            self.on_mana_spent_largo(entity, cost);
            if !self.alive(entity) {
                self.set_ability_cooldown(entity, at, ability.id, Some(cooldown));
                self.tell_cast(committed, Some(ability.level));
                return CastOutcome::Applied;
            }
        }
        let adjust = if blocked {
            if ability.id == AbilityId::ARC_LIGHTNING {
                self.bounce_blocked_arc_lightning(
                    entity,
                    usize::from(ability.level.saturating_sub(1)),
                    target,
                );
            }
            self.spend_blocked_cast(entity, ability)
        } else {
            self.apply_redirectable_cast(entity, ability, target, redirected)
        };
        let Some(cooldown_adjust) = adjust else {
            return CastOutcome::Refused;
        };
        let recall_familiars = ability.id == AbilityId::SUMMON_FAMILIARS && ability.auto_cast;
        let cooldown = if ability.cooldown > 0 && !def.toggle() && !recall_familiars {
            self.consume_oblivion_savant_charge(entity);
            None
        } else {
            cooldown_adjust.apply(cooldown)
        };
        if !def.toggle() {
            self.record_oblivion_cast(entity, ability.id);
        }
        let paid =
            self.pay_for_ability(committed, ability.level, at, cost, cooldown, pre_paid_mana);
        if refund_rune_lick {
            self.restore_mana(entity, paid, None);
        }
        self.record_warp_payment(entity, ability.id, paid);
        self.on_visible_cast(entity, ability.id, def);
        self.queue_morph_echoes(entity, at, ability.id, target);
        if !blocked {
            self.finish_successful_slot_cast(entity, ability.id, target);
        }
        if def.procs_magic_stick
            && !def.toggle()
            && (blocked || self.ability_channel_duration(entity, ability, target) == 0)
        {
            self.trigger_last_word_on_cast(entity);
        }
        if !self.ability_is_toggle(entity, ability.id) {
            self.on_ability_cast_warpath(entity);
            if !blocked
                && def.block != bota_core::BlockTiming::Impact
                && let Some(on) = committed.unit
            {
                self.on_unit_spell_impact(entity, on, ability.id, false);
            }
            if let Some(reflection) = shield.reflection {
                self.reflect_ability(entity, ability.id, ability.level, target, reflection);
            }
            self.maybe_duplicate_soulbind_ability(entity, ability.id, ability.level, target);
        }
        if !blocked && ability.id == AbilityId::REINCARNATION {
            self.finish_wk_reincarnation_cast(entity, usize::from(ability.level.saturating_sub(1)));
        }
        if blocked {
            CastOutcome::Blocked
        } else {
            self.encore_repeat(entity, ability.id, target);
            CastOutcome::Applied
        }
    }

    pub(in crate::game::systems) fn on_unit_spell_impact(
        &mut self,
        caster: Entity,
        target: Entity,
        ability: AbilityId,
        reflected: bool,
    ) {
        if self.alive(target)
            && bota_core::ability_def(ability).is_some_and(bota_core::AbilityDef::unit_targeted)
        {
            if !reflected {
                self.trigger_spell_impact_proc(caster, target, ability);
            }
            self.trigger_hoodwink_decoy(caster, target);
        }
    }

    fn finish_successful_slot_cast(&mut self, entity: Entity, ability: AbilityId, target: Target) {
        if !self.ability_is_toggle(entity, ability) {
            self.brew_up_on_cast(entity);
        }
        self.finish_phoenix_slot_cast(entity, ability);
        self.finish_pangolier_slot_cast(entity, ability);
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

    fn on_visible_cast(&mut self, entity: Entity, ability: AbilityId, def: &bota_core::AbilityDef) {
        if !def.behavior.has(bota_core::Behavior::IGNORE_INVISIBLE)
            && ability != AbilityId::SILENT_AS_THE_GRAVE
            && !self.ability_is_toggle(entity, ability)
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
        if !redirected || self.item_wave_c.reflecting {
            return self.apply_ability_cast(entity, ability.id, ability.level, target);
        }
        // Handlers validate their specific targets before spending a charge.
        // Keep the redirect's targeting rules active during that validation.
        self.planar_redirect = Some((entity, ability.id));
        self.item_wave_c.reflecting = true;
        let result = self.apply_ability_cast(entity, ability.id, ability.level, target);
        self.item_wave_c.reflecting = false;
        self.planar_redirect = None;
        result
    }

    fn spend_blocked_cast(
        &mut self,
        entity: Entity,
        ability: crate::game::AbilityState,
    ) -> Option<crate::game::CooldownAdjust> {
        self.consume_ability_charge(entity, ability.id)
    }

    pub(super) fn release_impetus_attack(
        &mut self,
        caster: Entity,
        slot: AbilitySlot,
        victim: Entity,
    ) -> Option<crate::game::HitEffect> {
        let at = usize::from(slot.0);
        let held = *self.abilities.get(caster)?.slot(at)?;
        if held.id != AbilityId::IMPETUS
            || held.level == 0
            || held.cooldown > 0
            || self.silenced(caster)
            || self.short_of_mana_for_cast(caster, held)
        {
            return None;
        }
        let cost = self.ability_mana_cost(caster, held.id, held.level);
        let cooldown = self.ability_cooldown(caster, held.id, held.level);
        let committed =
            self.cast_commit(caster, held.id, Target::Unit(crate::game::wire_id(victim)));
        _ = self.pay_for_ability(committed, held.level, at, cost, Some(cooldown), None);
        Some(crate::game::HitEffect::Impetus {
            level: held.level - 1,
            from: self.pos(caster)?,
        })
    }

    pub(super) fn apply_ability_cast(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        level: u8,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        self.apply_ability_cast_from(entity, ability, level, target, CastOrigin::Primary)
    }

    pub(super) fn apply_ability_cast_from(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        level: u8,
        target: Target,
        origin: CastOrigin,
    ) -> Option<crate::game::CooldownAdjust> {
        self.with_cast_origin(entity, ability, origin, |world| {
            world.dispatch_ability_cast(entity, ability, level, target)
        })
    }

    fn dispatch_ability_cast(
        &mut self,
        entity: Entity,
        ability: AbilityId,
        level: u8,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        if let Some(spell) = NeutralAbility::of(ability) {
            let cast = if spell == NeutralAbility::Slam {
                self.cast_thunderhide_slam(entity, target)
                    .unwrap_or_else(|| self.cast_spell(entity, spell, level, target))
            } else {
                self.cast_spell(entity, spell, level, target)
            };
            return cast.then_some(crate::game::CooldownAdjust::None);
        }
        let result = ability_hooks(ability).and_then(|hooks| (hooks.on_cast)(self, entity, target));
        if result.is_some() && ability == AbilityId::SOLAR_BIND {
            return self.consume_ability_charge(entity, ability);
        }
        result
    }

    /// Pays a cast's cost and runs what a cast sets off; answers the mana it actually paid.
    fn pay_for_ability(
        &mut self,
        commit: CastCommit,
        rank: u8,
        at: usize,
        cost: i32,
        cooldown: Option<u32>,
        pre_paid_mana: Option<Fixed>,
    ) -> Fixed {
        let CastCommit {
            caster: entity,
            ability,
            target,
            ..
        } = commit;
        if ability != AbilityId::MISCHIEF {
            self.end_mischief(entity);
        }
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
            self.on_targeted_by_spell_storm_surge(commit);
            self.on_ability_cast_legion_commander(entity, ability);
            self.on_targeted_by_spell_cold_blooded(commit);
            self.on_ability_cast_windrunner(entity);
            self.on_ability_cast_overload(entity, ability);
            self.extend_arcane_curse_on_cast(entity);
            self.on_spell_cast_equilibrium(entity, ability);
            self.on_ability_cast_marci(entity, ability);
        }
        let (paid_in_blood, paid) = if let Some(already_paid) = pre_paid_mana {
            (false, already_paid)
        } else if self.pay_blood_magic_cost(entity, cost) {
            (true, Fixed::ZERO)
        } else {
            let spent = self.spend_mana(entity, Fixed::from_int(cost));
            if cost > 0 {
                self.on_ability_mana_spent_glacial_guard(entity, cost);
                self.on_mana_spent_nether_ward(entity, cost);
                self.on_mana_spent_largo(entity, cost);
            }
            (false, spent)
        };
        let is_attack_ability = ability_def(ability)
            .and_then(|def| bota_core::ability_data(def.key))
            .is_some_and(|data| data.behavior.has(bota_core::Behavior::ATTACK));
        if !is_attack_ability {
            self.on_cast_committed_neutral_to(entity, cost, paid_in_blood, commit.unit);
        }
        self.set_ability_cooldown(entity, at, ability, cooldown);
        self.on_ability_cast_rubick(entity, at, ability);
        self.tell_cast(commit, Some(rank));
        paid
    }

    fn set_ability_cooldown(
        &mut self,
        entity: Entity,
        at: usize,
        ability: AbilityId,
        cooldown: Option<u32>,
    ) {
        let Some(cooldown) = cooldown else {
            return;
        };
        if let Some(book) = self.abilities.get_mut(entity) {
            if let Some(held) = book.slots.get_mut(at) {
                held.cooldown = cooldown;
            }
            if Self::is_largo_song(ability) {
                for held in &mut book.slots {
                    if Self::is_largo_song(held.id) {
                        held.cooldown = cooldown;
                    }
                }
            }
        }
        self.share_savage_roar_cooldown(entity, ability, cooldown);
        self.share_discipline_cooldown(entity, ability, at, cooldown);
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
                    || (self.taunted(entity) && !oo_in_duel && !ignores_disable),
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

    /// Ticks before the slot can cast, including a possible Scepter recast.
    pub(crate) fn cast_wait(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &bota_core::AbilityDef,
    ) -> u32 {
        if let Some(charged_wait) = self.charge_lockout(entity, ability) {
            return charged_wait;
        }
        if ability.cooldown == 0 || def.toggle() {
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
            if other_side == side
                || !self.is_non_illusion_hero(other)
                || !self.shows(other_side, caster)
            {
                continue;
            }
            let Some(from) = self.pos(other) else {
                continue;
            };
            let holder = self.owner.get(other).copied();
            let Some(bag) = self.inventory.get(other) else {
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
                if stack.mute > 0 || super::gear::item_muted_for_foreign_owner(holder, stack) {
                    continue;
                }
                let Some(def) = item_def(stack.id) else {
                    continue;
                };
                if def.cast_charges == 0 || stack.charges >= def.cast_charges {
                    continue;
                }
                // The stick's radius is its carrier's, widened by the carrier's AoE bonus.
                let reach = self.widened_of(other, def.charge_radius().unwrap_or(0));
                if !from.within(at, reach) {
                    continue;
                }
                if best.is_none_or(|(_, cap)| def.cast_charges > cap) {
                    best = Some((slot, def.cast_charges));
                }
            }
            if let Some((slot, cap)) = best
                && let Some(stack) = self
                    .inventory
                    .get_mut(other)
                    .and_then(|bag| bag.slots[slot].as_mut())
            {
                stack.charges = stack.charges.saturating_add(1).min(cap);
            }
        }
    }

    /// Which ability sits in one of an entity's slots; `AbilityId(u16::MAX)`
    /// when there is none.
    pub fn ability_in(&self, entity: Entity, slot: AbilitySlot) -> AbilityId {
        self.ability_state(entity, slot)
            .map_or(AbilityId(u16::MAX), |held| held.id)
    }

    pub(crate) fn ability_state(
        &self,
        entity: Entity,
        slot: AbilitySlot,
    ) -> Option<crate::game::AbilityState> {
        if slot == super::objective::FIENDS_GATE_SLOT
            && self.kind.get(entity) == Some(&UnitKind::Hero)
        {
            return Some(crate::game::AbilityState {
                id: AbilityId::TWIN_GATE_WARP,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
        let book = self.abilities.get(entity)?;
        let index = usize::from(slot.0);
        book.slot(index)
            .filter(|_| book.is_entry_active(index))
            .copied()
            .map(|mut held| {
                held.level += self.scepter_ability_levels(entity, held.id);
                held
            })
    }
}
