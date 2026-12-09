//! What is on a unit: putting it on, doing its work each tick, taking it off.

use bota_core::{Damage, ModifierKind, Ms, dismember_bite_tick, item_def, kind_def, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, ItemId, Team};

use crate::game::{
    Landed, Modifier, ModifierAllegiance, RemovalReason, Stats, Table, World,
    checked_item_modifier, cooldown_after, disabled_in,
};

use super::grenade::grenade_of;
use crate::engine::Entity;

/// Whether admission adjusts the supplied duration.
#[derive(Clone, Copy)]
pub(crate) enum SrRule {
    /// Scale the base duration for eligible effects, including debuff amplification.
    Apply,
    /// Keep an already resolved duration or a fixed timer such as aura linger.
    Ignore,
}

/// Admission policy for effects subject to debuff immunity.
#[derive(Clone, Copy)]
pub(crate) enum BkbRule {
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
pub(crate) struct ApplyCtx {
    pub target: Entity,
    pub resistance: SrRule,
    pub immunity: BkbRule,
}

impl ApplyCtx {
    pub(super) fn fixed(target: Entity) -> Self {
        Self {
            target,
            resistance: SrRule::Ignore,
            immunity: BkbRule::Dormant,
        }
    }
}

/// Whether a modifier's duration is scaled by status resistance (false for Cyclone, Banish, and
/// other effects with `ignore_status_resistance`). Periodic DoTs compress tick intervals when
/// shortened so total ticks and total damage are preserved.
fn shortened_by_resistance(kind: ModifierKind) -> bool {
    !bota_core::effect_def(kind.effect_id()).is_some_and(|d| d.ignore_status_resistance)
}

fn is_hard_disable_kind(kind: ModifierKind) -> bool {
    kind.controls(bota_core::Control::Stun)
        || kind.hexes()
        || bota_core::control::is_taunt_effect(kind.effect_id())
        || matches!(kind, ModifierKind::Cyclone { .. } | ModifierKind::Feared)
        || matches!(
            kind,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                if flags.has(bota_core::ModFlags::FEARED)
                    || flags.has(bota_core::ModFlags::OUT_OF_WORLD)
                    || flags.has(bota_core::ModFlags::VISIBLE_OUT_OF_WORLD)
        )
}

/// Whether `kind` explicitly sets the Dota `MODIFIER_STATE_TAUNTED` flag (as opposed to Duel on
/// its caster or Ringmaster's Wheel mesmerize, which force actions/movement without `TAUNTED`).
pub(crate) fn kind_taunts(kind: ModifierKind) -> bool {
    matches!(kind, ModifierKind::Taunted { .. })
        || matches!(
            kind,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                if flags.has(bota_core::ModFlags::TAUNTED)
        )
}

fn scale_dot_period(interval: u16, base_ticks: u32, new_ticks: u32) -> u16 {
    ((u64::from(interval) * u64::from(new_ticks)) / u64::from(base_ticks).max(1))
        .clamp(1, u64::from(u16::MAX)) as u16
}

fn compress_dot_period(modifier: &mut Modifier, base_ticks: u32, new_ticks: u32) {
    if super::hoodwink::pays_whole_total(modifier) {
        return;
    }
    match &mut modifier.kind {
        ModifierKind::Periodic {
            effect,
            interval_ticks,
            is_heal: false,
            ..
        } if !bota_core::keeps_dot_interval(*effect) => {
            *interval_ticks = scale_dot_period(*interval_ticks, base_ticks, new_ticks);
        }
        ModifierKind::ShadowStrike { interval_ticks, .. } => {
            *interval_ticks = scale_dot_period(*interval_ticks, base_ticks, new_ticks);
        }
        ModifierKind::ThunderStrike {
            interval_ticks,
            next_strike_in,
            ..
        } => {
            *interval_ticks = scale_dot_period(*interval_ticks, base_ticks, new_ticks);
            *next_strike_in = scale_dot_period(*next_strike_in, base_ticks, new_ticks);
        }
        _ => {}
    }
}

/// What a periodic modifier whose `amount` is its whole damage pays on the beat at `elapsed`:
/// the damage due evenly over its ticks through `elapsed`, less what the beat before had paid,
/// so the beats lose no fraction and the last one, at its end, pays the tail no beat reached.
fn exact_total_beat(modifier: &Modifier, elapsed: u32, interval: u32, amount: Damage) -> Damage {
    let full = modifier.ticks_total.unwrap_or(elapsed).max(1);
    let paid_before = elapsed.saturating_sub(1) / interval * interval;
    amount.slice(
        i64::from(paid_before.min(full)),
        i64::from(elapsed.min(full)),
        i64::from(full),
    )
}

/// How long a disable or slow holds on an entity after its status
/// resistance. Every other kind is left as it is.
///
/// Use this to calculate a shared timer or a duration needed outside modifier
/// admission. A modifier carrying the result must keep that resolved duration.
pub fn resisted_ticks(stats: &Table<Stats>, on: Entity, kind: ModifierKind, ticks: u32) -> u32 {
    resisted_by(stats.get(on), kind, ticks)
}

/// How long a disable or slow holds on a bearer of `stats` (none: no
/// resistance), as [`resisted_ticks`] tells.
pub fn resisted_by(stats: Option<&Stats>, kind: ModifierKind, ticks: u32) -> u32 {
    resisted_with_amp(stats, kind, ticks, 0)
}

/// Applies target Status Resistance (including negative SR) and attacker Debuff Amp
/// multiplicatively: `ticks * (1 - SR) * (1 + DA)`.
pub fn resisted_with_amp(
    stats: Option<&Stats>,
    kind: ModifierKind,
    ticks: u32,
    debuff_amp_pct: i32,
) -> u32 {
    if crate::game::modifier_is_harmful(kind) && shortened_by_resistance(kind) {
        resisted_with_terror(stats, ticks, debuff_amp_pct, 0)
    } else {
        ticks
    }
}

fn resisted_with_terror(
    stats: Option<&Stats>,
    ticks: u32,
    debuff_amp_pct: i32,
    terror_bp: i32,
) -> u32 {
    let resist = stats
        .map_or(-terror_bp, |stats| stats.status_resist_bp - terror_bp)
        .clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP - 1);
    let kept = i64::from(ticks)
        * i64::from(rules::NOMINAL_BP - resist)
        * i64::from((100 + debuff_amp_pct).max(1))
        / (i64::from(rules::NOMINAL_BP) * 100);
    kept.max(1) as u32
}

/// What a rot of a level burns each [`rules::ROT_TICK_TICKS`].
fn rot_beat(level: u8, scepter: bool) -> i32 {
    let dps = bota_core::ability_rank_value(&rules::ROT_DAMAGE_PER_SECOND, usize::from(level))
        + if scepter {
            rules::ROT_SCEPTER_DAMAGE_BONUS
        } else {
            0
        };
    dps * rules::ROT_TICK_TICKS as i32 / rules::TICKS_PER_SECOND as i32
}

impl World {
    pub(in crate::game) fn consume_depleted_kit_barriers(&mut self, target: Entity) {
        self.remove_modifiers_where(
            target,
            RemovalReason::Consumed,
            crate::game::depleted_kit_barrier,
        );
    }

    /// Installs an independent timed modifier instance with deterministic FIFO eviction when
    /// matching instances of the same effect reach `max_instances`.
    #[allow(dead_code)]
    pub(crate) fn put_independent_modifier(
        &mut self,
        unit: Entity,
        modifier: Modifier,
        max_instances: usize,
    ) {
        let effect = modifier.kind.effect_id();
        let limit = max_instances.max(1);
        let existing = self.modifiers.get(unit).map_or(0, |mods| {
            mods.active()
                .filter(|held| held.kind.effect_id() == effect)
                .count()
        });
        let mut to_drop = existing.saturating_add(1).saturating_sub(limit);
        if to_drop > 0 {
            self.remove_modifiers_where(unit, RemovalReason::Replaced, |held| {
                if to_drop > 0 && held.kind.effect_id() == effect {
                    to_drop -= 1;
                    true
                } else {
                    false
                }
            });
        }
        self.put_modifier(unit, modifier.with_independent_stack(true));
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

    pub(super) fn remove_modifiers_where_with_extra(
        &mut self,
        unit: Entity,
        reason: RemovalReason,
        pred: impl FnMut(&Modifier, &crate::game::ModifierExtra) -> bool,
    ) -> usize {
        let mut changes = super::restoration::Changes::of(self.modifiers.get(unit));
        let mut removed = Vec::new();
        let count = self.modifiers.extract_where(unit, pred, &mut removed);
        if count == 0 {
            return 0;
        }
        let live_removal = !matches!(reason, RemovalReason::Teardown | RemovalReason::Death);
        let mut health_or_temp_mana = false;
        for held in &removed {
            changes.note(held.kind);
            if live_removal
                && modifies_health_or_temp_mana(held.kind, self.modifiers.stat_buff(held))
            {
                health_or_temp_mana = true;
            }
        }
        for held in &mut removed {
            if live_removal {
                self.on_spirit_modifier_removed(unit, held, reason);
            }
            self.on_modifier_removed(unit, held, reason);
            if live_removal {
                self.finish_hero_modifier(unit, held, reason);
            }
            self.modifiers.release(held);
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
        use bota_proto::EffectId;
        match removed.kind.effect_id() {
            EffectId::EARTH_SPIRIT_PETRIFIED | EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY => {
                let suppressed = removed.kind.effect_id() == EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY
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
    }

    /// Deducts remaining Soul Ring temporary mana on any non-teardown removal (natural expiry,
    /// enemy dispel, replacement, or capacity eviction) so replacing or dispelling Soul Ring
    /// never leaks temporary mana.
    fn deduct_temp_mana(&mut self, unit: Entity, removed: &Modifier) {
        if !checked_item_modifier(removed.kind).is_some_and(|template| template.temp_mana > 0) {
            return;
        }
        if let ModifierKind::ItemBuff { amount, .. } = removed.kind
            && amount > 0
            && let Some(pool) = self.mana.get_mut(unit)
        {
            pool.mana = (pool.mana - Fixed::from_int(amount)).max(Fixed::ZERO);
        }
        let fractions = &mut self.item_wave_c.temp_mana_fractions;
        if let Ok(index) = fractions.binary_search_by_key(&unit, |&(held, _)| held) {
            fractions.remove(index);
        }
    }

    fn on_modifier_removed(&mut self, unit: Entity, removed: &Modifier, reason: RemovalReason) {
        if removed.kind.effect_id() == bota_proto::EffectId::REACTIVE_TAZER
            && let Some(caster) = removed.source
        {
            self.reactive_tazer_removed(unit, caster, reason);
        }
        if let ModifierKind::Barrier {
            effect: bota_proto::EffectId::REACTIVE_ARMOR_BOMB,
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
            removed.kind.effect_id(),
            bota_proto::EffectId::DREAM_COIL | bota_proto::EffectId::DREAM_COIL_BREAK_STUN
        ) {
            self.on_dream_coil_removed(unit, removed);
        }
        if removed.kind.effect_id() == EffectId::BANE_NIGHTMARE {
            self.remove_nightmare_invulnerability(unit, removed.source);
        }
        if removed.kind.effect_id() == EffectId::TELEKINESIS {
            self.on_telekinesis_removed(unit, reason);
        }
        if removed.kind.effect_id() == EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
            && let Some(caster) = removed.source
        {
            self.on_noxious_plague_removed(unit, caster, reason);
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
        if removed.kind.effect_id() == EffectId::LVL_PAIN_DEBUFF
            && let Some(caster) = removed.source
        {
            self.finish_lvl_pain_curse(unit, caster, reason);
        }
        if reason == RemovalReason::Expired {
            self.lycan_modifier_expired(unit, removed);
        }
        self.deduct_temp_mana(unit, removed);
        if reason != RemovalReason::Replaced && is_hard_disable_kind(removed.kind) {
            self.on_hard_disable_ended_starforge(unit, removed.source);
        }
        if reason == RemovalReason::Expired
            && let ModifierKind::Stacks {
                effect: bota_proto::EffectId::THUNDERHIDE_DRUM,
                stacks,
                ..
            } = removed.kind
            && stacks > 1
            && let Some(source) = removed.source
        {
            self.put_modifier(unit, super::beastmaster::drum_modifier(source, stacks - 1));
        }
        if removed.inflictor == Some(Inflictor::Ability(bota_core::NeutralAbility::TakeOff.id())) {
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
                damage_amp_bp,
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
                            self.push_item_magic_hit(
                                caster,
                                item,
                                unit,
                                drop_damage,
                                damage_amp_bp,
                            );
                        }
                        (Some(Inflictor::Ability(_)), _) => {
                            self.hits.push_back(crate::game::Hit::spell(
                                removed.source,
                                removed.inflictor,
                                unit,
                                drop_damage,
                                DamageKind::Magical,
                                damage_amp_bp,
                            ))
                        }
                        _ => {}
                    }
                }
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::CURSED_CROWN,
                ..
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
            ModifierKind::EarthSpikeStun {
                damage,
                damage_amp_bp,
                ..
            } if reason == RemovalReason::Dispelled
                && damage > 0
                && !self.is_spell_blocked(unit, false) =>
            {
                self.push_spell_hit(
                    removed.source,
                    AbilityId::EARTH_SPIKE,
                    unit,
                    damage,
                    DamageKind::Magical,
                    damage_amp_bp,
                );
            }
            ModifierKind::RavageStun {
                damage,
                damage_amp_bp,
                ..
            } if reason == RemovalReason::Dispelled
                && damage > 0
                && !self.is_spell_blocked(unit, false) =>
            {
                self.push_spell_hit(
                    removed.source,
                    AbilityId::RAVAGE,
                    unit,
                    damage,
                    DamageKind::Magical,
                    damage_amp_bp,
                );
            }
            ModifierKind::Periodic {
                effect: bota_proto::EffectId::COLD_EMBRACE,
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
                effect: bota_proto::EffectId::BLADEFORM_LINGER,
                ..
            } if reason == RemovalReason::Expired => {
                self.remove_stat_modifiers_where(unit, RemovalReason::Expired, |h| {
                    h.kind.effect_id() == bota_proto::EffectId::BLADEFORM
                });
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::SHALLOW_GRAVE,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_shallow_grave_expired(unit, removed);
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::ORACLE_FALSE_PROMISE,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_false_promise_expired(unit, removed);
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::GHOSTSHIP_RUM_ABSORB,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_kunkka_rum_absorb_expired(unit, removed);
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::X_MARKS_THE_SPOT,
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
                effect: bota_proto::EffectId::ASTRAL_IMPRISONMENT_PRISON,
                ..
            } if reason == RemovalReason::Expired => {
                self.on_astral_imprisonment_expired(unit);
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::ARCTIC_BURN_FLIGHT,
                ..
            } if reason == RemovalReason::Expired => {
                self.finish_arctic_burn(unit);
            }
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::CLINKZ_WIND_WALK,
                ..
            } if reason == RemovalReason::Expired => self.end_skeleton_walk(unit),
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::CLINKZ_DEATH_PACT,
                ..
            } if reason == RemovalReason::Expired => self.end_death_pact(unit),
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::OVERCLOCKING,
                ..
            } if reason == RemovalReason::Expired => self.on_overclocking_expired(unit),
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::JETPACK,
                ..
            } => self.land_jetpack(unit, removed),
            ModifierKind::StatMod {
                effect: bota_proto::EffectId::POWER_COG_PUSH,
                ..
            } => self.end_cog_push(unit),
            ModifierKind::WraithDelay { killer, .. } if reason == RemovalReason::Expired => {
                self.bury_wraith_expired(
                    unit,
                    killer.and_then(|id| self.of_wire(id)),
                    removed.ticks_total.unwrap_or_default(),
                );
            }
            ModifierKind::Barrier {
                effect: bota_proto::EffectId::APHOTIC_SHIELD,
                ..
            } => {
                self.on_aphotic_shield_removed(unit, reason);
            }
            _ => {}
        }
    }

    fn tick_expired_dot(&mut self, unit: Entity, removed: &Modifier) {
        match removed.kind {
            ModifierKind::ShadowStrike { .. } => self.tick_shadow_strike(unit, *removed),
            ModifierKind::BloodslingerDebuff { .. } => {
                self.tick_bloodslinger_debuff(unit, *removed);
            }
            ModifierKind::BloodGrenade { .. } => self.tick_blood_grenade(unit, *removed),
            ModifierKind::SoulDamage { .. } => self.tick_soul_damage(unit, *removed),
            ModifierKind::ViperPoisonAttack { .. } | ModifierKind::CorrosiveSkinSlow { .. } => {
                self.tick_viper_dot(unit, *removed);
            }
            ModifierKind::Periodic { .. } => self.fire_periodic_beat(unit, removed),
            _ => {}
        }
    }

    fn tick_shadow_strike(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::ShadowStrike {
            tick_damage,
            interval_ticks,
            since,
            damage_amp_bp,
            ..
        } = modifier.kind
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        let interval = u32::from(interval_ticks.max(1));
        if elapsed > 0 && elapsed.is_multiple_of(interval) {
            self.deal_periodic_spell_damage(
                modifier.source,
                Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
                entity,
                tick_damage,
                DamageKind::Magical,
                damage_amp_bp,
                false,
            );
        }
    }

    fn tick_bloodslinger_debuff(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::BloodslingerDebuff {
            dps,
            since,
            damage_amp_bp,
            ..
        } = modifier.kind
        else {
            return;
        };
        let since_then = self.tick.saturating_sub(since);
        if since_then > 0 && since_then.is_multiple_of(rules::TICKS_PER_SECOND) {
            self.deal_periodic_spell_damage(
                modifier.source,
                modifier.inflictor,
                entity,
                dps,
                DamageKind::Magical,
                damage_amp_bp,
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
            && since_then.is_multiple_of(rules::TICKS_PER_SECOND)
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
            damage_amp_bp,
            ..
        } = modifier.kind
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        let interval = rules::TICKS_PER_SECOND;
        if elapsed >= u32::from(modifier.tick_schedule().phase().delay(interval as u16))
            && elapsed.is_multiple_of(interval)
            && self.alive(entity)
        {
            let pct_dmg = if current_hp_pct > 0 {
                let cur_hp = self.health.get(entity).map_or(0, |h| h.hp.to_int().max(0));
                (i64::from(cur_hp) * i64::from(current_hp_pct) / 100) as i32
            } else {
                0
            };
            let total = Modifier::damage_amount(dps, modifier.damage_fraction)
                .saturating_add(Damage::whole(pct_dmg));
            if total > Damage::ZERO {
                if modifier.kind.effect_id() == EffectId::JIDI_POLLEN_BAG {
                    self.hits.push_back(
                        crate::game::Hit::spell_damage(
                            modifier.source,
                            modifier.inflictor,
                            entity,
                            total,
                            DamageKind::Magical,
                            damage_amp_bp,
                        )
                        .with_flags(
                            bota_core::DamageFlags::HPLOSS
                                .union(bota_core::DamageFlags::NON_LETHAL),
                        ),
                    );
                } else {
                    self.push_damage_with_amp(
                        modifier.source,
                        entity,
                        total,
                        DamageKind::Magical,
                        damage_amp_bp,
                        modifier.inflictor,
                    );
                }
            }
        }
    }

    pub(super) fn fire_periodic_beat(&mut self, entity: Entity, modifier: &Modifier) {
        let ModifierKind::Periodic {
            interval_ticks,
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
        let interval = u32::from(interval_ticks.max(1));
        let schedule = modifier.tick_schedule();
        let exact_total = super::hoodwink::pays_whole_total(modifier);
        let full = modifier.ticks_total.unwrap_or(elapsed).max(1);
        let budget = Modifier::damage_amount(amount, modifier.damage_fraction);
        let (amount, damage) = if schedule == bota_core::TickSchedule::OverPulses {
            let through =
                |ticks: u32| u64::from(ticks.min(full)) * u64::from(interval) / u64::from(full);
            let paid = |pulses: u64| i64::from(amount) * pulses as i64 / i64::from(interval);
            let (before, after) = (through(elapsed.saturating_sub(1)), through(elapsed));
            (
                (paid(after) - paid(before)) as i32,
                budget.slice(before as i64, after as i64, i64::from(interval)),
            )
        } else {
            let tail = exact_total && elapsed >= full;
            let extra = self.modifiers.extra(modifier);
            let (interval_ms, first_beat) = (
                extra.periodic_interval_ms,
                u32::from(extra.periodic_first_beat),
            );
            let on_beat = if first_beat != 0 {
                elapsed >= first_beat && (elapsed - first_beat).is_multiple_of(interval)
            } else if interval_ms == 0 {
                elapsed.is_multiple_of(interval)
            } else {
                // At 30 Hz an exact 250 ms interval first crosses a beat at tick 8,
                // then 15, 23, 30, and so on. Keep the rational phase across beats.
                let millis_per_second = 1_000;
                let phase = u64::from(elapsed) * millis_per_second;
                let period = u64::from(interval_ms) * u64::from(rules::TICKS_PER_SECOND);
                phase % period < millis_per_second
            };
            let delay = if first_beat != 0 {
                first_beat
            } else {
                u32::from(schedule.phase().delay(interval_ticks.max(1)))
            };
            if elapsed < delay || !(on_beat || tail) {
                return;
            }
            (amount, budget)
        };
        if (if is_heal {
            amount <= 0
        } else {
            damage == Damage::ZERO
        }) || !self.alive(entity)
        {
            return;
        }
        if elapsed == 0
            && let Some(held) = self.modifiers.get_mut_untracked(entity).and_then(|on_it| {
                on_it.0.iter_mut().rfind(|held| {
                    held.kind == modifier.kind
                        && held.source == modifier.source
                        && held.inflictor == modifier.inflictor
                })
            })
        {
            // A caller requesting the impact beat after admission observes the paid instance.
            let flag = crate::game::ModifierFlags::INITIAL_BEAT_PAID;
            if held.flags.has(flag) {
                return;
            }
            held.flags.set(flag, true);
        }
        match modifier.kind.effect_id() {
            bota_proto::EffectId::INFEST_DOT
                if crate::game::modifier_suppressed_by_immunity(
                    modifier,
                    self.is_debuff_immune(entity),
                ) =>
            {
                return;
            }
            EffectId::SHADOW_WORD => {
                self.pulse_shadow_word(entity, modifier, elapsed);
                return;
            }
            bota_proto::EffectId::ZEUS_CLOUD => {
                self.pulse_nimbus(entity, modifier.source, amount);
                return;
            }
            bota_proto::EffectId::LICH_FROST_SHIELD => {
                self.pulse_frost_shield(entity, modifier.source, amount);
                return;
            }
            bota_proto::EffectId::ARCTIC_BURN_SLOW => {
                self.pulse_arctic_burn(entity, modifier.source, amount, interval_ticks);
                return;
            }
            bota_proto::EffectId::LICH_ICE_SPIRE => {
                self.pulse_ice_spire(entity, modifier.source, amount);
                return;
            }
            bota_proto::EffectId::DARK_SEER_ION_SHELL => {
                self.pulse_ion_shell(entity, modifier.source, amount);
                return;
            }
            _ => {}
        }
        let damage = if modifier.kind.effect_id() == EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY {
            let max_hp = self
                .stats
                .get(entity)
                .map_or(Fixed::ZERO, |stats| stats.max_hp);
            Damage::fixed(max_hp).ratio(
                i64::from(amount) * i64::from(interval),
                100 * i64::from(rules::TICKS_PER_SECOND),
            )
        } else if modifier.kind.effect_id() == EffectId::GORGON_GRASP_ROOT {
            // This modifier carries a rate per second.
            damage.ratio(i64::from(interval), i64::from(rules::TICKS_PER_SECOND))
        } else if exact_total {
            exact_total_beat(modifier, elapsed, interval, damage)
        } else {
            damage
        };
        if is_heal {
            self.heal_periodic_beat(entity, modifier, amount);
        } else {
            let damage = damage.saturating_add(Damage::whole(
                self.croak_reverb_health_bonus(entity, modifier),
            ));
            let inflictor = if modifier.kind.effect_id() == bota_proto::EffectId::ARCANE_CURSE {
                Some(Inflictor::Ability(AbilityId::ARCANE_CURSE))
            } else {
                modifier.inflictor
            };
            let pierces = (modifier.kind.effect_id() == bota_proto::EffectId::MACROPYRE_BURN
                && kind == DamageKind::Pure)
                || match inflictor {
                    Some(Inflictor::Ability(ab)) => bota_core::ability_def(ab)
                        .is_some_and(|d| d.pierces != bota_core::Pierces::No),
                    _ => false,
                };
            if damage > Damage::ZERO
                && !self.is_spell_blocked(entity, pierces)
                && (lethal || self.above_last_point(entity))
            {
                let amp_bp = self.outgoing_spell_amp_bp(modifier.source, kind);
                let mut hit = crate::game::Hit::spell_damage(
                    modifier.source,
                    inflictor,
                    entity,
                    damage,
                    kind,
                    amp_bp,
                );
                hit.spares = !lethal;
                if pierces {
                    hit = hit.with_pierces_immunity(true);
                }
                if bota_core::effect_def(modifier.kind.effect_id()).is_some_and(|d| d.no_cancel) {
                    hit = hit.with_no_cancel();
                }
                self.hits.push_back(hit);
            }
        }
    }

    fn heal_periodic_beat(&mut self, entity: Entity, modifier: &Modifier, amount: i32) {
        let healing = if modifier.kind.effect_id() == bota_proto::EffectId::ORACLE_PURIFYING_FLAMES
        {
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

    pub(crate) fn dispel(
        &mut self,
        on: Entity,
        polarity: crate::game::Dispel,
        power: crate::game::DispelPower,
    ) -> bool {
        self.dispel_count(on, polarity, power) != 0
    }

    /// As [`World::dispel`], answering how many records it removed.
    pub(crate) fn dispel_count(
        &mut self,
        on: Entity,
        polarity: crate::game::Dispel,
        power: crate::game::DispelPower,
    ) -> usize {
        self.remove_modifiers_where(on, RemovalReason::Dispelled, |m| {
            m.ticks_left != Some(0)
                && !m.kind.undispellable()
                && bota_core::effect_def(m.kind.effect_id()).is_some_and(|d| {
                    m.is_hostile() == matches!(polarity, crate::game::Dispel::Debuffs)
                        && match m.kind.dispel() {
                            Some(bota_core::Dispel::No) => false,
                            Some(bota_core::Dispel::Basic) => true,
                            Some(bota_core::Dispel::Strong) => {
                                power == crate::game::DispelPower::Strong
                            }
                            Some(bota_core::Dispel::Unstated) | None => {
                                d.dispellable
                                    || matches!(
                                        m.inflictor,
                                        Some(Inflictor::Item(ItemId::PHASE_BOOTS))
                                    )
                                    || checked_item_modifier(m.kind)
                                        .is_some_and(|template| template.basic_dispel)
                                    || (power == crate::game::DispelPower::Strong
                                        && d.strong_dispellable)
                            }
                        }
                })
        })
    }

    pub(crate) fn is_debuff_immune(&self, entity: Entity) -> bool {
        self.modifiers
            .get(entity)
            .is_some_and(crate::game::has_debuff_immunity)
    }

    /// Whether Debuff Immunity currently blocks an instant non-modifier effect on `target`.
    #[must_use]
    pub fn blocks_instant_effect(&self, target: Entity, pierces_immunity: bool) -> bool {
        !pierces_immunity
            && (self.is_debuff_immune(target)
                || self.def.get(target).is_some_and(|def| def.0.spell_immune))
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

    pub(super) fn spell_target_allegiance(
        &self,
        source: Entity,
        target: Entity,
    ) -> ModifierAllegiance {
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
        modifier: Modifier,
        allegiance: crate::game::ModifierAllegiance,
    ) {
        self.put_modifier(target, modifier.with_allegiance(allegiance));
    }

    /// Active modifiers on `entity` not currently suppressed by its Debuff Immunity.
    pub fn working_modifiers(&self, entity: Entity) -> impl Iterator<Item = &Modifier> {
        let immune = self.is_debuff_immune(entity);
        self.modifiers
            .get(entity)
            .into_iter()
            .flat_map(move |on_it| on_it.working(immune))
    }

    pub fn controlled(&self, entity: Entity, control: bota_core::Control) -> bool {
        self.working_modifiers(entity)
            .any(|m| m.kind.controls(control))
    }

    /// Whether an entity is silenced.
    pub fn silenced(&self, entity: Entity) -> bool {
        self.controlled(entity, bota_core::Control::Silence)
    }

    /// Whether an entity is hexed (unsuppressed by Debuff Immunity).
    pub fn hexed(&self, entity: Entity) -> bool {
        self.wears_state(entity, ModifierKind::hexes)
    }

    /// Whether an entity is leashed (blocks TP/Blink without cancelling non-TP channels).
    pub fn leashed(&self, entity: Entity) -> bool {
        self.working_modifiers(entity).any(Modifier::is_leashed)
    }

    pub fn held(&self, entity: Entity) -> bool {
        self.held_without_push(entity) || self.push.get(entity).is_some_and(|push| push.carries())
    }

    fn has_hookshot_grip(&self, entity: Entity) -> bool {
        self.wears_effect(entity, bota_proto::EffectId::HOOKSHOT)
    }

    /// Whether `entity` is held in a way that also stops walking (every stun/push/grip except a
    /// self-cast movable Cyclone such as Wind Waker, which carries `StatusFlags::STUNNED` while
    /// allowing movement at its `movable_speed`).
    pub(crate) fn held_cannot_walk(&self, entity: Entity) -> bool {
        if self.push.get(entity).is_some_and(|push| push.carries())
            || self.has_hookshot_grip(entity)
            || self.landing_hold.binary_search(&entity).is_ok()
        {
            return true;
        }
        self.working_modifiers(entity).any(|held| {
            held.kind.controls(bota_core::Control::Stun)
                && !matches!(
                    held.kind,
                    ModifierKind::Cyclone { movable_speed, .. } if movable_speed > 0
                )
        })
    }

    pub(super) fn channel_held(&self, entity: Entity) -> bool {
        self.held_without_push(entity)
            || self
                .push
                .get(entity)
                .is_some_and(|push| push.kind == crate::game::PushKind::Carry)
    }

    fn held_without_push(&self, entity: Entity) -> bool {
        self.controlled(entity, bota_core::Control::Stun)
            || self.has_hookshot_grip(entity)
            || self.landing_hold.binary_search(&entity).is_ok()
    }

    /// Whether an entity is rooted: it cannot walk, nor turn to walk, but
    /// still swings and casts.
    pub fn rooted(&self, entity: Entity) -> bool {
        self.controlled(entity, bota_core::Control::Root)
    }

    /// Whether an entity is disarmed: it cannot begin a swing.
    /// Ghost Form and other ethereal effects also disarm.
    pub fn disarmed(&self, entity: Entity) -> bool {
        self.demo_hidden.contains(entity)
            || self.controlled(entity, bota_core::Control::Disarm)
            || (self.attack_immune(entity) && !self.can_attack_ethereal(entity))
            || self.beyond_attack_leash(entity)
    }

    /// The world units an AoE bonus adds to an entity's radii that it widens: what it carries.
    pub(crate) fn aoe_bonus_of(&self, entity: Entity) -> i32 {
        self.stats.get(entity).map_or(0, |stats| stats.aoe_bonus)
    }

    /// One of an entity's radii, `radius` world units, widened by both flat `aoe_bonus` and
    /// percentage `aoe_pct`, in integer world units.
    pub(crate) fn widened_units_of(&self, entity: Entity, radius: i32) -> i32 {
        let Some(stats) = self.stats.get(entity) else {
            return radius;
        };
        let flat = bota_core::widened(radius, stats.aoe_bonus);
        if stats.aoe_pct <= 0 {
            return flat;
        }
        // An integer geometry consumer rounds once, after flat and percent
        // bonuses. Keep the wide integer range of this API.
        let unit = i64::from(Fixed::ONE.raw);
        let flat_raw = i64::from(flat) * unit + i64::from(stats.aoe_bonus_fraction.raw);
        let scaled = i128::from(flat_raw) * (100 + i128::from(stats.aoe_pct));
        (scaled / i128::from(100 * unit)).clamp(0, i128::from(i32::MAX)) as i32
    }

    /// One of an entity's radii, `radius` world units, as its AoE bonus widens it: a radius its
    /// script marks `affected_by_aoe_increase` ([`bota_core::is_aoe_value`], an item's
    /// [`ItemData::aoe`](bota_core::ItemData::aoe)).
    pub(crate) fn widened_of(&self, entity: Entity, radius: i32) -> Fixed {
        let Some(stats) = self.stats.get(entity) else {
            return rules::units(radius);
        };
        if stats.aoe_bonus_fraction == Fixed::ZERO {
            return rules::units(self.widened_units_of(entity, radius));
        }
        let flat = rules::units(bota_core::widened(radius, stats.aoe_bonus));
        (flat + stats.aoe_bonus_fraction).scale_pct(100 + stats.aoe_pct.max(0))
    }

    /// Whether no attack reaches an entity: an ethereal one (Dota's Ghost
    /// Form: "cannot attack or be attacked"), whether the attack is an
    /// enemy's or an ally's.
    pub fn attack_immune(&self, entity: Entity) -> bool {
        self.stats.get(entity).is_some_and(|stats| stats.ethereal)
    }

    /// Whether an entity is muted: it uses no item.
    pub fn muted(&self, entity: Entity) -> bool {
        self.wears_state(entity, ModifierKind::mutes)
    }

    /// Whether an entity wears an active, unsuppressed modifier of a kind `state` holds for.
    fn wears_state(&self, entity: Entity, state: fn(ModifierKind) -> bool) -> bool {
        self.working_modifiers(entity).any(|held| state(held.kind))
    }

    /// Whether `entity` is broken (passives disabled).
    pub fn broken(&self, entity: Entity) -> bool {
        self.modifiers
            .get(entity)
            .is_some_and(crate::game::has_break)
    }

    /// Whether `unit` is currently Broken and `ability` is breakable per its [`bota_core::AbilityDef`].
    #[must_use]
    pub fn is_passive_broken(&self, unit: Entity, ability: AbilityId) -> bool {
        self.broken(unit) && bota_core::ability_def(ability).is_some_and(|def| def.breakable)
    }

    /// Whether a modifier on a unit is disabled: [`disabled_in`].
    pub fn disabled(&self, held: &Modifier) -> bool {
        disabled_in(&self.modifiers, held)
    }

    /// Whether an entity is feared: it runs from whoever put the fear on,
    /// and neither swings nor casts until it lifts.
    pub fn feared(&self, entity: Entity) -> bool {
        self.wears_state(entity, ModifierKind::fears)
    }

    /// Whether this entity's seat explicitly suppresses idle/hold auto-attack acquisition
    /// (created dummy hero or test-harness `no_auto_attack`).
    pub fn seat_auto_attack_disabled(&self, entity: Entity) -> bool {
        self.seats
            .iter()
            .any(|seat| (seat.created || seat.no_auto_attack) && seat.unit == Some(entity))
    }

    /// Whether an entity wears what keeps it from taking anybody on of its
    /// own accord ([`ModifierKind::disables_auto_attack`]).
    pub fn auto_attack_disabled(&self, entity: Entity) -> bool {
        self.demo_shared.contains(entity)
            || self.seat_auto_attack_disabled(entity)
            || self
                .modifiers
                .get(entity)
                .is_some_and(|on_it| on_it.active().any(|held| held.kind.disables_auto_attack()))
    }

    /// Whoever a feared entity runs from, while that one is still known.
    pub fn flees_from(&self, entity: Entity) -> Option<Entity> {
        self.working_modifiers(entity)
            .filter(|held| held.kind.fears())
            .find_map(|held| held.source)
    }

    /// Whoever is currently taunting `entity`, if that taunter is still alive and targetable.
    pub fn taunted_by(&self, entity: Entity) -> Option<Entity> {
        let immune = self.is_debuff_immune(entity);
        self.modifiers
            .get(entity)?
            .active()
            .find_map(|held| self.taunt_source(held, immune))
    }

    pub(crate) fn kind_taunts(kind: ModifierKind) -> bool {
        kind_taunts(kind)
    }

    pub(crate) fn taunt_source(&self, held: &Modifier, immune: bool) -> Option<Entity> {
        if !bota_core::control::is_taunt_effect(held.kind.effect_id())
            || !kind_taunts(held.kind)
            || crate::game::modifier_suppressed_by_immunity(held, immune)
        {
            return None;
        }
        held.source.filter(|&taunter| {
            self.alive(taunter)
                && !self.is_out_of_world(taunter)
                && !self.stats.get(taunter).is_some_and(|s| s.invulnerable)
        })
    }

    /// Whether `entity` is currently taunted (forced to attack its taunter, cannot issue manual orders).
    pub fn taunted(&self, entity: Entity) -> bool {
        self.taunted_by(entity).is_some()
    }

    /// The [`StatusFlags::CONTROLS`] one modifier holds on its bearer this tick: what each of
    /// [`World::held`], [`World::feared`], [`World::silenced`], [`World::rooted`],
    /// [`World::disarmed`], [`World::muted`], [`World::hexed`], [`World::broken`],
    /// [`World::taunted`] and [`World::leashed`] reads of this modifier, so that a control is
    /// told on exactly the effects that cause it. A hostile debuff `bearer_immune` keeps dormant
    /// holds nothing: its timer runs and nothing else of it does.
    pub(crate) fn held_controls(&self, held: &Modifier, bearer_immune: bool) -> u32 {
        use bota_core::Control;
        use bota_proto::StatusFlags as Flag;
        if held.ticks_left == Some(0)
            || crate::game::modifier_suppressed_by_immunity(held, bearer_immune)
        {
            return 0;
        }
        let kind = held.kind;
        let control = |control| kind.controls(control);
        [
            (
                kind.statuses() & Flag::STUNNED != 0
                    || control(Control::Stun)
                    || bota_core::control::is_grip_effect(kind.effect_id()),
                Flag::STUNNED,
            ),
            (
                kind.statuses() & Flag::FEARED != 0 || kind.fears(),
                Flag::FEARED,
            ),
            (control(Control::Silence), Flag::SILENCED),
            (control(Control::Root), Flag::ROOTED),
            (control(Control::Disarm), Flag::DISARMED),
            (kind.mutes(), Flag::MUTED),
            (kind.hexes(), Flag::HEXED),
            (kind.breaks(), Flag::BROKEN),
            (
                self.taunt_source(held, bearer_immune).is_some(),
                Flag::TAUNTED,
            ),
            (held.is_leashed(), Flag::LEASHED),
        ]
        .into_iter()
        .filter(|&(holds, _)| holds)
        .fold(0, |bits, (_, flag)| bits | flag)
    }

    /// Reusable forced-attack taunt: cancels ongoing casts/channels, clears pending casts,
    /// applies `ModifierKind::Taunted`, and locks attack target onto `taunter`.
    pub(crate) fn apply_taunt(
        &mut self,
        taunter: Entity,
        victim: Entity,
        inflictor: Inflictor,
        effect: bota_proto::EffectId,
        duration_ticks: u32,
    ) {
        debug_assert!(bota_core::control::is_taunt_effect(effect));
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

    /// Whether an entity wears an active modifier of exactly this kind.
    pub(crate) fn wears(&self, entity: Entity, kind: ModifierKind) -> bool {
        self.modifiers
            .get(entity)
            .is_some_and(|on_it| on_it.active().any(|held| held.kind == kind))
    }

    /// Applies a modifier with its normal timer and immunity rules.
    pub fn put_modifier(
        &mut self,
        target: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
    ) {
        self.apply_modifier(
            ApplyCtx {
                target,
                resistance: SrRule::Apply,
                immunity: BkbRule::Dormant,
            },
            modifier,
        );
    }

    /// Puts a modifier on and settles the recipient for consumers in the current phase.
    pub(super) fn put_stat_modifier(
        &mut self,
        target: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
    ) {
        self.put_modifier(target, modifier);
        self.ensure_stats(target);
    }

    /// [`put_stat_modifier`](Self::put_stat_modifier) for an aura that puts the
    /// same modifier on every tick a unit stays in range.
    pub(crate) fn renew_or_put_stat_modifier(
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
        if (bota_core::effect_def(modifier.kind.effect_id()).is_some_and(|def| {
            def.caster_vision > 0
                || def.true_sight_target
                || def.audience == bota_core::EffectAudience::CasterSide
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
            modifier.ticks_left = modifier.ticks_left.map(scale);
            modifier.ticks_total = modifier.ticks_total.map(scale);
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
    /// [`apply_modifier`](Self::apply_modifier) of `fresh` would leave it,
    /// without storing it again: an aura's modifier unchanged but for its
    /// timer. A timer is no stat input, so the target is not re-derived every
    /// tick it stays in range. False when there is nothing to renew, and the
    /// caller applies `fresh` as usual.
    pub(super) fn renew_held_modifier(&mut self, ctx: ApplyCtx, fresh: Modifier) -> bool {
        self.renew_modifier_input(ctx, &fresh.into())
    }

    fn renew_modifier_input(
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

    pub(crate) fn apply_modifier(
        &mut self,
        ctx: ApplyCtx,
        input: impl Into<crate::game::ModifierWithExtra>,
    ) {
        let mut input = input.into();
        let mut modifier = input.modifier;
        let on = ctx.target;
        if self.modifiers.get(on).is_none()
            || (matches!(modifier.kind, ModifierKind::ItemBuff { .. })
                && checked_item_modifier(modifier.kind).is_none())
        {
            return;
        }
        if modifier.explicit_allegiance().is_none() && modifier.dynamic_allegiance() {
            modifier = modifier.with_allegiance(
                if modifier.source.is_some_and(|source| self.foes(source, on)) {
                    ModifierAllegiance::Hostile
                } else {
                    ModifierAllegiance::Friendly
                },
            );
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
            && modifier.kind.controls(bota_core::Control::Stun)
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

    pub(super) fn adjust_modifier_duration(&self, on: Entity, modifier: &mut Modifier) {
        if modifier.fixed_duration() {
            return;
        }
        if let Some(ticks) = modifier.ticks_left {
            let mut ticks = ticks;
            if !modifier.is_hostile()
                && let Some(src) = modifier.source
                && self.team.get(src) == self.team.get(on)
            {
                let amp_pct = self.encore_buff_amp_pct(src) + self.curiosity_buff_amp_pct(src);
                if amp_pct > 0 {
                    ticks = ((u64::from(ticks) * (100 + amp_pct as u64)) / 100).max(1) as u32;
                    if let Some(total) = modifier.ticks_total {
                        modifier.ticks_total =
                            Some(((u64::from(total) * (100 + amp_pct as u64)) / 100).max(1) as u32);
                    }
                }
            }
            if !modifier.is_hostile()
                || modifier.ignore_sr()
                || !shortened_by_resistance(modifier.kind)
            {
                modifier.ticks_left = Some(ticks);
                return;
            }
            let mut amp = modifier
                .source
                .and_then(|s| self.stats.get(s))
                .map_or(0, |st| st.debuff_amp_pct);
            if self.item_wave_c.reflecting && modifier.source != Some(on) {
                amp += i32::from(self.item_wave_c.reflect_debuff_amp_pct);
            }
            let terror = modifier
                .source
                .filter(|&source| source != on)
                .map_or(0, |source| self.terror_resistance_bp(on, source));
            let mut adjusted = resisted_with_terror(self.stats.get(on), ticks, amp, terror);
            if let Some(src) = modifier.source.filter(|&source| source != on) {
                let prickly_milli = self.prickly_amp_milli(src, on);
                if prickly_milli > 0 {
                    adjusted = ((u64::from(adjusted) * u64::from(100_000 + prickly_milli as u32)
                        + 50_000)
                        / 100_000)
                        .clamp(1, u64::from(u32::MAX)) as u32;
                }
            }
            if adjusted < ticks {
                compress_dot_period(modifier, ticks, adjusted);
            }
            modifier.ticks_left = Some(adjusted);
        }
    }

    /// Stores an admitted modifier after its timer and immunity rules have
    /// been resolved, and credits effective harmful participation.
    fn store_modifier(&mut self, on: Entity, mut input: crate::game::ModifierWithExtra) {
        let modifier = input.modifier;
        if let Some(steal) =
            checked_item_modifier(modifier.kind).and_then(|template| template.movement_steal)
        {
            input.extra.cached_radius = Some(
                self.widened_of(modifier.source.unwrap_or(on), steal.radius)
                    .to_int(),
            );
        }
        self.note_effective_modifier_hostility(on, &modifier);
        let mut changes = super::restoration::Changes::of(self.modifiers.get(on));
        changes.note(modifier.kind);
        let mut replaced = Vec::new();
        let displaced = self.modifiers.put_with_replaced(on, input, &mut replaced);
        // Read the stored instance, whose periodic phase may have survived a refresh.
        let immediate = if modifier.tick_schedule().phase() == bota_core::TickPhase::Immediate
            && matches!(
                modifier.kind,
                ModifierKind::Periodic { .. } | ModifierKind::SoulDamage { .. }
            ) {
            self.modifiers.get(on).and_then(|held| {
                held.active()
                    .find(|held| {
                        held.kind == modifier.kind
                            && held.source == modifier.source
                            && held.inflictor == modifier.inflictor
                    })
                    .copied()
            })
        } else {
            None
        };
        for mut old in replaced.into_iter().chain(displaced) {
            self.deduct_temp_mana(on, &old);
            self.remove_glaives_partner(on, &old);
            if let ModifierKind::Barrier {
                effect: bota_proto::EffectId::REACTIVE_ARMOR_BOMB,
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
        self.refresh_restoration(on, changes);
        // A hostile cast can land without damage (for example Soulbind). Aura renewals
        // use the separate timer-refresh path and do not count as new cast landings.
        if let (Some(caster), Some(Inflictor::Ability(ability))) =
            (modifier.source, modifier.inflictor)
            && self.effective_hostile_modifier(on, &modifier)
            && self.modifiers.get(on).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind.effect_id() == modifier.kind.effect_id()
                        && held.source == modifier.source
                        && held.inflictor == modifier.inflictor
                })
            })
        {
            self.on_hostile_ability_modifier_applied(caster, on, ability);
        }
        if let Some(held) = immediate {
            match held.kind {
                ModifierKind::Periodic { .. } => self.fire_periodic_beat(on, &held),
                ModifierKind::SoulDamage { .. } => self.tick_soul_damage(on, held),
                _ => unreachable!("only periodic or soul damage can take this admission beat"),
            }
        }
    }

    pub fn take_modifier(&mut self, on: Entity, like: ModifierKind, source: Option<Entity>) {
        let effect = like.effect_id();
        self.remove_modifiers_where(on, RemovalReason::Removed, |held| {
            held.kind.same_kind(like) && held.kind.effect_id() == effect && held.source == source
        });
    }

    /// Shorthand for applying an ability-sourced modifier to `on`.
    pub(crate) fn apply_ability_mod(
        &mut self,
        on: Entity,
        kind: impl crate::game::AbilityModifier,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) {
        self.put_modifier(on, kind.input(source, ability, ticks));
    }

    /// Applies an ability modifier and settles its recipient in the current phase.
    pub(super) fn apply_ability_stat_mod(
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

    /// Removes matching modifiers and settles their recipient in the current phase.
    pub(super) fn remove_stat_modifiers_where(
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
        effect: bota_proto::EffectId,
        dispel: bota_core::Dispel,
        add: u16,
        max_stacks: u16,
        per_stack: bota_core::StatDelta,
        duration_ticks: Option<u32>,
    ) -> u16 {
        let cap = max_stacks.max(1);
        let per_source = bota_core::effect_def(effect).is_some_and(|e| e.per_source);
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
        let kind = ModifierKind::Stacks {
            effect,
            dispel,
            stacks: new_stacks,
            max_stacks: cap,
            per_stack,
        };
        self.put_stat_modifier(unit, Modifier::new(kind, source, inflictor, duration_ticks));
        new_stacks
    }

    /// Whether effects on this body prevent direct targeting.
    pub fn is_untargetable(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|modifiers| {
            modifiers.active().any(|held| {
                matches!(
                    held.kind,
                    ModifierKind::StatMod { flags, .. }
                        | ModifierKind::Periodic { flags, .. }
                        if flags.has(bota_core::ModFlags::UNTARGETABLE)
                ) && !self.disabled(held)
            })
        })
    }

    /// Whether `unit` is currently banished out of the world (`Swallowed`, `StormboltHide`,
    /// `VoodooSwitcheroo`, `DeathSeekerHide`, `MantaPhase`, `TricksOfTheTradePhase`).
    pub(crate) fn is_out_of_world(&self, unit: Entity) -> bool {
        self.stats.get(unit).is_some_and(|s| s.out_of_world)
    }

    /// Whether `unit` is currently lifted in a Cyclone (Eul's Scepter or Wind Waker).
    pub(crate) fn is_cycloned(&self, unit: Entity) -> bool {
        self.stats.get(unit).is_some_and(|s| s.cyclone)
    }

    /// Applies a basic enemy dispel (`Dispel::Buffs`, `DispelPower::Basic`) to `target`
    /// unless dead or non-cyclone-invulnerable, refreshing stats immediately.
    /// Allows enemy basic dispels to land on Cycloned targets (Dota 7.42).
    #[allow(dead_code)]
    pub(crate) fn dispel_enemy(&mut self, target: Entity) -> bool {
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
    pub(crate) fn is_spell_blocked(&self, unit: Entity, pierces_immunity: bool) -> bool {
        self.is_spell_blocked_ext(unit, pierces_immunity, false)
    }

    /// Like [`Self::is_spell_blocked`], except `dispels_cyclone` permits enemy dispels
    /// (e.g. Nullifier / basic dispel) to target and dispel a Cycloned enemy (Dota 7.42).
    pub(crate) fn is_spell_blocked_ext(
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
                        && self.kind.get(unit) == Some(&bota_proto::UnitKind::Courier))
            })
    }

    /// Queues a plain ability spell hit on `target`.
    pub(crate) fn push_spell_hit(
        &mut self,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: i32,
        kind: DamageKind,
        damage_amp_bp: i32,
    ) {
        self.push_hit_with_amp(
            source,
            target,
            amount,
            kind,
            damage_amp_bp,
            Some(Inflictor::Ability(ability)),
        );
    }

    /// Queues a plain ability hit while retaining fractional spell damage.
    pub(super) fn push_spell_damage(
        &mut self,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: Damage,
        kind: DamageKind,
        amp: i32,
    ) {
        self.push_damage_with_amp(
            source,
            target,
            amount,
            kind,
            amp,
            Some(Inflictor::Ability(ability)),
        );
    }

    /// Queues a spell hit attributed to an item on `target` (no-op when `amount <= 0`).
    pub(crate) fn push_item_spell_hit(
        &mut self,
        source: Entity,
        item: ItemId,
        target: Entity,
        amount: i32,
        kind: DamageKind,
        damage_amp_bp: i32,
    ) {
        if amount <= 0 {
            return;
        }
        self.push_hit_with_amp(
            Some(source),
            target,
            amount,
            kind,
            damage_amp_bp,
            Some(Inflictor::Item(item)),
        );
    }

    /// Deals one periodic spell-damage beat on `target` if `amount > 0` and `target` is not
    /// spell-blocked.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn deal_periodic_spell_damage(
        &mut self,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        target: Entity,
        amount: i32,
        kind: DamageKind,
        damage_amp_bp: i32,
        pierces_immunity: bool,
    ) {
        if amount <= 0 || self.is_spell_blocked(target, pierces_immunity) {
            return;
        }
        let hit = crate::game::Hit::spell(source, inflictor, target, amount, kind, damage_amp_bp);
        self.hits.push_back(if pierces_immunity {
            hit.with_pierces_immunity(true)
        } else {
            hit
        });
    }

    /// Queues a Debuff-Immunity-piercing ability spell hit on `target` (e.g. Meat Hook,
    /// Counter Helix, Culling Blade, Sonic Wave).
    pub(crate) fn push_piercing_spell_hit(
        &mut self,
        source: Option<Entity>,
        ability: AbilityId,
        target: Entity,
        amount: i32,
        kind: DamageKind,
        damage_amp_bp: i32,
    ) {
        self.hits.push_back(
            crate::game::Hit::spell(
                source,
                Some(Inflictor::Ability(ability)),
                target,
                amount,
                kind,
                damage_amp_bp,
            )
            .with_pierces_immunity(true),
        );
    }

    /// Triggers Linken's / Spell Block on `target` against `source_team`; returns `true` if absorbed.
    pub(crate) fn try_spell_block(&mut self, target: Entity, source_team: Team) -> bool {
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
    pub(crate) fn apply_hex(
        &mut self,
        caster: Entity,
        victim: Entity,
        inflictor: Inflictor,
        effect: bota_proto::EffectId,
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

    pub(super) fn apply_hex_kind(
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
    pub(crate) fn destroy_illusion_on_spell(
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
        let hit = crate::game::Hit::spell(
            Some(caster),
            Some(inflictor),
            illusion,
            amt,
            DamageKind::Pure,
            rules::NOMINAL_BP,
        );
        self.hits.push_back(hit.with_removal(true));
        true
    }

    /// Resolves and validates a unit target for an ability cast; returns `(target, is_ally)`.
    pub(crate) fn resolve_ability_unit_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: bota_proto::Target,
        range: Option<i32>,
        pierces_immunity: bool,
    ) -> Option<(Entity, bool)> {
        let bota_proto::Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        let (side, t_side, kind, def) = (
            self.team.get(caster).copied()?,
            self.team.get(on).copied()?,
            self.kind.get(on).copied()?,
            bota_core::ability_def(ability)?,
        );
        let ally = t_side == side;
        let redirected = self.planar_redirect == Some((caster, ability));
        if (!redirected && ally && on != caster && self.blocks_ally_targeting(on))
            || (!self.unrestricted_cast_target() && !self.can_see_of(caster, on))
            || (!redirected && !def.targets.takes(kind, ally))
            || self.is_spell_blocked(on, pierces_immunity || ally)
        {
            return None;
        }
        if !self.item_wave_c.reflecting
            && let Some(r) = range
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, r) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        Some((on, ally))
    }

    /// Spends up to `amount` of a unit's own mana and answers what it paid: never more than the
    /// pool holds. Temporary mana goes first, so what was paid comes off any Soul Ring grant
    /// and the grant's lapse takes back only what is left of it. Every voluntary cost and
    /// upkeep pays through here; a hostile drain does not ([`World::drain_mana`]).
    pub(crate) fn spend_mana(&mut self, entity: Entity, amount: Fixed) -> Fixed {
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
        let fractions = &mut self.item_wave_c.temp_mana_fractions;
        let at = fractions.binary_search_by_key(&entity, |&(unit, _)| unit);
        let total = spent + at.map_or(Fixed::ZERO, |index| fractions[index].1);
        let whole = total.to_int();
        let rest = total - Fixed::from_int(whole);
        let granted = self.consume_temp_mana(entity, whole);
        let fractions = &mut self.item_wave_c.temp_mana_fractions;
        match at {
            Ok(index) if granted && rest > Fixed::ZERO => fractions[index].1 = rest,
            Ok(index) => {
                fractions.remove(index);
            }
            Err(index) if granted && rest > Fixed::ZERO => fractions.insert(index, (entity, rest)),
            Err(_) => {}
        }
    }

    /// Reduces any active temporary bonus mana (Soul Ring) by `spent` whole units of mana
    /// consumed; answers whether any of a grant is left. A unit with no grant is left
    /// untouched, its modifiers not marked changed.
    pub(crate) fn consume_temp_mana(&mut self, entity: Entity, mut spent: i32) -> bool {
        let granting = |held: &Modifier| {
            held.ticks_left != Some(0)
                && matches!(held.kind, ModifierKind::ItemBuff { amount, .. } if amount > 0)
                && checked_item_modifier(held.kind).is_some_and(|template| template.temp_mana > 0)
        };
        let granted = self
            .modifiers
            .get(entity)
            .is_some_and(|on_it| on_it.0.iter().any(granting));
        if !granted || spent <= 0 {
            return granted;
        }
        let Some(on_it) = self.modifiers.get_mut(entity) else {
            return false;
        };
        let mut left = false;
        for held in on_it.0.iter_mut().filter(|held| granting(held)) {
            if let ModifierKind::ItemBuff { ref mut amount, .. } = held.kind {
                let used = spent.clamp(0, *amount);
                *amount -= used;
                spent -= used;
                left |= *amount > 0;
            }
        }
        left
    }

    /// New item callbacks due at natural expiry run before their records are removed.
    pub(crate) fn tick_expiring_item_intervals(&mut self, entity: Entity) {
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
            && elapsed.is_multiple_of(period)
            && amount > 0
        {
            if let Some(on_it) = self.modifiers.get_mut(entity) {
                for held in &mut on_it.0 {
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
            && elapsed.is_multiple_of(steal.period)
            && let Some(radius) = radius
        {
            self.steal_movement(entity, item, steal, radius);
        }
        if template.continuous_dispel
            && elapsed.is_multiple_of(6)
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
            && elapsed.is_multiple_of(pulse.period)
        {
            self.tick_item_pulse(entity, amount, modifier, pulse);
        }
    }

    fn tick_item_burn_end(
        &mut self,
        entity: Entity,
        item: bota_proto::ItemId,
        index: u8,
        amount: i32,
        modifier: crate::game::Modifier,
        template: bota_core::ItemModifier,
    ) {
        if let Some(on_it) = self.modifiers.get_mut(entity) {
            for held in &mut on_it.0 {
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
                let amp_bp = self.outgoing_spell_amp_bp(modifier.source, DamageKind::Magical);
                self.hits.push_back(crate::game::Hit::spell_fixed(
                    modifier.source,
                    Some(Inflictor::Item(item)),
                    entity,
                    burst,
                    DamageKind::Magical,
                    amp_bp,
                ));
            }
        }
    }

    fn tick_item_pulse(
        &mut self,
        entity: Entity,
        amount: i32,
        modifier: crate::game::Modifier,
        pulse: bota_core::DamagePulse,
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

    /// Does every modifier's work for the tick: what burns takes health on
    /// the beat, a Blood Grenade's debuff on every whole second of its own,
    /// and the rot puts its burn and slow on everything standing in it.
    /// Their time runs down in [`World::tick_gear`].
    ///
    /// A burn that is not lethal stops one short of the last point.
    pub fn tick_modifiers(&mut self) {
        let on_beat = self.tick.is_multiple_of(rules::BURN_PERIOD_TICKS);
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
                    ModifierKind::EarthSpikeStun {
                        damage,
                        damage_amp_bp,
                        land_at,
                    } if damage > 0 && (self.tick >= land_at || modifier.ticks_left == Some(1)) => {
                        self.land_earth_spike_damage(
                            entity,
                            modifier.source,
                            damage,
                            damage_amp_bp,
                            land_at,
                        );
                    }
                    ModifierKind::RavageStun {
                        damage,
                        damage_amp_bp,
                        land_at,
                    } if damage > 0 && (self.tick >= land_at || modifier.ticks_left == Some(1)) => {
                        self.land_ravage_damage(
                            entity,
                            modifier.source,
                            damage,
                            damage_amp_bp,
                            land_at,
                        );
                    }
                    ModifierKind::FingerOfDeathDelay {
                        damage,
                        damage_amp_bp,
                        splash_radius,
                        grace_ticks,
                    } if modifier.ticks_left == Some(1) => {
                        self.resolve_finger_of_death(
                            entity,
                            modifier.source,
                            damage,
                            damage_amp_bp,
                            splash_radius,
                            grace_ticks,
                        );
                    }
                    ModifierKind::ShadowStrike { .. } => {
                        self.tick_shadow_strike(entity, modifier);
                    }
                    ModifierKind::BattleHunger {
                        tick_damage,
                        since,
                        damage_amp_bp,
                        ..
                    } => {
                        let elapsed = self.tick.saturating_sub(since);
                        if elapsed > 0
                            && elapsed.is_multiple_of(rules::BATTLE_HUNGER_INTERVAL_TICKS)
                            && self.alive(entity)
                            && tick_damage > 0
                        {
                            self.push_spell_hit(
                                modifier.source,
                                AbilityId::BATTLE_HUNGER,
                                entity,
                                tick_damage,
                                DamageKind::Pure,
                                damage_amp_bp,
                            );
                        }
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
                    ModifierKind::RocketBarrage {
                        since,
                        damage,
                        damage_amp_bp,
                        ..
                    } => {
                        self.tick_rocket_barrage(entity, since, damage, damage_amp_bp);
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
                        damage_amp_bp,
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
                                let dmg = bota_core::sonic_wave_tick_damage(
                                    total_damage,
                                    u32::from(beat),
                                    u32::from(total_beats),
                                );
                                self.push_sonic_wave_tick(
                                    modifier.source,
                                    entity,
                                    dmg,
                                    damage_amp_bp,
                                );
                                beat += 1;
                            }
                            if let Some(on_it) = self.modifiers.get_mut(entity) {
                                for held_mod in on_it.0.iter_mut() {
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
                                for held_mod in on_it.0.iter_mut() {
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
                                false,
                            );
                        }
                    }
                    ModifierKind::Rot { level, since } => self.rot(entity, level, since),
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
                            for held in on_it.0.iter_mut() {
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
                            let per_tick = bota_proto::Fixed {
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
                    ModifierKind::Frostbite { .. } => self.tick_frostbite(entity, modifier),
                    ModifierKind::FreezingField { .. } => {
                        self.tick_freezing_field(entity, modifier)
                    }
                    ModifierKind::CrystalCloneStatue { .. } if modifier.ticks_left == Some(1) => {
                        self.shatter_crystal_clone(entity);
                        self.discard(entity);
                    }
                    ModifierKind::Malefice {
                        since,
                        interval_ticks,
                        ..
                    } if self.tick > since
                        && (self.tick - since).is_multiple_of(u32::from(interval_ticks.max(1)))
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
            }
        }
        assert!(held.is_empty());
        self.modifier_scratch = held;
        self.recycle_entity_snapshot(entities);
    }

    /// One tick of a rot switched on at `since`: it burns its owner, never to
    /// death, at `since` and every [`rules::ROT_TICK_TICKS`] after, and lays
    /// itself on every enemy hero and basic unit standing in it, burning each
    /// from the tick it was laid on, on the same rhythm, while it stands there
    /// (Liquipedia, *Pudge*: "starting immediately upon debuff application").
    ///
    /// What it lays is handed out afresh every tick for its linger, so what
    /// walks out of it, or is left by its switching off, stays slowed that
    /// long, unburned. A rot whose owner is dead goes out.
    pub(crate) fn rot(&mut self, owner: Entity, level: u8, since: u32) {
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
            .int();
        let slow_pct = u8::try_from(slow.clamp(0, 100)).expect("a percent");
        let scepter = self.has_scepter(owner);
        let beat = rot_beat(level, scepter);
        let regen_cut_pct = if scepter {
            rules::ROT_SCEPTER_REGEN_REDUCTION_PCT
        } else {
            0
        };
        if (self.tick - since).is_multiple_of(rules::ROT_TICK_TICKS) && self.above_last_point(owner)
        {
            self.push_sparing(None, owner, beat, DamageKind::Magical, with, false);
        }
        let base_radius = rules::ROT_RADIUS
            + if scepter {
                rules::ROT_SCEPTER_RADIUS_BONUS
            } else {
                0
            };
        let reach = self.widened_of(owner, base_radius);
        for other in self.entities.iter().collect::<Vec<_>>() {
            if other == owner || !self.alive(other) || self.hull.get(other).is_none() {
                continue;
            }
            // Dota's heroes and basic units: never a building or a ward.
            if !self
                .kind
                .get(other)
                .is_some_and(|&kind| kind_def(kind).struck_by_area_spells)
            {
                continue;
            }
            if !self.pos(other).is_some_and(|pos| pos.within(at, reach)) {
                continue;
            }
            if self.team.get(other).copied() != Some(side)
                && self.spell_reaches(AbilityId::ROT, other)
            {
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
                if (self.tick - laid).is_multiple_of(rules::ROT_TICK_TICKS) {
                    self.push_hit(Some(owner), other, beat, DamageKind::Magical, with);
                }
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
    pub(super) fn above_last_point(&self, entity: Entity) -> bool {
        self.health
            .get(entity)
            .is_some_and(|health| health.hp.to_int() > 1)
    }

    /// A landed attack breaks only passives in the working inventory (respecting `threshold` on incoming hits).
    fn break_attack_passives(&mut self, unit: Entity, incoming_damage: Option<Fixed>) {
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
                if let Some(passive) = item_def(stack.id).and_then(|def| def.attack_break)
                    && incoming_damage.is_none_or(|dmg| dmg >= Fixed::from_int(passive.threshold))
                {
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
                self.break_attack_passives(blow.target, Some(blow.health_lost));
                if self.kind.get(blow.target) == Some(&bota_proto::UnitKind::Hero)
                    && let Some(source) = blow.source
                {
                    self.break_attack_passives(source, None);
                }
            }
            if blow.reported_damage() > 0
                && blow.source.is_some_and(|source| {
                    source != blow.target
                        && (self.owner.contains(source)
                            || self.kind.get(source) == Some(&bota_proto::UnitKind::Roshan))
                })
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
            if let Some(bag) = self.inventory.get_mut(blow.target) {
                for stack in bag.every_stack_mut() {
                    let Some(def) = item_def(stack.id) else {
                        continue;
                    };
                    stack.damage_mute = stack.damage_mute.max(def.breaks_on_damage);
                }
            }
        }
    }
}

/// Whether removing `kind` changes its wearer's maximum health pool or temporary mana cap
/// and therefore needs an immediate `faded_health_floor` stat refresh.
fn modifies_health_or_temp_mana(kind: ModifierKind, buff: Option<(bota_core::Buff, u8)>) -> bool {
    matches!(
        kind,
        ModifierKind::UnholyStrength { .. }
            | ModifierKind::Dominated { .. }
            | ModifierKind::EssenceShiftDebuff
            | ModifierKind::FleshHeap { .. }
            | ModifierKind::Counter {
                effect: bota_proto::EffectId::TIDEHUNTER_LEVIATHANS_CATCH,
                ..
            }
    ) || matches!(kind, ModifierKind::StatMod { delta, .. } if delta.str_tenths != 0)
        || matches!(
                kind,
                ModifierKind::StatMod { effect, .. } | ModifierKind::Periodic { effect, .. }
                    if matches!(
                        effect,
                        bota_proto::EffectId::FLESH_GOLEM
                            | bota_proto::EffectId::SHAPESHIFT
                            | bota_proto::EffectId::WOLF_BITE
                    )
        )
        || matches!(
            kind,
            ModifierKind::Stacks { per_stack, .. }
                if per_stack.str_tenths != 0
        )
        || buff.is_some_and(|(buff, level)| buff.get(bota_core::Stat::MaxHpPct, level) != 0)
        || checked_item_modifier(kind).is_some_and(|template| template.temp_mana > 0)
}
