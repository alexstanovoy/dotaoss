//! What is on a unit: putting it on, doing its work each tick, taking it off.

use dotaoss_core::{
    Damage, ModifierKind, Ms, Rhythm, dismember_bite_tick, item_def, kind_def, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, ItemId, Period, Team};

use crate::engine::Entity;
use crate::game::{
    CastOrigin, Landed, Modifier, ModifierAllegiance, RemovalReason, World, checked_item_modifier,
    cooldown_after, disabled_in,
};

use super::cadence::{beats, beats_on, period_of};
use super::grenade::grenade_of;

pub mod duration;
pub mod flags;
pub mod targeting;

use duration::exact_total_beat;
pub use duration::{resisted_ticks, resisted_with_amp};
use flags::is_hard_disable_kind;

/// Whether admission adjusts the supplied duration.
#[derive(Clone, Copy)]
pub enum SrRule {
    /// Scale the base duration for eligible effects, including debuff amplification.
    Apply,
    /// Keep an already resolved duration or a fixed timer such as aura linger.
    Ignore,
}

/// Admission policy for effects subject to debuff immunity.
#[derive(Clone, Copy)]
pub enum BkbRule {
    /// Refuse the effect if debuff immunity would currently suppress it.
    Respect,
    /// Mark this instance as piercing.
    #[cfg_attr(not(test), allow(dead_code))]
    Pierce,
    /// Admit the effect with its normal immunity rules. Suppressed effects
    /// continue to count down and can take effect once immunity ends.
    Dormant,
}

/// Recipient and policies for a single modifier admission.
#[derive(Clone, Copy)]
pub struct ApplyCtx {
    pub target: Entity,
    pub resistance: SrRule,
    pub immunity: BkbRule,
}

impl ApplyCtx {
    pub fn fixed(target: Entity) -> Self {
        Self {
            target,
            resistance: SrRule::Ignore,
            immunity: BkbRule::Dormant,
        }
    }
}

/// What a rot of a level burns each [`rules::ROT_TICK_TICKS`].
pub fn rot_beat(level: u8, scepter: bool) -> i32 {
    let dps = dotaoss_core::ability_rank_value(&rules::ROT_DAMAGE_PER_SECOND, usize::from(level))
        + if scepter {
            rules::ROT_SCEPTER_DAMAGE_BONUS
        } else {
            0
        };
    dps * rules::ROT_TICK_TICKS as i32 / rules::TICKS_PER_SECOND as i32
}

/// Whether it is a grant of temporary mana (Soul Ring), however much of it is left.
fn grants_temp_mana(held: &Modifier) -> bool {
    checked_item_modifier(held.kind).is_some_and(|template| template.temp_mana > 0)
}

impl World {
    pub fn consume_depleted_kit_barriers(&mut self, target: Entity) {
        self.remove_modifiers_where(
            target,
            RemovalReason::Consumed,
            crate::game::depleted_kit_barrier,
        );
    }

    /// Installs an independent timed modifier instance with deterministic FIFO eviction when
    /// matching instances of the same effect reach `max_instances`.
    pub fn put_independent_modifier(
        &mut self,
        unit: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
        max_instances: usize,
    ) {
        let input = modifier.into();
        let effect = input.modifier.effect_id();
        let limit = max_instances.max(1);
        let existing = self.modifiers.get(unit).map_or(0, |mods| {
            mods.active()
                .filter(|held| held.effect_id() == effect)
                .count()
        });
        let mut to_drop = existing.saturating_add(1).saturating_sub(limit);
        if to_drop > 0 {
            self.remove_modifiers_where(unit, RemovalReason::Replaced, |held| {
                if to_drop > 0 && held.effect_id() == effect {
                    to_drop -= 1;
                    true
                } else {
                    false
                }
            });
        }
        self.put_modifier(unit, input.with_independent_stack(true));
    }

    /// Single removal funnel for modifiers on `unit`.
    ///
    /// Extracts every modifier matching `pred` (preserving order of kept records) and runs
    /// [`World::on_modifier_removed`] on each removed record so cleanup hooks (`SoulRing`
    /// `temp_mana` deduction, restoration stat sync, health-pool floor, and expiry/dispel
    /// triggers) can never be bypassed.
    pub fn remove_modifiers_where(
        &mut self,
        unit: Entity,
        reason: RemovalReason,
        mut pred: impl FnMut(&Modifier) -> bool,
    ) -> usize {
        self.remove_modifiers_where_with_extra(unit, reason, |held, _| pred(held))
    }

    /// Whether `unit` wears `effect`, whoever laid it.
    pub fn has_effect(&self, unit: Entity, effect: EffectId) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|on_it| on_it.active().any(|held| held.effect_id() == effect))
    }

    /// How many stacks of `effect` the first of it on `unit` holds.
    pub fn stacks_of(&self, unit: Entity, effect: EffectId) -> u16 {
        self.modifiers
            .get(unit)
            .and_then(|on_it| {
                on_it.active().find_map(|held| match held.kind {
                    ModifierKind::Stacks {
                        effect: of, stacks, ..
                    } if of == effect => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    /// Takes `effect` off `unit`, whoever laid it; how many of it there were.
    pub fn remove_effect(
        &mut self,
        unit: Entity,
        reason: RemovalReason,
        effect: EffectId,
    ) -> usize {
        self.remove_modifiers_where(unit, reason, |held| held.effect_id() == effect)
    }

    pub fn remove_modifiers_where_with_extra(
        &mut self,
        unit: Entity,
        reason: RemovalReason,
        pred: impl FnMut(&Modifier, &crate::game::ModifierExtra) -> bool,
    ) -> usize {
        self.mark_changed();
        let mut changes = super::restoration::Changes::of(self.modifiers.get(unit));
        let mut removed = std::mem::take(&mut self.removed_modifiers_scratch);
        removed.clear();
        let count = self.modifiers.extract_where(unit, pred, &mut removed);
        if count == 0 {
            if removed.capacity() > self.removed_modifiers_scratch.capacity() {
                self.removed_modifiers_scratch = removed;
            }
            return 0;
        }
        let live_removal = !matches!(reason, RemovalReason::Teardown | RemovalReason::Death);
        let mut health_or_temp_mana = false;
        for held in &removed {
            changes.note(held.kind);
            if live_removal
                && modifies_health_or_temp_mana(
                    held.kind,
                    self.modifiers.stat_buff(held),
                    self.modifiers.delta(held),
                )
            {
                health_or_temp_mana = true;
            }
        }
        for held in &mut removed {
            let origin = self.modifiers.extra(held).origin;
            let queued = self.hits.len();
            if live_removal {
                self.on_spirit_modifier_removed(unit, held, reason);
            }
            self.on_modifier_removed(unit, held, reason);
            if live_removal {
                self.finish_hero_modifier(unit, held, reason);
            }
            self.bind_origin(queued, held.source, origin);
            self.modifiers.release(held);
        }
        removed.clear();
        if removed.capacity() > self.removed_modifiers_scratch.capacity() {
            self.removed_modifiers_scratch = removed;
        }
        if health_or_temp_mana {
            self.faded_health_floor(unit);
            changes.receiver = false;
        }
        self.refresh_restoration(unit, changes);
        count
    }

    /// Runs per-modifier cleanup hooks whenever a modifier leaves `unit`.
    fn finish_hero_modifier(&mut self, unit: Entity, removed: &Modifier, reason: RemovalReason) {
        use dotaoss_proto::EffectId;
        match removed.effect_id() {
            EffectId::EARTH_SPIRIT_PETRIFIED | EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY => {
                let suppressed = removed.effect_id() == EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY
                    && self.is_debuff_immune(unit);
                self.finish_petrify(unit, reason == RemovalReason::Expired && !suppressed);
            }
            EffectId::SILENT_AS_THE_GRAVE => self.land_after_silent_as_the_grave(unit),
            EffectId::EARTH_SPIRIT_MAGNETIZE | EffectId::EARTH_SPIRIT_MAGNETIZE_SELF => {
                if let Some(source) = removed.source {
                    self.finish_magnetize(unit, source, reason == RemovalReason::Expired);
                }
            }
            _ => {}
        }
        self.on_centaur_modifier_removed(unit, removed, reason);
    }

    /// Deducts remaining Soul Ring temporary mana on any non-teardown removal (natural expiry,
    /// enemy dispel, replacement, or capacity eviction) so replacing or dispelling Soul Ring
    /// never leaks temporary mana.
    fn deduct_temp_mana(&mut self, unit: Entity, removed: &Modifier) {
        if !grants_temp_mana(removed) {
            return;
        }
        if let ModifierKind::ItemBuff { amount, .. } = removed.kind
            && amount > 0
            && let Some(pool) = self.mana.get_mut(unit)
        {
            pool.mana = (pool.mana - Fixed::from_int(amount)).max(Fixed::ZERO);
        }
        if self.consume_temp_mana(unit, 0) {
            return;
        }
        let fractions = &mut self.temp_mana.temp_mana_fractions;
        if let Ok(index) = fractions.binary_search_by_key(&unit, |&(held, _)| held) {
            fractions.remove(index);
        }
    }

    fn on_modifier_removed(&mut self, unit: Entity, removed: &Modifier, reason: RemovalReason) {
        if removed.effect_id() == dotaoss_proto::EffectId::REACTIVE_TAZER
            && let Some(caster) = removed.source
        {
            self.reactive_tazer_removed(unit, caster, reason);
        }
        if let ModifierKind::Barrier {
            effect: dotaoss_proto::EffectId::REACTIVE_ARMOR_BOMB,
            remaining,
            ..
        } = removed.kind
        {
            self.finish_reactive_bomb(
                unit,
                Modifier::damage_amount(remaining, removed.damage_fraction),
                reason,
            );
        }
        self.remove_glaives_partner(unit, removed);
        if matches!(
            removed.effect_id(),
            dotaoss_proto::EffectId::DREAM_COIL | dotaoss_proto::EffectId::DREAM_COIL_BREAK_STUN
        ) {
            self.on_dream_coil_removed(unit, removed);
        }
        if removed.effect_id() == EffectId::BANE_NIGHTMARE {
            self.remove_nightmare_invulnerability(unit, removed.source);
        }
        if removed.effect_id() == EffectId::TELEKINESIS {
            self.on_telekinesis_removed(unit, reason);
        }
        if removed.effect_id() == EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
            && let Some(caster) = removed.source
        {
            self.on_noxious_plague_removed(unit, caster, reason);
        }
        if matches!(
            removed.kind,
            ModifierKind::Barrier {
                effect: dotaoss_proto::EffectId::APHOTIC_SHIELD,
                ..
            }
        ) {
            self.on_aphotic_shield_removed(unit, reason);
        }
        if reason == RemovalReason::Death {
            if let ModifierKind::Malefice { eidolon_spawns, .. } = removed.kind
                && let Some(caster) = removed.source
            {
                self.spawn_malefice_eidolons(caster, unit, eidolon_spawns);
            }
            return;
        }
        if reason == RemovalReason::Teardown {
            return;
        }
        if removed.effect_id() == EffectId::LVL_PAIN_DEBUFF
            && let Some(caster) = removed.source
        {
            self.finish_lvl_pain_curse(unit, caster, reason);
        }
        if reason == RemovalReason::Expired {
            self.lycan_modifier_expired(unit, removed);
        }
        self.deduct_temp_mana(unit, removed);
        if reason != RemovalReason::Replaced
            && is_hard_disable_kind(removed.kind)
            && !self.has_effect(unit, removed.effect_id())
        {
            self.on_hard_disable_ended_starforge(unit, removed.source);
        }
        if reason == RemovalReason::Expired
            && let ModifierKind::Stacks {
                effect: dotaoss_proto::EffectId::THUNDERHIDE_DRUM,
                stacks,
                ..
            } = removed.kind
            && stacks > 1
            && let Some(source) = removed.source
        {
            self.put_modifier(unit, super::beastmaster::drum_modifier(source, stacks - 1));
        }
        if removed.inflictor
            == Some(Inflictor::Ability(
                dotaoss_core::NeutralAbility::TakeOff.id(),
            ))
        {
            self.ensure_stats(unit);
            self.settle_free_pathing_end(unit, None);
        }
        if reason == RemovalReason::Expired && removed.tick_schedule().fires_final() {
            self.tick_expired_dot(unit, removed);
        }
        match removed.kind {
            ModifierKind::Spell { ability, level, .. }
                if super::bubble::is_bubble(ability)
                    && matches!(
                        reason,
                        RemovalReason::Expired | RemovalReason::Dispelled | RemovalReason::Consumed
                    ) =>
            {
                self.burst_bubble(unit, removed.source, ability, level);
            }
            ModifierKind::Cyclone {
                drop_damage,
                movable_speed,
                ..
            } => {
                if movable_speed > 0 {
                    self.ensure_stats(unit);
                    self.settle_free_pathing_end(unit, None);
                }
                if drop_damage > 0
                    && matches!(reason, RemovalReason::Expired | RemovalReason::Dispelled)
                {
                    self.ensure_stats(unit);
                    match (removed.inflictor, removed.source) {
                        (Some(Inflictor::Item(item)), Some(caster)) => {
                            self.push_item_magic_hit(caster, item, unit, drop_damage);
                        }
                        (Some(Inflictor::Ability(ability)), _) => {
                            self.hits.push_back(crate::game::Hit::spell_damage(
                                removed.source,
                                dotaoss_core::Credit::Ability(ability),
                                unit,
                                drop_damage,
                                DamageKind::Magical,
                            ))
                        }
                        _ => {}
                    }
                }
            }
            ModifierKind::Marker {
                effect: dotaoss_proto::EffectId::CURSED_CROWN,
            } => {
                self.on_cursed_crown_removed(unit, removed.source, reason);
            }
            ModifierKind::ShadowStrike {
                scepter_scream: true,
                ..
            } if matches!(reason, RemovalReason::Expired | RemovalReason::Dispelled)
                && let Some(caster) = removed.source =>
            {
                self.emit_scepter_shadow_strike_scream(caster, unit);
            }
            ModifierKind::EarthSpikeStun { damage, .. }
                if reason == RemovalReason::Dispelled
                    && damage > 0
                    && !self.is_spell_blocked(unit, false) =>
            {
                self.push_spell_hit(
                    removed.source,
                    AbilityId::EARTH_SPIKE,
                    unit,
                    damage,
                    DamageKind::Magical,
                );
            }
            ModifierKind::SpikeStun { damage, .. }
                if reason == RemovalReason::Dispelled
                    && damage > 0
                    && !self.is_spell_blocked(unit, false)
                    && let Some(dotaoss_proto::Inflictor::Ability(ability)) = removed.inflictor =>
            {
                self.push_spell_hit(removed.source, ability, unit, damage, DamageKind::Magical);
            }
            ModifierKind::RavageStun { damage, .. }
                if reason == RemovalReason::Dispelled
                    && damage > 0
                    && !self.is_spell_blocked(unit, false) =>
            {
                self.push_spell_hit(
                    removed.source,
                    AbilityId::RAVAGE,
                    unit,
                    damage,
                    DamageKind::Magical,
                );
            }
            ModifierKind::Periodic {
                effect: dotaoss_proto::EffectId::COLD_EMBRACE,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_cold_embrace_expired(unit, removed);
            }
            ModifierKind::BladeFury { .. } => {
                self.dispel(
                    unit,
                    crate::game::Dispel::Debuffs,
                    crate::game::DispelPower::Basic,
                );
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::SHALLOW_GRAVE,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_shallow_grave_expired(unit, removed);
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::ORACLE_FALSE_PROMISE,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_false_promise_expired(unit, removed);
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::GHOSTSHIP_RUM_ABSORB,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_kunkka_rum_absorb_expired(unit, removed);
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::X_MARKS_THE_SPOT,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_kunkka_x_mark_expired(unit, removed);
            }
            ModifierKind::LastWord { level, .. } => {
                self.ensure_stats(unit);
                if reason == RemovalReason::Expired {
                    self.trigger_last_word(unit, removed.source, level);
                }
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::ASTRAL_IMPRISONMENT_PRISON,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_astral_imprisonment_expired(unit);
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::ARCTIC_BURN_FLIGHT,
                ..
            } if reason == RemovalReason::Expired => {
                self.finish_arctic_burn(unit);
            }
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::CLINKZ_WIND_WALK,
                ..
            } if reason == RemovalReason::Expired => self.end_skeleton_walk(unit),
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::CLINKZ_DEATH_PACT,
                ..
            } if reason == RemovalReason::Expired => self.end_death_pact(unit),
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::OVERCLOCKING,
                ..
            } if reason == RemovalReason::Expired => self.on_overclocking_expired(unit),
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::JETPACK,
                ..
            } => self.land_jetpack(unit),
            ModifierKind::StatMod {
                effect: dotaoss_proto::EffectId::POWER_COG_PUSH,
                ..
            } => self.end_cog_push(unit),
            ModifierKind::WraithDelay { killer, .. } if reason == RemovalReason::Expired => {
                self.bury_wraith_expired(
                    unit,
                    killer.and_then(|id| self.of_wire(id)),
                    removed.ticks_total.unwrap_or_default(),
                );
            }
            _ => {}
        }
    }

    fn tick_expired_dot(&mut self, unit: Entity, removed: &Modifier) {
        match removed.kind {
            ModifierKind::ShadowStrike { .. } => self.tick_shadow_strike(unit, *removed),
            ModifierKind::BattleHunger { .. } => self.tick_battle_hunger(unit, removed),
            ModifierKind::BloodslingerDebuff { .. } => {
                self.tick_bloodslinger_debuff(unit, *removed);
            }
            ModifierKind::BloodGrenade { .. } => self.tick_blood_grenade(unit, *removed),
            ModifierKind::SoulDamage { .. } => self.tick_soul_damage(unit, *removed),
            ModifierKind::ViperPoisonAttack { .. } | ModifierKind::CorrosiveSkinSlow { .. } => {
                self.tick_viper_dot(unit, *removed);
            }
            ModifierKind::ViperNethertoxin { .. } => self.tick_nethertoxin(unit, *removed),
            ModifierKind::Periodic { .. } => self.fire_periodic_beat(unit, removed),
            _ => {}
        }
    }

    fn tick_shadow_strike(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::ShadowStrike {
            tick_damage,
            period,
            since,
            ..
        } = modifier.kind
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        if beats_on(modifier.tick_schedule(), elapsed, period) {
            self.deal_periodic_spell_damage(
                modifier.source,
                Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
                entity,
                tick_damage,
                DamageKind::Magical,
                false,
            );
        }
    }

    fn tick_battle_hunger(&mut self, entity: Entity, modifier: &Modifier) {
        let ModifierKind::BattleHunger {
            tick_damage, since, ..
        } = modifier.kind
        else {
            return;
        };
        const PERIOD: Period = Period::of_ticks::<{ rules::BATTLE_HUNGER_INTERVAL_TICKS }>();
        let elapsed = self.tick.saturating_sub(since);
        if beats_on(modifier.tick_schedule(), elapsed, PERIOD)
            && self.alive(entity)
            && tick_damage > 0
            && (elapsed > 0 || self.claim_initial_beat(entity, modifier))
        {
            self.push_spell_hit(
                modifier.source,
                AbilityId::BATTLE_HUNGER,
                entity,
                tick_damage,
                DamageKind::Pure,
            );
        }
    }

    fn tick_bloodslinger_debuff(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::BloodslingerDebuff { dps, since, .. } = modifier.kind else {
            return;
        };
        let since_then = self.tick.saturating_sub(since);
        if since_then > 0 && beats(since_then, period_of(rules::TICKS_PER_SECOND)) {
            self.deal_periodic_spell_damage(
                modifier.source,
                modifier.inflictor,
                entity,
                dps,
                DamageKind::Magical,
                false,
            );
        }
    }

    fn tick_blood_grenade(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::BloodGrenade { since } = modifier.kind else {
            return;
        };
        let Some(spec) = grenade_of(modifier.inflictor) else {
            return;
        };
        let since_then = self.tick.saturating_sub(since);
        if since_then > 0
            && beats(since_then, period_of(rules::TICKS_PER_SECOND))
            && self.alive(entity)
        {
            self.push_hit(
                modifier.source,
                entity,
                spec.damage_per_second,
                DamageKind::Magical,
                modifier.inflictor,
            );
        }
    }

    fn tick_soul_damage(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::SoulDamage {
            dps,
            current_hp_pct,
            since,
            ..
        } = modifier.kind
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        if beats_on(modifier.tick_schedule(), elapsed, Period::SECOND) && self.alive(entity) {
            let pct_dmg = if current_hp_pct > 0 {
                let cur_hp = self.health.get(entity).map_or(0, |h| h.hp.to_int().max(0));
                (i64::from(cur_hp) * i64::from(current_hp_pct) / 100) as i32
            } else {
                0
            };
            let total = Modifier::damage_amount(dps, modifier.damage_fraction)
                .saturating_add(Damage::whole(pct_dmg));
            if total > Damage::ZERO && (elapsed > 0 || self.claim_initial_beat(entity, &modifier)) {
                if modifier.effect_id() == EffectId::JIDI_POLLEN_BAG {
                    self.hits.push_back(
                        crate::game::Hit::spell_damage(
                            modifier.source,
                            dotaoss_core::Credit::from_option(
                                modifier.inflictor,
                                dotaoss_core::Credit::Item(
                                    super::item_runtime::neutral::JIDI_POLLEN_BAG,
                                ),
                            ),
                            entity,
                            total,
                            DamageKind::Magical,
                        )
                        .with_flags(
                            dotaoss_core::DamageFlags::HPLOSS
                                .union(dotaoss_core::DamageFlags::NON_LETHAL),
                        ),
                    );
                } else {
                    self.push_damage(
                        modifier.source,
                        entity,
                        total,
                        DamageKind::Magical,
                        modifier.inflictor,
                    );
                }
            }
        }
    }

    /// Claims the beat that `modifier`, as it was laid on `entity`, takes in the tick it counts from.
    /// It has one, however often it is laid in that tick and whoever asks for the beat.
    fn claim_initial_beat(&mut self, entity: Entity, modifier: &Modifier) -> bool {
        let Some(held) = self
            .modifiers
            .get_mut_untracked(entity)
            .and_then(|on_it| on_it.iter_mut().rfind(|held| held.is_as_admitted(modifier)))
        else {
            return true;
        };
        let flag = crate::game::ModifierFlags::INITIAL_BEAT_PAID;
        let paid = held.flags.has(flag);
        held.flags.set(flag, true);
        !paid
    }

    pub fn fire_periodic_beat(&mut self, entity: Entity, modifier: &Modifier) {
        let ModifierKind::Periodic {
            rhythm,
            amount,
            kind,
            is_heal,
            lethal,
            since,
            ..
        } = modifier.kind
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        let schedule = modifier.tick_schedule();
        debug_assert_eq!(
            matches!(rhythm, Rhythm::Pulses(_)),
            schedule == dotaoss_core::TickSchedule::OverPulses,
            "an effect counts its pulses or spaces its beats, as its row says"
        );
        let exact_total = super::hoodwink::pays_whole_total(modifier);
        let full = modifier.ticks_total.unwrap_or(elapsed).max(1);
        let budget = Modifier::damage_amount(amount, modifier.damage_fraction);
        let (amount, damage) = match rhythm {
            Rhythm::Pulses(count) => {
                let count = u32::from(count.get());
                let through =
                    |ticks: u32| u64::from(ticks.min(full)) * u64::from(count) / u64::from(full);
                let paid = |pulses: u64| i64::from(amount) * pulses as i64 / i64::from(count);
                let (before, after) = (through(elapsed.saturating_sub(1)), through(elapsed));
                (
                    (paid(after) - paid(before)) as i32,
                    budget.slice(before as i64, after as i64, i64::from(count)),
                )
            }
            Rhythm::Every(period) => {
                let tail = exact_total && elapsed >= full;
                let first_beat = u32::from(self.modifiers.extra(modifier).periodic_first_beat);
                let delay = if first_beat != 0 {
                    first_beat
                } else {
                    u32::from(schedule.phase().delay(period.ticks_ceil()))
                };
                if elapsed < delay || !(beats(elapsed - first_beat, period) || tail) {
                    return;
                }
                (amount, budget)
            }
        };
        if (if is_heal {
            amount <= 0
        } else {
            damage == Damage::ZERO
        }) || !self.alive(entity)
        {
            return;
        }
        if elapsed == 0 && !self.claim_initial_beat(entity, modifier) {
            return;
        }
        // What the row lets through is up to the blow, which immunity may still weaken or block.
        if modifier.is_held_off_by_its_row() && self.is_debuff_immune(entity) {
            return;
        }
        if self.pulse_zeus(entity, modifier, amount) {
            return;
        }
        match modifier.effect_id() {
            EffectId::SHADOW_WORD => {
                self.pulse_shadow_word(entity, modifier, elapsed);
                return;
            }
            dotaoss_proto::EffectId::LICH_FROST_SHIELD => {
                self.pulse_frost_shield(entity, modifier.source, amount);
                return;
            }
            dotaoss_proto::EffectId::ARCTIC_BURN_SLOW => {
                if let Rhythm::Every(period) = rhythm {
                    self.pulse_arctic_burn(entity, modifier.source, amount, period);
                }
                return;
            }
            dotaoss_proto::EffectId::LICH_ICE_SPIRE => {
                self.pulse_ice_spire(entity, modifier.source, amount);
                return;
            }
            dotaoss_proto::EffectId::DARK_SEER_ION_SHELL => {
                self.pulse_ion_shell(entity, modifier.source, amount);
                return;
            }
            _ => {}
        }
        let a_second = i64::from(Period::SECOND.get());
        let damage = match (modifier.effect_id(), rhythm) {
            (EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, Rhythm::Every(period)) => {
                let max_hp = self
                    .stats
                    .get(entity)
                    .map_or(Fixed::ZERO, |stats| stats.max_hp);
                Damage::fixed(max_hp)
                    .ratio(i64::from(amount) * i64::from(period.get()), 100 * a_second)
            }
            // This modifier carries a rate per second.
            (EffectId::GORGON_GRASP_ROOT, Rhythm::Every(period)) => {
                damage.ratio(i64::from(period.get()), a_second)
            }
            (_, Rhythm::Every(period)) if exact_total => {
                exact_total_beat(modifier, elapsed, period, damage)
            }
            _ => damage,
        };
        if is_heal {
            self.heal_periodic_beat(entity, modifier, amount);
        } else {
            let damage = damage.saturating_add(Damage::whole(
                self.croak_reverb_health_bonus(entity, modifier),
            ));
            let inflictor = if modifier.effect_id() == dotaoss_proto::EffectId::ARCANE_CURSE {
                Some(Inflictor::Ability(AbilityId::ARCANE_CURSE))
            } else {
                modifier.inflictor
            };
            let pierces = modifier.pierces_immunity()
                || match inflictor {
                    Some(Inflictor::Ability(ab)) => dotaoss_core::ability_def(ab)
                        .is_some_and(|d| d.pierces != dotaoss_core::Pierces::No),
                    _ => false,
                };
            if damage > Damage::ZERO
                && !self.is_spell_blocked(entity, pierces)
                && (lethal || self.above_last_point(entity))
            {
                let fallback = if modifier.source.is_some() {
                    dotaoss_core::Credit::Body
                } else {
                    dotaoss_core::Credit::World
                };
                let mut hit = crate::game::Hit::spell_damage(
                    modifier.source,
                    dotaoss_core::Credit::from_option(inflictor, fallback),
                    entity,
                    damage,
                    kind,
                );
                hit.spares = !lethal;
                if pierces {
                    hit = hit.with_pierces_immunity(true);
                }
                if dotaoss_core::effect_def(modifier.effect_id()).is_some_and(|d| d.no_cancel) {
                    hit = hit.with_no_cancel();
                }
                self.hits.push_back(hit);
            }
        }
    }

    fn heal_periodic_beat(&mut self, entity: Entity, modifier: &Modifier, amount: i32) {
        let healing = if modifier.effect_id() == dotaoss_proto::EffectId::ORACLE_PURIFYING_FLAMES {
            Fixed { raw: amount }
        } else {
            Modifier::damage_amount(amount, modifier.damage_fraction).health()
        };
        let healed = super::restoration::heal_from(
            modifier.source,
            entity,
            healing,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if let (Some(src), Some(inf)) = (modifier.source, modifier.inflictor)
            && healed > Fixed::ZERO
        {
            self.tell_healed((src, inf), entity, healed.to_int(), 0);
        }
    }

    /// Refreshes derived stats after a health-pool or temp-mana modifier fades so `max_hp` /
    /// `temp_mana` take effect immediately and a living unit's HP stays non-lethal (`>= 1` when
    /// it was `>= 1`, clamped to `<= max_hp`).
    fn faded_health_floor(&mut self, unit: Entity) {
        if !self.alive(unit) {
            return;
        }
        let hp_before = self.health.get(unit).map(|h| h.hp);
        self.ensure_stats(unit);
        if let (Some(was), Some(pool), Some(st)) =
            (hp_before, self.health.get_mut(unit), self.stats.get(unit))
            && was > Fixed::ZERO
            && st.max_hp > Fixed::ZERO
        {
            let floor = Fixed::ONE.min(was).min(st.max_hp);
            pool.hp = pool.hp.max(floor).min(st.max_hp);
        }
    }

    pub fn dispel(
        &mut self,
        on: Entity,
        polarity: crate::game::Dispel,
        power: crate::game::DispelPower,
    ) -> bool {
        self.dispel_count(on, polarity, power) != 0
    }

    /// As [`World::dispel`], answering how many records it removed.
    pub fn dispel_count(
        &mut self,
        on: Entity,
        polarity: crate::game::Dispel,
        power: crate::game::DispelPower,
    ) -> usize {
        let lifts = |m: &Modifier| {
            m.ticks_left != Some(0)
                && m.is_hostile() == matches!(polarity, crate::game::Dispel::Debuffs)
                && m.taken_by(power)
        };
        // A Plague takes along the debuffs still on its host, so it leaves before they do.
        let plagues = self.remove_modifiers_where(on, RemovalReason::Dispelled, |m| {
            super::venomancer::spreads_a_plague(m) && lifts(m)
        });
        plagues + self.remove_modifiers_where(on, RemovalReason::Dispelled, lifts)
    }

    pub fn is_debuff_immune(&self, entity: Entity) -> bool {
        self.modifiers
            .get(entity)
            .is_some_and(crate::game::has_debuff_immunity)
    }

    /// Effective allegiance of a modifier instance on `target`.
    #[must_use]
    pub fn modifier_allegiance(
        &self,
        _target: Entity,
        held: &Modifier,
    ) -> crate::game::ModifierAllegiance {
        held.allegiance()
    }

    /// Whether `held` acts as a hostile debuff on `target`.
    #[must_use]
    pub fn modifier_is_hostile(&self, target: Entity, held: &Modifier) -> bool {
        self.modifier_allegiance(target, held) == crate::game::ModifierAllegiance::Hostile
    }

    pub fn spell_target_allegiance(&self, source: Entity, target: Entity) -> ModifierAllegiance {
        if self.foes(source, target) {
            ModifierAllegiance::Hostile
        } else {
            ModifierAllegiance::Friendly
        }
    }

    /// Applies a modifier with explicit per-instance allegiance metadata.
    pub fn put_modifier_allegiant(
        &mut self,
        target: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
        allegiance: crate::game::ModifierAllegiance,
    ) {
        self.put_modifier(target, modifier.into().with_allegiance(allegiance));
    }

    /// Active modifiers on `entity` not currently suppressed by its Debuff Immunity.
    pub fn working_modifiers(&self, entity: Entity) -> impl Iterator<Item = &Modifier> {
        let immune = self.is_debuff_immune(entity);
        self.modifiers
            .get(entity)
            .into_iter()
            .flat_map(move |on_it| on_it.working(immune))
    }

    /// Reusable forced-attack taunt: cancels ongoing casts/channels, clears pending casts,
    /// applies `ModifierKind::Taunted`, and locks attack target onto `taunter`.
    pub fn apply_taunt(
        &mut self,
        taunter: Entity,
        victim: Entity,
        inflictor: Inflictor,
        effect: dotaoss_proto::EffectId,
        duration_ticks: u32,
    ) {
        debug_assert!(dotaoss_core::control::is_taunt_effect(effect));
        if !self.alive(victim) || self.stats.get(victim).is_some_and(|s| s.invulnerable) {
            return;
        }
        self.cancel_action(victim);
        self.order_cast_off(victim);
        self.put_modifier(
            victim,
            Modifier::new(
                ModifierKind::Taunted { effect },
                Some(taunter),
                Some(inflictor),
                Some(duration_ticks),
            ),
        );
        self.set_target(victim, taunter);
    }

    /// Whether an entity wears an active modifier of exactly this kind and stat delta.
    pub fn wears(&self, entity: Entity, kind: impl Into<dotaoss_core::DeltaModifier>) -> bool {
        let dm = kind.into();
        self.modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|held| held.kind == dm.kind && self.modifiers.delta(held) == dm.delta)
        })
    }

    /// Puts a modifier on and settles the recipient for consumers in the current phase.
    pub fn put_stat_modifier(
        &mut self,
        target: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
    ) {
        self.put_modifier(target, modifier);
        self.ensure_stats(target);
    }

    /// [`put_stat_modifier`](Self::put_stat_modifier) for an aura that puts the
    /// same modifier on every tick a unit stays in range.
    pub fn renew_or_put_stat_modifier(
        &mut self,
        target: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
    ) {
        let modifier = modifier.into();
        let ctx = ApplyCtx {
            target,
            resistance: SrRule::Apply,
            immunity: BkbRule::Dormant,
        };
        if !self.renew_modifier_input(ctx, &modifier) {
            self.put_stat_modifier(target, modifier);
        }
    }

    fn resolve_admission(&self, ctx: ApplyCtx, modifier: &mut Modifier) -> bool {
        let on = ctx.target;
        if modifier.explicit_allegiance().is_none() && modifier.dynamic_allegiance() {
            let hostile = modifier.source.is_some_and(|source| self.foes(source, on));
            *modifier = modifier.with_allegiance(if hostile {
                ModifierAllegiance::Hostile
            } else {
                ModifierAllegiance::Friendly
            });
        }
        match ctx.immunity {
            BkbRule::Respect
                if crate::game::modifier_suppressed_by_immunity(
                    modifier,
                    self.is_debuff_immune(on),
                ) =>
            {
                return false;
            }
            BkbRule::Pierce => modifier.set_pierces_immunity(true),
            BkbRule::Respect | BkbRule::Dormant => {}
        }
        if (dotaoss_core::effect_def(modifier.effect_id()).is_some_and(|def| {
            def.caster_vision > 0
                || def.true_sight_target
                || def.audience == dotaoss_core::EffectAudience::CasterSide
        }) || checked_item_modifier(modifier.kind).is_some_and(|def| def.reveals_invis))
            && let Some(team) = modifier.source.and_then(|source| {
                self.team
                    .get(source)
                    .copied()
                    .or_else(|| self.entities.death_attribution(source)?.team)
            })
        {
            modifier.flags.set_caster_team(team);
        }
        if let Some(Inflictor::Ability(ability)) = modifier.inflictor {
            let origin = self.cast_origin_for(modifier.source, Some(ability));
            let scale =
                |ticks: u32| origin.scale(i64::from(ticks)).max(i64::from(ticks > 0)) as u32;
            modifier.ticks_left =
                crate::game::OptTicks::from_option(modifier.ticks_left.map(scale));
            modifier.ticks_total =
                crate::game::OptTicks::from_option(modifier.ticks_total.map(scale));
        }
        if matches!(ctx.resistance, SrRule::Apply) {
            self.adjust_modifier_duration(on, modifier);
        }
        true
    }

    fn effective_hostile_modifier(&self, on: Entity, held: &Modifier) -> bool {
        held.is_hostile()
            && !disabled_in(&self.modifiers, held)
            && !crate::game::modifier_suppressed_by_immunity(held, self.is_debuff_immune(on))
    }

    fn note_effective_modifier_hostility(&mut self, on: Entity, held: &Modifier) {
        if self.effective_hostile_modifier(on, held) {
            self.note_hurt_by(held.source, on);
        }
    }

    /// Renews a modifier the target already holds as a fresh
    /// [`apply_modifier`](Self::apply_modifier) of `input` would leave it,
    /// without storing it again: an aura's modifier unchanged but for its
    /// timer. A timer is no stat input, so the target is not re-derived every
    /// tick it stays in range. False when there is nothing to renew, and the
    /// caller applies `input` as usual.
    pub fn renew_modifier_input(
        &mut self,
        ctx: ApplyCtx,
        input: &crate::game::ModifierWithExtra,
    ) -> bool {
        let mut fresh = input.modifier;
        let on = ctx.target;
        if !self.resolve_admission(ctx, &mut fresh) {
            return false;
        }
        let Some(held) = self.modifiers.renewable(on, &fresh, input) else {
            return false;
        };
        held.ticks_left = fresh.ticks_left;
        held.ticks_total = fresh.ticks_left;
        let held = *held;
        self.note_effective_modifier_hostility(on, &held);
        true
    }

    pub fn apply_modifier(
        &mut self,
        ctx: ApplyCtx,
        input: impl Into<crate::game::ModifierWithExtra>,
    ) {
        self.mark_changed();
        let mut input = input.into();
        let mut modifier = input.modifier;
        let on = ctx.target;
        if self.modifiers.get(on).is_none()
            || (matches!(modifier.kind, ModifierKind::ItemBuff { .. })
                && checked_item_modifier(modifier.kind).is_none())
        {
            return;
        }
        if !self.resolve_admission(ctx, &mut modifier) {
            return;
        }
        input.modifier = modifier;
        self.store_modifier(on, input);
        self.on_control_applied(on, &modifier);
    }

    fn on_control_applied(&mut self, target: Entity, modifier: &Modifier) {
        if let Some(caster) = modifier.source
            && modifier.is_hostile()
            && modifier.ticks_left != Some(0)
            && modifier.kind.controls(dotaoss_core::Control::Stun)
            && !modifier
                .flags
                .has(crate::game::ModifierFlags::SECONDARY_CONTROL)
            && !crate::game::modifier_suppressed_by_immunity(
                modifier,
                self.is_debuff_immune(target),
            )
            && !self.disabled(modifier)
        {
            self.on_spirit_breaker_stun(caster, target);
        }
    }

    /// Stores an admitted modifier after its timer and immunity rules have
    /// been resolved, and credits effective harmful participation.
    fn store_modifier(&mut self, on: Entity, mut input: crate::game::ModifierWithExtra) {
        let modifier = input.modifier;
        input.extra.origin = self.running_cast_origin(modifier.source);
        if let Some(steal) =
            checked_item_modifier(modifier.kind).and_then(|template| template.movement_steal)
        {
            input.extra.cached_radius = Some(
                self.item_reach(modifier.source.unwrap_or(on), steal.radius)
                    .to_int(),
            );
        }
        self.note_effective_modifier_hostility(on, &modifier);
        let mut changes = super::restoration::Changes::of(self.modifiers.get(on));
        changes.note(modifier.kind);
        let mut replaced = std::mem::take(&mut self.replaced_modifiers_scratch);
        replaced.clear();
        let displaced = self.modifiers.put_with_replaced(on, input, &mut replaced);
        // An impact pays a beat where the clock begins with it. One that goes on by the clock of
        // what it replaced is paid for by the tick, or it would beat twice on the ticks they share.
        let begins = modifier
            .beats_from()
            .is_some_and(|since| since >= self.tick);
        let immediate =
            if begins && modifier.tick_schedule().phase() == dotaoss_core::TickPhase::Immediate {
                self.modifiers.get(on).and_then(|held| {
                    held.active()
                        .find(|held| held.is_as_admitted(&modifier))
                        .copied()
                })
            } else {
                None
            };
        for mut old in replaced.drain(..).chain(displaced) {
            self.deduct_temp_mana(on, &old);
            self.remove_glaives_partner(on, &old);
            if let ModifierKind::Barrier {
                effect: dotaoss_proto::EffectId::REACTIVE_ARMOR_BOMB,
                remaining,
                ..
            } = old.kind
            {
                self.finish_reactive_bomb(
                    on,
                    Modifier::damage_amount(remaining, old.damage_fraction),
                    RemovalReason::Replaced,
                );
            }
            self.modifiers.release(&mut old);
        }
        if replaced.capacity() > self.replaced_modifiers_scratch.capacity() {
            self.replaced_modifiers_scratch = replaced;
        }
        self.refresh_restoration(on, changes);
        if let Some(held) = immediate {
            match held.kind {
                ModifierKind::Periodic { .. } => self.fire_periodic_beat(on, &held),
                ModifierKind::SoulDamage { .. } => self.tick_soul_damage(on, held),
                ModifierKind::BattleHunger { .. } => self.tick_battle_hunger(on, &held),
                _ => unreachable!("only what beats can take this admission beat"),
            }
        }
    }

    pub fn take_modifier(&mut self, on: Entity, like: ModifierKind, source: Option<Entity>) {
        let effect = like.effect_id();
        self.remove_modifiers_where(on, RemovalReason::Removed, |held| {
            held.kind.same_kind(like) && held.effect_id() == effect && held.source == source
        });
    }

    /// Shorthand for applying an ability-sourced modifier to `on`.
    pub fn apply_ability_mod(
        &mut self,
        on: Entity,
        kind: impl crate::game::AbilityModifier,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) {
        self.put_modifier(on, kind.input(source, ability, ticks));
    }

    /// Lays an ability's modifier on `on` for `ticks`.
    pub fn lay_mod(
        &mut self,
        on: Entity,
        kind: impl crate::game::AbilityModifier,
        source: Entity,
        ability: AbilityId,
        ticks: u32,
    ) {
        self.apply_ability_mod(on, kind, Some(source), ability, Some(ticks));
    }

    /// [`World::lay_mod`], settling its recipient in the current phase.
    pub fn lay_stat_mod(
        &mut self,
        on: Entity,
        kind: impl crate::game::AbilityModifier,
        source: Entity,
        ability: AbilityId,
        ticks: u32,
    ) {
        self.lay_mod(on, kind, source, ability, ticks);
        self.ensure_stats(on);
    }

    /// Applies an ability modifier and settles its recipient in the current phase.
    pub fn apply_ability_stat_mod(
        &mut self,
        target: Entity,
        kind: impl crate::game::AbilityModifier,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) {
        self.apply_ability_mod(target, kind, source, ability, ticks);
        self.ensure_stats(target);
    }

    /// [`World::remove_effect`], settling its recipient in the current phase.
    pub fn remove_stat_effect(&mut self, unit: Entity, reason: RemovalReason, effect: EffectId) {
        self.remove_effect(unit, reason, effect);
        self.ensure_stats(unit);
    }

    /// Removes matching modifiers and settles their recipient in the current phase.
    pub fn remove_stat_modifiers_where(
        &mut self,
        target: Entity,
        reason: RemovalReason,
        predicate: impl FnMut(&Modifier) -> bool,
    ) {
        self.remove_modifiers_where(target, reason, predicate);
        self.ensure_stats(target);
    }

    /// Increments (or creates) a [`ModifierKind::Stacks`] modifier on `unit` for `effect`,
    /// clamping `stacks` to `max_stacks`, refreshing its duration to `duration_ticks`, and
    /// refreshing `unit`'s derived stats. Returns the new stack count.
    #[allow(clippy::too_many_arguments)]
    pub fn add_modifier_stacks(
        &mut self,
        unit: Entity,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        effect: dotaoss_proto::EffectId,
        dispel: dotaoss_core::Dispel,
        add: u16,
        max_stacks: u16,
        per_stack: dotaoss_core::StatDelta,
        duration_ticks: Option<u32>,
    ) -> u16 {
        let row = dotaoss_core::effect_def(effect).map(dotaoss_core::EffectDef::row);
        let cap = match row.map(|r| r.count) {
            Some(dotaoss_core::Count::Stacks { most }) => max_stacks.min(most).max(1),
            _ => max_stacks.max(1),
        };
        let per_source = row.is_some_and(|r| r.stack == dotaoss_core::StackPolicy::PerSource);
        let existing = self
            .modifiers
            .get(unit)
            .and_then(|on_it| {
                on_it.active().find_map(|held| match held.kind {
                    ModifierKind::Stacks {
                        effect: held_effect,
                        stacks,
                        ..
                    } if held_effect == effect && (!per_source || held.source == source) => {
                        Some(stacks)
                    }
                    _ => None,
                })
            })
            .unwrap_or(0);
        let new_stacks = existing.saturating_add(add).min(cap);
        let dm = ModifierKind::stacks_mod(effect, dispel, new_stacks, cap, per_stack);
        self.put_stat_modifier(
            unit,
            Modifier::from_delta(dm, source, inflictor, duration_ticks),
        );
        new_stacks
    }

    /// Whether effects on this body prevent direct targeting.
    pub fn is_untargetable(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|modifiers| {
            modifiers.active().any(|held| {
                held.kind
                    .held_states()
                    .contains(dotaoss_core::State::UNTARGETABLE)
                    && !self.disabled(held)
            })
        })
    }

    /// Whether `unit` is currently banished out of the world (`Swallowed`, `StormboltHide`,
    /// `VoodooSwitcheroo`, `DeathSeekerHide`, `MantaPhase`, `TricksOfTheTradePhase`).
    pub fn is_out_of_world(&self, unit: Entity) -> bool {
        self.stats.get(unit).is_some_and(|s| s.out_of_world)
    }

    /// Whether `unit` is currently lifted in a Cyclone (Eul's Scepter or Wind Waker).
    pub fn is_cycloned(&self, unit: Entity) -> bool {
        self.stats.get(unit).is_some_and(|s| s.cyclone)
    }

    /// Applies a basic enemy dispel (`Dispel::Buffs`, `DispelPower::Basic`) to `target`
    /// unless dead or non-cyclone-invulnerable, refreshing stats immediately.
    /// Allows enemy basic dispels to land on Cycloned targets (Dota 7.42).
    pub fn dispel_enemy(&mut self, target: Entity) -> bool {
        if self.is_spell_blocked_ext(target, true, true) {
            return false;
        }
        self.dispel(
            target,
            crate::game::Dispel::Buffs,
            crate::game::DispelPower::Basic,
        );
        self.ensure_stats(target);
        true
    }

    /// Whether `unit` cannot be targeted/struck by a spell (dead, invulnerable, or a
    /// spell-immune courier when `!pierces_immunity`). Under Dota 7.33+ Debuff Immunity,
    /// heroes and creeps are still struck; non-piercing debuffs are suppressed dormantly
    /// and non-piercing Pure damage is blocked in `hitting`.
    pub fn is_spell_blocked(&self, unit: Entity, pierces_immunity: bool) -> bool {
        self.is_spell_blocked_ext(unit, pierces_immunity, false)
    }

    /// Like [`Self::is_spell_blocked`], except `dispels_cyclone` permits enemy dispels
    /// (e.g. Nullifier / basic dispel) to target and dispel a Cycloned enemy (Dota 7.42).
    pub fn is_spell_blocked_ext(
        &self,
        unit: Entity,
        pierces_immunity: bool,
        dispels_cyclone: bool,
    ) -> bool {
        !self.alive(unit)
            || self.stats.get(unit).is_none_or(|s| {
                let invuln = s.invulnerable && !(dispels_cyclone && s.cyclone && !s.out_of_world);
                s.out_of_world
                    || invuln
                    || (!pierces_immunity
                        && s.spell_immune
                        && self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Courier))
            })
    }

    /// Queues a plain ability spell hit on `target`.
    pub fn push_spell_hit(
        &mut self,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: i32,
        kind: DamageKind,
    ) {
        self.push_hit(
            source,
            target,
            amount,
            kind,
            Some(Inflictor::Ability(ability)),
        );
    }

    /// [`World::push_spell_hit`] of Magical damage.
    pub fn magic_hit(&mut self, source: Entity, ability: AbilityId, target: Entity, amount: i32) {
        self.push_spell_hit(Some(source), ability, target, amount, DamageKind::Magical);
    }

    /// [`World::push_spell_hit`] for a spell that lands after its cast, of what `origin` the cast
    /// was.
    #[allow(clippy::too_many_arguments)]
    pub fn push_late_spell_hit(
        &mut self,
        origin: CastOrigin,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: impl Into<Damage>,
        kind: DamageKind,
    ) {
        self.hits.push_back(
            crate::game::Hit::spell_damage(
                source,
                dotaoss_core::Credit::Ability(ability),
                target,
                amount,
                kind,
            )
            .with_origin(origin),
        );
    }

    /// Queues a plain ability hit while retaining fractional spell damage.
    pub fn push_spell_damage(
        &mut self,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: Damage,
        kind: DamageKind,
    ) {
        self.push_damage(
            source,
            target,
            amount,
            kind,
            Some(Inflictor::Ability(ability)),
        );
    }

    /// Queues a spell hit attributed to an item on `target` (no-op when `amount <= 0`).
    pub fn push_item_spell_hit(
        &mut self,
        source: Entity,
        item: ItemId,
        target: Entity,
        amount: i32,
        kind: DamageKind,
    ) {
        if amount <= 0 {
            return;
        }
        self.push_hit(
            Some(source),
            target,
            amount,
            kind,
            Some(Inflictor::Item(item)),
        );
    }

    /// Deals one periodic spell-damage beat on `target` if `amount > 0` and `target` is not
    /// spell-blocked.
    #[allow(clippy::too_many_arguments)]
    pub fn deal_periodic_spell_damage(
        &mut self,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        target: Entity,
        amount: i32,
        kind: DamageKind,
        pierces_immunity: bool,
    ) {
        if amount <= 0 || self.is_spell_blocked(target, pierces_immunity) {
            return;
        }
        let fallback = if source.is_some() {
            dotaoss_core::Credit::Body
        } else {
            dotaoss_core::Credit::World
        };
        let hit = crate::game::Hit::spell_damage(
            source,
            dotaoss_core::Credit::from_option(inflictor, fallback),
            target,
            amount,
            kind,
        );
        self.hits.push_back(if pierces_immunity {
            hit.with_pierces_immunity(true)
        } else {
            hit
        });
    }

    /// Queues a Debuff-Immunity-piercing ability spell hit on `target` (e.g. Meat Hook,
    /// Counter Helix, Culling Blade, Sonic Wave).
    pub fn push_piercing_spell_hit(
        &mut self,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: i32,
        kind: DamageKind,
    ) {
        self.hits.push_back(
            crate::game::Hit::spell_damage(
                source,
                dotaoss_core::Credit::Ability(ability),
                target,
                amount,
                kind,
            )
            .with_pierces_immunity(true),
        );
    }

    /// Triggers Linken's / Spell Block on `target` against `source_team`; returns `true` if absorbed.
    pub fn try_spell_block(&mut self, target: Entity, source_team: Team) -> bool {
        if let Some(act) = super::spell_block::absorb(
            target,
            source_team,
            &mut self.abilities,
            &self.stats,
            &self.modifiers,
            &self.team,
            self.wtf,
        ) {
            self.tell_ability_triggered(act.unit, act.ability);
            true
        } else {
            self.absorb_linkens(target, source_team)
        }
    }

    /// Applies a Hex debuff (reusable for Lion Hex, Scythe of Vyse, Shadow Shaman).
    /// Instantly destroys non-immune basic illusions and cancels active casts/channels when not immune.
    pub fn apply_hex(
        &mut self,
        caster: Entity,
        victim: Entity,
        inflictor: Inflictor,
        effect: dotaoss_proto::EffectId,
        movespeed: i32,
        duration_ticks: u32,
    ) {
        self.apply_hex_kind(
            caster,
            victim,
            inflictor,
            ModifierKind::Hexed {
                movespeed,
                effect,
                breaks: false,
            },
            duration_ticks,
        );
    }

    pub fn apply_hex_kind(
        &mut self,
        caster: Entity,
        victim: Entity,
        inflictor: Inflictor,
        kind: ModifierKind,
        duration_ticks: u32,
    ) {
        if self.is_spell_blocked(victim, false) {
            return;
        }
        let immune = self.blocks_instant_effect(victim, false);
        if !immune && self.destroy_illusion_on_spell(caster, victim, inflictor) {
            return;
        }
        if !immune {
            self.cancel_action(victim);
            self.order_cast_off(victim);
        }
        self.put_stat_modifier(
            victim,
            Modifier::new(kind, Some(caster), Some(inflictor), Some(duration_ticks)),
        );
    }

    /// Queues instant destruction of a basic illusion through the normal hit/death pipeline.
    pub fn destroy_illusion_on_spell(
        &mut self,
        caster: Entity,
        illusion: Entity,
        inflictor: Inflictor,
    ) -> bool {
        if !self.wears_illusion(illusion) || self.illusion.get(illusion).is_some_and(|i| i.strong) {
            return false;
        }
        let amt = self
            .health
            .get(illusion)
            .map_or(10_000, |h| h.hp.to_int().max(1).saturating_add(1000));
        let hit = crate::game::Hit::spell_damage(
            Some(caster),
            dotaoss_core::Credit::from_inflictor(inflictor),
            illusion,
            amt,
            DamageKind::Pure,
        )
        .unamplified();
        self.hits.push_back(hit.with_removal(true));
        true
    }

    /// Spends up to `amount` of a unit's own mana and answers what it paid: never more than the
    /// pool holds. Temporary mana goes first, so what was paid comes off any Soul Ring grant
    /// and the grant's lapse takes back only what is left of it. Every voluntary cost and
    /// upkeep pays through here; a hostile drain does not ([`World::drain_mana`]).
    pub fn spend_mana(&mut self, entity: Entity, amount: Fixed) -> Fixed {
        let Some(pool) = self.mana.get_mut(entity) else {
            return Fixed::ZERO;
        };
        let paid = amount.min(pool.mana).max(Fixed::ZERO);
        pool.mana -= paid;
        self.spend_temp_mana(entity, paid);
        paid
    }

    /// Takes `spent` off a unit's temporary mana grants, whole units at a time: a fraction of
    /// one waits for the next payment, so a fractional upkeep paid every tick consumes the
    /// grant at its true rate.
    fn spend_temp_mana(&mut self, entity: Entity, spent: Fixed) {
        if spent <= Fixed::ZERO {
            return;
        }
        let fractions = &mut self.temp_mana.temp_mana_fractions;
        let at = fractions.binary_search_by_key(&entity, |&(unit, _)| unit);
        let total = spent + at.map_or(Fixed::ZERO, |index| fractions[index].1);
        let whole = total.to_int();
        let rest = total - Fixed::from_int(whole);
        let granted = self.consume_temp_mana(entity, whole);
        let fractions = &mut self.temp_mana.temp_mana_fractions;
        match at {
            Ok(index) if granted && rest > Fixed::ZERO => fractions[index].1 = rest,
            Ok(index) => {
                fractions.remove(index);
            }
            Err(index) if granted && rest > Fixed::ZERO => fractions.insert(index, (entity, rest)),
            Err(_) => {}
        }
    }

    /// Counts `spent` whole units of mana against every active grant of temporary mana (Soul
    /// Ring): each keeps its own account of what was spent while it held. Answers whether any of
    /// a grant is left. A unit with no grant is left untouched, its modifiers not marked changed.
    pub fn consume_temp_mana(&mut self, entity: Entity, spent: i32) -> bool {
        let granting = |held: &Modifier| {
            held.ticks_left != Some(0)
                && matches!(held.kind, ModifierKind::ItemBuff { amount, .. } if amount > 0)
                && grants_temp_mana(held)
        };
        let granted = self
            .modifiers
            .get(entity)
            .is_some_and(|on_it| on_it.iter().any(granting));
        if !granted || spent <= 0 {
            return granted;
        }
        let Some(on_it) = self.modifiers.get_mut(entity) else {
            return false;
        };
        let mut left = false;
        for held in on_it.iter_mut().filter(|held| granting(held)) {
            if let ModifierKind::ItemBuff { ref mut amount, .. } = held.kind {
                *amount -= spent.clamp(0, *amount);
                left |= *amount > 0;
            }
        }
        left
    }

    /// New item callbacks due at natural expiry run before their records are removed.
    pub fn tick_expiring_item_intervals(&mut self, entity: Entity) {
        let mut held = std::mem::take(&mut self.modifier_scratch);
        held.clear();
        if let Some(on_it) = self.modifiers.get(entity) {
            held.extend(
                on_it
                    .active()
                    .filter(|modifier| {
                        modifier.ticks_left == Some(1)
                            && matches!(modifier.kind, ModifierKind::ItemBuff { .. })
                    })
                    .map(|modifier| (*modifier, self.modifiers.cached_radius(modifier))),
            );
        }
        for (modifier, radius) in held.drain(..) {
            self.tick_item_interval(entity, modifier, radius);
        }
        self.modifier_scratch = held;
    }

    fn tick_item_interval(&mut self, entity: Entity, modifier: Modifier, radius: Option<i32>) {
        let ModifierKind::ItemBuff {
            item,
            index,
            amount,
            since,
        } = modifier.kind
        else {
            return;
        };
        let Some(template) = checked_item_modifier(modifier.kind) else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        if elapsed == 0 {
            return;
        }
        if let Some(period) = template.collection_period
            && beats(elapsed, period_of(period))
            && amount > 0
        {
            if let Some(on_it) = self.modifiers.get_mut(entity) {
                for held in on_it.iter_mut() {
                    if let ModifierKind::ItemBuff {
                        item: held_item,
                        index: held_index,
                        amount,
                        ..
                    } = &mut held.kind
                        && *held_item == item
                        && *held_index == index
                    {
                        *amount = 0;
                    }
                }
            }
            self.collect_restoration(entity, item, amount);
        }
        if let Some(steal) = template.movement_steal
            && beats(elapsed, period_of(steal.period))
            && let Some(radius) = radius
        {
            self.steal_movement(entity, item, steal, radius);
        }
        if template.continuous_dispel
            && beats(elapsed, period_of(6_u32))
            && !self.blocks_instant_effect(entity, template.pierces_immunity)
        {
            self.dispel(
                entity,
                crate::game::Dispel::Buffs,
                crate::game::DispelPower::Basic,
            );
            self.ensure_stats(entity);
        }
        if modifier.ticks_left == Some(1) && template.damage_burn_end_pct > 0 && amount > 0 {
            self.tick_item_burn_end(entity, item, index, amount, modifier, template);
        }
        if let Some(pulse) = template.pulse
            && beats(elapsed, period_of(pulse.period))
        {
            self.tick_item_pulse(entity, amount, modifier, pulse);
        }
    }

    fn tick_item_burn_end(
        &mut self,
        entity: Entity,
        item: dotaoss_proto::ItemId,
        index: u8,
        amount: i32,
        modifier: crate::game::Modifier,
        template: dotaoss_core::ItemModifier,
    ) {
        if let Some(on_it) = self.modifiers.get_mut(entity) {
            for held in on_it.iter_mut() {
                if let ModifierKind::ItemBuff {
                    item: held_item,
                    index: held_index,
                    amount: ref mut stored,
                    ..
                } = held.kind
                    && held_item == item
                    && held_index == index
                {
                    *stored = 0;
                    held.damage_fraction = 0;
                }
            }
        }
        if self.alive(entity) && !self.is_spell_blocked(entity, template.pierces_immunity) {
            let burst = Modifier::damage_amount(amount, modifier.damage_fraction)
                .percent(template.damage_burn_end_pct)
                .health();
            if burst > Fixed::ZERO {
                self.hits.push_back(crate::game::Hit::spell_damage(
                    modifier.source,
                    dotaoss_core::Credit::Item(item),
                    entity,
                    burst,
                    DamageKind::Magical,
                ));
            }
        }
    }

    fn tick_item_pulse(
        &mut self,
        entity: Entity,
        amount: i32,
        modifier: crate::game::Modifier,
        pulse: dotaoss_core::DamagePulse,
    ) {
        let immune = self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.spell_immune);
        if pulse.kind == DamageKind::Magical || super::support::item_works(modifier.kind, immune) {
            let damage =
                i64::from(amount) * i64::from(pulse.period) / i64::from(rules::TICKS_PER_SECOND);
            self.push_hit(
                modifier.source,
                entity,
                damage as i32,
                pulse.kind,
                modifier.inflictor,
            );
        }
    }

    /// Deals a spike knock-up's delayed landing damage once its air time completes.
    fn land_spike_stun_damage(
        &mut self,
        victim: Entity,
        source: Option<Entity>,
        effect: EffectId,
        ability: AbilityId,
        damage: i32,
        land_at: u32,
    ) {
        if let Some(on_it) = self.modifiers.get_mut(victim) {
            for held in on_it.iter_mut() {
                if let ModifierKind::SpikeStun {
                    effect: e,
                    damage: ref mut pending,
                    land_at: l,
                } = held.kind
                    && e == effect
                    && held.source == source
                    && l == land_at
                    && *pending > 0
                {
                    *pending = 0;
                    break;
                }
            }
        }
        if !self.is_spell_blocked(victim, false) {
            self.push_spell_hit(source, ability, victim, damage, DamageKind::Magical);
        }
    }

    /// Does every modifier's work for the tick: what burns takes health on
    /// the beat, a Blood Grenade's debuff on every whole second of its own,
    /// and the rot puts its burn and slow on everything standing in it.
    /// Their time runs down in [`World::tick_gear`].
    ///
    /// A burn that is not lethal stops one short of the last point.
    pub fn tick_modifiers(&mut self) {
        let on_beat = beats(self.tick, period_of(rules::BURN_PERIOD_TICKS));
        let entities = self.take_entity_snapshot();
        // One buffer for every entity this tick: `active()` borrows the
        // modifier table while the effects below edit other tables.
        let mut held = std::mem::take(&mut self.modifier_scratch);
        held.clear();
        for entity in entities.iter().copied() {
            let Some(on_it) = self.modifiers.get(entity) else {
                continue;
            };
            held.extend(
                on_it
                    .active()
                    .filter(|m| m.kind.needs_tick())
                    .map(|modifier| (*modifier, self.modifiers.cached_radius(modifier))),
            );
            for (modifier, radius) in held.drain(..) {
                let origin = self.modifiers.extra(&modifier).origin;
                let queued = self.hits.len();
                match modifier.kind {
                    ModifierKind::ItemBuff { .. } => {
                        self.tick_item_interval(entity, modifier, radius)
                    }
                    ModifierKind::StatMod {
                        effect: EffectId::BANE_NIGHTMARE,
                        ..
                    } => self.tick_nightmare(entity, &modifier),
                    ModifierKind::MeteorBurn { .. } => self.tick_meteor_burn(entity, modifier),
                    ModifierKind::StatMod {
                        effect: EffectId::SONG_OF_THE_SIREN_AURA,
                        ..
                    } => {
                        self.tick_song(entity, &modifier, radius.unwrap_or(0).max(0) as usize);
                    }
                    ModifierKind::StarforgeFrostfireBurn { .. } => {
                        self.tick_starforge_frostfire_burn(entity, modifier)
                    }
                    ModifierKind::EarthSpikeStun { damage, land_at }
                        if damage > 0
                            && (self.tick >= land_at || modifier.ticks_left == Some(1)) =>
                    {
                        self.land_earth_spike_damage(entity, modifier.source, damage, land_at);
                    }
                    ModifierKind::SpikeStun {
                        effect,
                        damage,
                        land_at,
                    } if damage > 0
                        && (self.tick >= land_at || modifier.ticks_left == Some(1))
                        && let Some(dotaoss_proto::Inflictor::Ability(ability)) =
                            modifier.inflictor =>
                    {
                        self.land_spike_stun_damage(
                            entity,
                            modifier.source,
                            effect,
                            ability,
                            damage,
                            land_at,
                        );
                    }
                    ModifierKind::RavageStun { damage, land_at }
                        if damage > 0
                            && (self.tick >= land_at || modifier.ticks_left == Some(1)) =>
                    {
                        self.land_ravage_damage(entity, modifier.source, damage, land_at);
                    }
                    ModifierKind::FingerOfDeathDelay {
                        damage,
                        splash_radius,
                        grace_ticks,
                    } if modifier.ticks_left == Some(1) => {
                        self.resolve_finger_of_death(
                            entity,
                            modifier.source,
                            damage,
                            splash_radius,
                            grace_ticks,
                        );
                    }
                    ModifierKind::ShadowStrike { .. } => {
                        self.tick_shadow_strike(entity, modifier);
                    }
                    ModifierKind::BattleHunger { since, .. } if since != self.tick => {
                        self.tick_battle_hunger(entity, &modifier);
                    }
                    ModifierKind::VoodooRestorationAura { level, since } => {
                        self.tick_voodoo_restoration(entity, level, since);
                    }
                    ModifierKind::VoodooRestorationHeal {
                        heal_per_sec,
                        bonus_pct,
                        since,
                    } => {
                        self.tick_voodoo_restoration_heal(
                            entity,
                            modifier.source,
                            heal_per_sec,
                            bonus_pct,
                            since,
                        );
                    }
                    ModifierKind::Maledict { .. } => {
                        self.tick_maledict(entity, modifier);
                    }
                    ModifierKind::RocketBarrage { since, damage, .. } => {
                        self.tick_rocket_barrage(entity, since, damage);
                    }
                    ModifierKind::Taunted { .. } => {
                        let valid = modifier.source.is_some_and(|taunter| {
                            self.alive(taunter)
                                && !self.is_out_of_world(taunter)
                                && !self.stats.get(taunter).is_some_and(|s| s.invulnerable)
                        });
                        if !valid {
                            self.remove_modifiers_where(entity, RemovalReason::Expired, |held| {
                                matches!(held.kind, ModifierKind::Taunted { .. })
                                    && held.source == modifier.source
                            });
                        }
                    }
                    ModifierKind::SonicWaveDamage {
                        total_damage,
                        tick_rate_ticks,
                        total_beats,
                        beats_done,
                        since,
                    } => {
                        let elapsed = self.tick.saturating_sub(since);
                        let rate = u32::from(tick_rate_ticks.max(1));
                        let nominal_dur = u32::from(total_beats) * rate;
                        let actual_dur = modifier.ticks_total.unwrap_or(nominal_dur).max(1);
                        let target_beats = if modifier.ticks_left == Some(1) {
                            if actual_dur > nominal_dur {
                                ((elapsed.saturating_sub(1) / rate) as u16).max(total_beats)
                            } else {
                                total_beats
                            }
                        } else if actual_dur >= nominal_dur {
                            (elapsed / rate) as u16
                        } else {
                            ((elapsed * u32::from(total_beats) / actual_dur) as u16)
                                .min(total_beats)
                        };
                        if target_beats > beats_done && self.alive(entity) {
                            let mut beat = beats_done;
                            while beat < target_beats {
                                let dmg = dotaoss_core::sonic_wave_tick_damage(
                                    total_damage,
                                    u32::from(beat),
                                    u32::from(total_beats),
                                );
                                self.push_sonic_wave_tick(modifier.source, entity, dmg);
                                beat += 1;
                            }
                            if let Some(on_it) = self.modifiers.get_mut(entity) {
                                for held_mod in on_it.iter_mut() {
                                    if held_mod.kind == modifier.kind
                                        && held_mod.source == modifier.source
                                        && held_mod.ticks_left == modifier.ticks_left
                                        && let ModifierKind::SonicWaveDamage {
                                            beats_done: ref mut done,
                                            ..
                                        } = held_mod.kind
                                    {
                                        *done = target_beats;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    ModifierKind::SonicWaveKnockback {
                        dir_x_milli,
                        dir_y_milli,
                        distance,
                        total_ticks,
                        step_done,
                    } => {
                        let actual_total = modifier
                            .ticks_total
                            .map_or(total_ticks, |t| (t.min(u32::from(u16::MAX)) as u16).max(1));
                        let target_step = if modifier.ticks_left == Some(1) {
                            actual_total
                        } else {
                            (step_done + 1).min(actual_total)
                        };
                        if step_done < target_step {
                            let mut s = step_done;
                            while s < target_step {
                                self.step_sonic_wave_knockback(
                                    entity,
                                    dir_x_milli,
                                    dir_y_milli,
                                    distance,
                                    actual_total,
                                    s,
                                );
                                s += 1;
                            }
                            if let Some(on_it) = self.modifiers.get_mut(entity) {
                                for held_mod in on_it.iter_mut() {
                                    if held_mod.kind == modifier.kind
                                        && held_mod.source == modifier.source
                                        && held_mod.ticks_left == modifier.ticks_left
                                        && let ModifierKind::SonicWaveKnockback {
                                            step_done: ref mut done,
                                            ..
                                        } = held_mod.kind
                                    {
                                        *done = target_step;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    ModifierKind::Burning {
                        amount,
                        kind,
                        lethal,
                    } => {
                        if !on_beat || amount <= 0 {
                            continue;
                        }
                        if lethal && self.alive(entity) {
                            self.push_hit(
                                modifier.source,
                                entity,
                                amount,
                                kind,
                                modifier.inflictor,
                            );
                        } else if !lethal && self.above_last_point(entity) {
                            self.push_sparing(
                                modifier.source,
                                entity,
                                amount,
                                kind,
                                modifier.inflictor,
                            );
                        }
                    }
                    ModifierKind::Rot { level, since } => self.rot(entity, level, since),
                    ModifierKind::Rotting { level, since, .. } => {
                        self.burn_rotting(entity, modifier.source, level, since)
                    }
                    ModifierKind::HeartstopperAura { .. } => {
                        self.tick_heartstopper(entity, modifier)
                    }
                    ModifierKind::ReapersScythe { .. } => {
                        self.tick_reapers_scythe(entity, modifier)
                    }
                    ModifierKind::Spell {
                        ability,
                        level,
                        amount,
                    } => self.spell_pulse(entity, modifier, (ability, level, amount)),
                    ModifierKind::Dismembered {
                        level,
                        bites,
                        channel_ms,
                        ..
                    } => {
                        // The bites share the channel as long as it holds: a
                        // channel status resistance shortened, shortened alike.
                        let (bites, channel) = (u32::from(bites), Ms(u32::from(channel_ms)));
                        let duration = modifier.ticks_total.unwrap_or(channel.ticks());
                        let held_for = duration.saturating_sub(modifier.ticks_left.unwrap_or(0));
                        let lands = |bite| {
                            (dismember_bite_tick(bite, bites, channel) * duration)
                                .div_ceil(channel.ticks().max(1))
                                == held_for
                        };
                        if (1..bites).any(lands)
                            && let Some(holder) = modifier.source
                            && self.alive(entity)
                        {
                            self.dismember_bites(
                                holder,
                                entity,
                                (usize::from(level), bites, channel),
                            );
                        }
                    }
                    ModifierKind::Swallowed { .. } => {
                        let carrier = modifier.source.filter(|&pudge| self.alive(pudge));
                        let Some(pudge) = carrier else {
                            self.eject_swallowed(entity);
                            continue;
                        };
                        if let Some(on_it) = self.modifiers.get_mut(entity) {
                            for held in on_it.iter_mut() {
                                if let ModifierKind::Swallowed { lock_ticks } = &mut held.kind {
                                    *lock_ticks = lock_ticks.saturating_sub(1);
                                }
                            }
                        }
                        if let Some(pudge_pos) = self.pos(pudge)
                            && let Some(transform) = self.transform.get_mut(entity)
                        {
                            transform.step_to(pudge_pos);
                        }
                        if self.alive(entity)
                            && let Some(max_hp) = self.stats.get(entity).map(|s| s.max_hp)
                        {
                            // `DISMEMBER_SHARD_REGEN_PCT`% of max HP per second.
                            let per_tick = dotaoss_proto::Fixed {
                                raw: (i64::from(max_hp.raw)
                                    * i64::from(rules::DISMEMBER_SHARD_REGEN_PCT)
                                    / (100 * i64::from(rules::TICKS_PER_SECOND)))
                                    as i32,
                            };
                            super::restoration::heal_from(
                                Some(pudge),
                                entity,
                                per_tick,
                                None,
                                &self.stats,
                                &mut self.health,
                                &mut self.modifiers,
                            );
                        }
                    }
                    ModifierKind::Laid { item, since, .. } => {
                        self.laid_beat(entity, modifier, item, since)
                    }
                    ModifierKind::BloodGrenade { .. } => {
                        self.tick_blood_grenade(entity, modifier);
                    }
                    ModifierKind::SoulDamage { since, .. } if since != self.tick => {
                        self.tick_soul_damage(entity, modifier);
                    }
                    ModifierKind::BloodslingerDebuff { .. } => {
                        self.tick_bloodslinger_debuff(entity, modifier);
                    }
                    ModifierKind::ViperPoisonAttack { .. }
                    | ModifierKind::CorrosiveSkinSlow { .. }
                    | ModifierKind::ViperStrike { .. } => {
                        self.tick_viper_dot(entity, modifier);
                    }
                    ModifierKind::ViperNethertoxin { .. } => {
                        self.tick_nethertoxin(entity, modifier);
                    }
                    ModifierKind::Frostbite { .. } => self.tick_frostbite(entity, modifier),
                    ModifierKind::FreezingField { .. } => {
                        self.tick_freezing_field(entity, modifier)
                    }
                    ModifierKind::CrystalCloneStatue { .. } if modifier.ticks_left == Some(1) => {
                        self.shatter_crystal_clone(entity);
                        self.discard(entity);
                    }
                    ModifierKind::Malefice { since, period, .. }
                        if self.tick > since
                            && beats(self.tick - since, period)
                            && let Some(caster) = modifier.source =>
                    {
                        self.pulse_malefice(caster, entity, modifier.kind);
                    }
                    ModifierKind::Periodic { since, .. }
                        if since != self.tick
                            && !super::silencer::scepter_curse_overlapped(
                                &modifier,
                                self.modifiers.get(entity),
                            ) =>
                    {
                        self.fire_periodic_beat(entity, &modifier);
                    }
                    _ => {}
                }
                self.bind_origin(queued, modifier.source, origin);
            }
        }
        assert!(held.is_empty());
        self.modifier_scratch = held;
        self.recycle_entity_snapshot(entities);
    }

    /// One tick of a rot switched on at `since`: it burns its owner, never to
    /// death, at `since` and every [`rules::ROT_TICK_TICKS`] after, and lays
    /// itself on every enemy hero and basic unit standing in it, burning each
    /// as it is laid ([`World::burn_rotting`] has the rest).
    ///
    /// What it lays is handed out afresh every tick for its linger, so what
    /// walks out of it, or is left by its switching off, stays slowed and
    /// burning that long. A rot whose owner is dead goes out.
    pub fn rot(&mut self, owner: Entity, level: u8, since: u32) {
        if !self.alive(owner) || self.is_swallowed(owner) {
            self.rot_goes_out(owner);
            return;
        }
        let (Some(at), Some(side)) = (self.pos(owner), self.team.get(owner).copied()) else {
            return;
        };
        // The cloud shown for it stands where its owner now stands.
        if let Some(shown) = self.mark_of(owner, AbilityId::ROT)
            && let Some(transform) = self.transform.get_mut(shown)
        {
            transform.step_to(at);
        }
        let with = Some(Inflictor::Ability(AbilityId::ROT));
        // What the owner's talents make of the level's slow, as Dota's rot
        // writes it: a change of speed.
        let slow = -self
            .talented(owner, rules::ROT_SLOW_VALUE, usize::from(level))
            .trunc();
        let slow_pct = u8::try_from(slow.clamp(0, 100)).expect("a percent");
        let scepter = self.has_scepter(owner);
        let beat = rot_beat(level, scepter);
        let regen_cut_pct = if scepter {
            rules::ROT_SCEPTER_REGEN_REDUCTION_PCT
        } else {
            0
        };
        if beats(self.tick - since, period_of(rules::ROT_TICK_TICKS))
            && self.above_last_point(owner)
        {
            self.push_sparing(None, owner, beat, DamageKind::Magical, with);
        }
        let base_radius = rules::ROT_RADIUS
            + if scepter {
                rules::ROT_SCEPTER_RADIUS_BONUS
            } else {
                0
            };
        let reach = self.resolve_radius(owner, crate::game::Radius::aoe(base_radius));
        let mut targets = self.area_scratch.take();
        self.for_each_area_candidate(at, reach, |other| {
            if other != owner
                && self.entities.contains(other)
                && self.alive(other)
                && self.hull.get(other).is_some()
                && self
                    .kind
                    .get(other)
                    .is_some_and(|&kind| kind_def(kind).struck_by_area_spells)
                && self.pos(other).is_some_and(|pos| pos.within(at, reach))
                && self.team.get(other).copied() != Some(side)
                && self.spell_reaches(AbilityId::ROT, other)
            {
                targets.push_unique(other);
            }
        });
        targets.sort_unstable();
        for &other in targets.iter() {
            // Still rotting from this rot, it keeps the tick it was laid on.
            let laid = self.modifiers.get(other).and_then(|on_it| {
                on_it.active().find_map(|held| match held.kind {
                    ModifierKind::Rotting { since, .. } if held.source == Some(owner) => {
                        Some(since)
                    }
                    _ => None,
                })
            });
            let laid = laid.unwrap_or(self.tick);
            let rotting = ModifierKind::Rotting {
                level,
                slow_pct,
                regen_cut_pct,
                since: laid,
            };
            let lingers = Some(rules::ROT_LINGER_TICKS);
            self.put_modifier(other, Modifier::new(rotting, Some(owner), with, lingers));
            if laid == self.tick {
                self.push_hit(Some(owner), other, beat, DamageKind::Magical, with);
            }
        }
    }

    /// The beat of what an item laid that removes health: its `dps` over
    /// each `beat_ticks` since it was laid, a magical HP removal that never
    /// takes the last point (Dota 7.07: Poison Attack "is no longer lethal
    /// and is now flagged as HP Removal").
    fn laid_beat(&mut self, on: Entity, modifier: Modifier, item: ItemId, since: u32) {
        let Some(laid) = item_def(item).and_then(|def| def.on_attack) else {
            return;
        };
        self.tick_laid_wave_b(on, modifier, laid, since);
    }

    /// Whether an entity has health above its last point, for a blow that
    /// spares it to take.
    pub fn above_last_point(&self, entity: Entity) -> bool {
        self.health
            .get(entity)
            .is_some_and(|health| health.hp.to_int() > 1)
    }

    /// An attack that landed on `unit`, or that it landed on a hero, breaks the passives of its
    /// working inventory that attacks break, whatever damage it dealt.
    fn break_attack_passives(&mut self, unit: Entity) {
        let rate = self
            .stats
            .get(unit)
            .map_or(rules::NOMINAL_BP, |stats| stats.cooldown_rate_bp);
        if let Some(bag) = self.inventory.get_mut(unit) {
            for stack in bag
                .slots
                .iter_mut()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .filter(|stack| stack.mute == 0)
            {
                if let Some(passive) = item_def(stack.id).and_then(|def| def.attack_break) {
                    let recovery = cooldown_after(passive.ticks, rate);
                    stack.passive_wait = stack.passive_wait.max(recovery);
                    stack.cooldown = stack.cooldown.max(recovery);
                }
            }
        }
    }

    /// Puts out every drink a blow is enough to break, and sets back every
    /// item that answers to positive hostile player or Roshan damage. A drink
    /// that does not break and an item with no break cooldown are left alone.
    pub fn break_on_blows(&mut self, felt: &[Landed]) {
        for blow in felt.iter().filter(|blow| !blow.removal) {
            if blow.attack && !blow.reflected {
                self.break_attack_passives(blow.target);
                if self.kind.get(blow.target) == Some(&dotaoss_proto::UnitKind::Hero)
                    && let Some(source) = blow.source
                {
                    self.break_attack_passives(source);
                }
            }
            let from_player_or_roshan = blow.source.is_some_and(|source| {
                source != blow.target
                    && (self.owner.contains(source)
                        || self.kind.get(source) == Some(&dotaoss_proto::UnitKind::Roshan))
            });
            let recovery_periodic = dotaoss_core::PeriodicFormSpec {
                scale: dotaoss_core::PeriodicScale::Flat,
                damage_break: dotaoss_core::DamageBreak::HeroDamage { threshold: 0 },
                ramp: dotaoss_core::PeriodicRamp::Flat,
            };
            if recovery_periodic
                .damage_break
                .breaks_on(blow.reported_damage(), from_player_or_roshan)
            {
                self.remove_modifiers_where(blow.target, RemovalReason::Consumed, |held| {
                    matches!(
                        held.kind,
                        ModifierKind::Recovery { .. } | ModifierKind::SoulHeal { .. }
                    )
                });
            }
            if !self.breaks_blink_and_consumables(blow) {
                continue;
            }
            self.remove_modifiers_where(blow.target, RemovalReason::Consumed, |held| {
                matches!(
                    held.kind,
                    ModifierKind::Mending { breaks: true, .. }
                        | ModifierKind::Clarity { breaks: true, .. }
                        | ModifierKind::BottleRegeneration { .. }
                )
            });
            if !blow.reflected {
                self.on_consecrated_wraps_damage(blow);
            }
            self.set_back_on_damage(blow.target);
        }
    }

    /// Puts what `unit` has at hand that such a blow sets back (Blink Dagger) on cooldown for as
    /// long as the blow costs it: a cooldown as any other, so a blow at one body of a Meepo costs
    /// them all their Blink (Dota 7.42a, build 7029).
    fn set_back_on_damage(&mut self, unit: Entity) {
        if self.wtf {
            return;
        }
        let holder = self.owner.get(unit).copied();
        let keeper = self.mirrored_inventory_owner(unit).unwrap_or(unit);
        let Some(bag) = self.inventory.get_mut_untracked(keeper) else {
            return;
        };
        let mut set_back = None;
        let artifact = bag.neutral.as_mut().map(|slot| &mut slot.artifact);
        for stack in bag
            .slots
            .iter_mut()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .chain(artifact)
        {
            let wait = item_def(stack.id).map_or(0, |def| def.breaks_on_damage);
            if wait == 0
                || stack.mute > 0
                || super::gear::item_muted_for_foreign_owner(holder, stack)
            {
                continue;
            }
            stack.cooldown = stack.cooldown.max(wait);
            set_back = Some(stack.id);
        }
        if let Some(item) = set_back {
            self.sync_item_cooldown_copies(keeper, item);
        }
    }
}

/// Whether removing `kind` changes its wearer's maximum health pool or temporary mana cap
/// and therefore needs an immediate `faded_health_floor` stat refresh.
fn modifies_health_or_temp_mana(
    kind: ModifierKind,
    buff: Option<(dotaoss_core::Buff, u8)>,
    delta: dotaoss_core::StatDelta,
) -> bool {
    matches!(
        kind,
        ModifierKind::UnholyStrength { .. }
            | ModifierKind::Dominated { .. }
            | ModifierKind::EssenceShiftDebuff
            | ModifierKind::FleshHeap { .. }
            | ModifierKind::Counter {
                effect: dotaoss_proto::EffectId::TIDEHUNTER_LEVIATHANS_CATCH,
                ..
            }
    ) || matches!(kind, ModifierKind::StatMod { .. } if delta.str_tenths != 0)
        || matches!(
                kind,
                ModifierKind::StatMod { effect, .. } | ModifierKind::Periodic { effect, .. }
                    if matches!(
                        effect,
                        dotaoss_proto::EffectId::FLESH_GOLEM | dotaoss_proto::EffectId::SHAPESHIFT
                    )
        )
        || matches!(kind, ModifierKind::Stacks { .. } if delta.str_tenths != 0)
        || buff.is_some_and(|(buff, level)| buff.get(dotaoss_core::Stat::MaxHpPct, level) != 0)
        || checked_item_modifier(kind).is_some_and(|template| template.temp_mana > 0)
}
