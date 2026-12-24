//! Chen (`npc_dota_hero_chen`): Penitence, Holy Persuasion and the Anoint of its converts,
//! Divine Favor, the innate Zealot, and Hand of God.

use dotaoss_core::heroes::chen::data::{
    CHEN_DIVINE_FAVOR_V, CHEN_HAND_OF_GOD_V, CHEN_HOLY_PERSUASION, CHEN_HOLY_PERSUASION_V,
    CHEN_MARTYRDOM_V, CHEN_PENITENCE_V, CHEN_ZEALOT_V,
};
use dotaoss_core::heroes::chen::{CHEN_ZEALOT_UNIT, RENEWED_BUFF_TICKS};
use dotaoss_core::{
    Damage, DeltaModifier, GoldRange, ModFlags, ModifierKind, StatDelta, UnitDef, clamp_to_map,
    rules, ticks_of_ms,
};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, Period, Target, Team, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::Entity;
use crate::game::{
    AbilityState, AnointedZealot, ChenRecall, CooldownAdjust, DispelPower, GoldPool, HudSlots,
    MAX_CHEN_PENDING, Modifier, PersuasionSpec, RemovalReason, SlotProvenance, TrackingPayload,
    TrackingProjectile, World, ZealotTemplate, level_of,
};

/// Where Zealot raises the Anointed Zealot, beside Chen.
const ZEALOT_OFFSET: (i32, i32) = (120, 0);

/// The lane creeps an Anointed Zealot can be, by the index its template names.
pub(crate) const LANE_ZEALOTS: [&UnitDef; 12] = [
    &dotaoss_core::MELEE_CREEP,
    &dotaoss_core::RANGED_CREEP,
    &dotaoss_core::SIEGE_CREEP,
    &dotaoss_core::FLAGBEARER_CREEP,
    &dotaoss_core::SUPER_MELEE_CREEP,
    &dotaoss_core::SUPER_RANGED_CREEP,
    &dotaoss_core::SUPER_SIEGE_CREEP,
    &dotaoss_core::SUPER_FLAGBEARER_CREEP,
    &dotaoss_core::MEGA_MELEE_CREEP,
    &dotaoss_core::MEGA_RANGED_CREEP,
    &dotaoss_core::MEGA_SIEGE_CREEP,
    &dotaoss_core::MEGA_FLAGBEARER_CREEP,
];

impl World {
    /// Q: a pure-damage projectile whose debuff slows its target and quickens allied attacks on it.
    pub(crate) fn cast_penitence(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, AbilityId::PENITENCE, target, None, false)
        else {
            return false;
        };
        let debuff = ModifierKind::stat_mod(
            EffectId::PENITENCE,
            self.laid_stat(EffectId::PENITENCE, caster, level).delta,
            ModFlags::NONE,
        );
        self.spawn_spell_projectile(
            caster,
            cast.target,
            AbilityId::PENITENCE,
            self.lv_int(caster, &CHEN_PENITENCE_V.speed, level),
            true,
            self.lv_int(caster, &CHEN_PENITENCE_V.damage, level),
            DamageKind::Pure,
            0,
            Some(debuff),
            self.lv_ticks(caster, &CHEN_PENITENCE_V.duration, level),
            0,
            false,
            true,
        );
        true
    }

    /// Gives every ally of the Penitence caster attacking a penitent unit the bonus attack speed.
    fn tick_penitence(&mut self) {
        let penitent: Vec<(Entity, Entity)> = self
            .modifiers
            .iter()
            .filter_map(|(unit, held)| {
                let source = held
                    .active()
                    .find(|held| held.kind.effect_id() == EffectId::PENITENCE)?
                    .source?;
                Some((unit, source))
            })
            .collect();
        for (victim, caster) in penitent {
            let Some(&side) = self.team.get(caster) else {
                continue;
            };
            let level = level_of(self, caster, AbilityId::PENITENCE);
            let bonus = ModifierKind::stat_mod(
                EffectId::PENITENCE_ATTACK_SPEED,
                self.laid_stat(EffectId::PENITENCE_ATTACK_SPEED, caster, level)
                    .delta,
                ModFlags::NONE,
            );
            let attackers: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&unit| {
                    self.target_of(unit) == Some(victim)
                        && self.team.get(unit) == Some(&side)
                        && self.alive(unit)
                })
                .collect();
            for attacker in attackers {
                self.hold_chen_buff(
                    attacker,
                    caster,
                    AbilityId::PENITENCE,
                    bonus,
                    RENEWED_BUFF_TICKS,
                );
            }
        }
    }

    /// Refreshes a buff Chen keeps on `unit` while its condition holds, and for `linger` after.
    fn hold_chen_buff(
        &mut self,
        unit: Entity,
        caster: Entity,
        ability: AbilityId,
        buff: DeltaModifier,
        linger: u32,
    ) {
        let held = Modifier::from_delta(
            buff,
            Some(caster),
            Some(Inflictor::Ability(ability)),
            Some(linger),
        );
        self.apply_modifier(super::modifiers::ApplyCtx::fixed(unit), held);
        self.ensure_stats(unit);
    }

    /// W: converts an enemy or neutral creep in place, or, cast on Chen himself, brings his
    /// converts to him after a delay and leaves Persuasion on a short cooldown.
    pub(crate) fn cast_holy_persuasion(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if let Some(convert) =
            self.persuasion_dismissal_target(caster, AbilityId::HOLY_PERSUASION, target)
        {
            if self.persuasion_dismissal_locked(caster, convert) {
                return None;
            }
            self.remove_persuaded_record(convert);
            return self
                .despawn(convert)
                .then(|| CooldownAdjust::Set(self.recall_cooldown(caster, level)));
        }
        let cast =
            self.validate_unit_cast(caster, AbilityId::HOLY_PERSUASION, target, None, false)?;
        if cast.target == caster {
            self.queue_chen_recall(caster, level);
            return Some(CooldownAdjust::Set(self.recall_cooldown(caster, level)));
        }
        let foe = self.team.get(cast.target) != Some(&cast.side) && !self.is_hero(cast.target);
        (foe && self.persuade_creep(caster, cast.target, level)).then_some(CooldownAdjust::None)
    }

    pub(crate) fn persuasion_dismissal_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Option<Entity> {
        if ability != AbilityId::HOLY_PERSUASION {
            return None;
        }
        let unit = self.unit_aimed_at(target)?;
        let record = self.persuasion_record(unit)?;
        (self.owner.get(caster) == Some(&record.seat)
            && self.owner.get(unit) == Some(&record.seat)
            && matches!(
                record.family,
                AbilityId::HOLY_PERSUASION | AbilityId::HAND_OF_GOD | AbilityId::ZEALOT
            ))
        .then_some(unit)
    }

    pub(crate) fn persuasion_dismissal_locked(&self, caster: Entity, convert: Entity) -> bool {
        let window = self
            .talented(caster, CHEN_HOLY_PERSUASION.value("unsummon_time"), 0)
            .secs()
            .ticks();
        self.persuasion_record(convert)
            .and_then(|record| record.last_damage_tick)
            .is_some_and(|last| self.tick.saturating_sub(last) < window)
    }

    /// A recall's cooldown: Persuasion's own less `unsummon_cooldown_reduction`, 15 - 12 = 3 s.
    fn recall_cooldown(&self, caster: Entity, level: usize) -> u32 {
        let data = &CHEN_HOLY_PERSUASION;
        let full = data
            .cooldown
            .get(level)
            .or(data.cooldown.last())
            .map_or(0, |ms| ticks_of_ms(i32::try_from(ms.0).unwrap_or(i32::MAX)));
        let cut = self.lv_ticks(
            caster,
            &CHEN_HOLY_PERSUASION_V.unsummon_cooldown_reduction,
            level,
        );
        self.cooldown_after_rate(caster, full.saturating_sub(cut))
    }

    /// Whether `creep` is within Holy Persuasion's reach at `level`, and the pool it joins.
    fn persuasion_pool(
        &self,
        caster: Entity,
        creep: Entity,
        level: usize,
    ) -> Option<(AbilityId, i32)> {
        let def = self.def.get(creep)?.0;
        let creep_level = self.neutral.get(creep).map_or_else(
            || self.level.get(creep).map_or(def.base_level, |held| held.0),
            |kind| kind.neutral().creep_level,
        );
        if i32::from(creep_level.max(1))
            > self.lv_int(caster, &CHEN_HOLY_PERSUASION_V.level_req, level)
        {
            return None;
        }
        if !def.ancient {
            return Some((
                AbilityId::HOLY_PERSUASION,
                self.lv_int(caster, &CHEN_HOLY_PERSUASION_V.max_units, level),
            ));
        }
        let hand = self.carried_level(caster, AbilityId::HAND_OF_GOD);
        if !self.has_shard(caster) || hand == 0 {
            return None;
        }
        let at = usize::from(hand - 1);
        let quota = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.ancient_creeps_scepter, at);
        Some((AbilityId::HAND_OF_GOD, quota))
    }

    fn persuade_creep(&mut self, caster: Entity, creep: Entity, level: usize) -> bool {
        let Some((family, quota)) = self.persuasion_pool(caster, creep, level) else {
            return false;
        };
        let health = self.zealot_health(caster, false);
        let spec = PersuasionSpec {
            family,
            quota: usize::try_from(quota).unwrap_or(0),
            hp_floor: Some(health),
            max_hp: Some(health),
        };
        let gold = self.bounty.get(creep).map_or(0, |bounty| bounty.gold.max);
        if !self.persuade_unit(caster, creep, spec) {
            return false;
        }
        if let Some(maximum) = self.stats.get(creep).map(|stats| stats.max_mana)
            && let Some(pool) = self.mana.get_mut(creep)
        {
            pool.mana = maximum;
        }
        let share = self.lv_int(caster, &CHEN_HOLY_PERSUASION_V.gold_pct, level);
        if let Some(seat) = self.combat_seat_of(caster) {
            self.award_gold(seat, gold.saturating_mul(share) / 100, GoldPool::Unreliable);
        }
        self.set_zealot_button(creep, false);
        self.apply_chen_shard_upgrade(caster, creep);
        self.bless_convert(caster, creep);
        true
    }

    /// Zealot on a creep Chen dominates (Helm of the Dominator, Overlord): its speed and
    /// amplification, as a persuaded creep's (7.42 patch notes: creeps "persuaded and dominated
    /// by Chen"), without the Anoint button.
    pub(crate) fn on_creep_dominated_chen(&mut self, controller: Entity, creep: Entity) {
        if self.carried_level(controller, AbilityId::ZEALOT) > 0 {
            self.bless_convert(controller, creep);
        }
    }

    /// The health every convert of Chen's is brought to, rising with his level.
    fn zealot_health(&self, caster: Entity, anointed: bool) -> i32 {
        let health = self.lv_int(caster, &CHEN_ZEALOT_V.health_min, 0).max(1);
        let bonus_pct = if anointed {
            self.lv_int(caster, &CHEN_ZEALOT_V.bonus_hp, 0)
        } else {
            0
        };
        health.saturating_add(health.saturating_mul(bonus_pct) / 100)
    }

    /// Target health for `unit` under Chen's Zealot scaling: starter Zealots keep their 550 HP
    /// floor until `health_min` exceeds it, while persuaded creeps use `health_min` directly.
    fn zealot_health_for(&self, caster: Entity, unit: Entity, anointed: bool) -> i32 {
        let health = self.zealot_health(caster, anointed);
        if self
            .def
            .get(unit)
            .is_some_and(|d| d.0.template == CHEN_ZEALOT_UNIT.template)
        {
            health.max(CHEN_ZEALOT_UNIT.max_hp)
        } else {
            health
        }
    }

    /// Applies Chen's Aghanim's Shard `+1` ability level bonus once to a persuaded creep's own
    /// abilities (reaching level 3 at 15:00+ and level 4 at 30:00+, capped at `max_level`).
    fn apply_chen_shard_upgrade(&mut self, caster: Entity, creep: Entity) {
        let level = usize::from(
            self.carried_level(caster, AbilityId::HOLY_PERSUASION)
                .saturating_sub(1),
        );
        let floor_level = self.lv_int(caster, &CHEN_HOLY_PERSUASION_V.creep_ability_level, level);
        let bonus = u8::try_from(floor_level.saturating_sub(1)).unwrap_or(0);
        if bonus == 0 || !self.mark_persuaded_shard_upgraded(creep) {
            return;
        }
        let Some(book) = self.abilities.get_mut(creep) else {
            return;
        };
        for held in &mut book.slots {
            if matches!(held.id, AbilityId::ANOINT | AbilityId::MARTYRDOM) {
                continue;
            }
            let cap = dotaoss_core::ability_def(held.id).map_or(1, |def| def.max_level);
            held.level = held.level.saturating_add(bonus).min(cap);
        }
    }

    /// Places or swaps the convert's Zealot button: `chen_martyrdom` while Anointed, `chen_anoint`
    /// while a regular convert, keeping the HUD slot after the creep's own abilities.
    fn set_zealot_button(&mut self, creep: Entity, anointed: bool) {
        let want = if anointed {
            AbilityId::MARTYRDOM
        } else {
            AbilityId::ANOINT
        };
        let other = if anointed {
            AbilityId::ANOINT
        } else {
            AbilityId::MARTYRDOM
        };
        let neutral = self.neutral.contains(creep);
        let book = self.abilities.get_or_insert_with(creep, Default::default);
        if let Some(existing) = book.slots.iter_mut().find(|slot| slot.id == want) {
            existing.level = 1;
            book.slots.retain(|slot| slot.id != other);
            return;
        }
        if let Some(swap) = book.slots.iter_mut().find(|slot| slot.id == other) {
            swap.id = want;
            swap.level = 1;
            swap.cooldown = 0;
            swap.auto_cast = false;
            return;
        }
        let own = book.slots.len();
        let button = AbilityState {
            id: want,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        };
        let Some(entry) = book.push_entry(button, SlotProvenance::NativeFixed) else {
            return;
        };
        let mut hud: HudSlots = [None; MAX_ABILITY_SLOTS];
        for (at, slot) in hud.iter_mut().enumerate().take(own) {
            *slot = u8::try_from(at).ok();
        }
        hud[(own + usize::from(neutral)).min(MAX_ABILITY_SLOTS - 1)] = Some(entry);
        book.set_hud_slots(hud);
    }

    /// The Zealot bonuses a convert carries while Chen holds it: speed, and a base and spell
    /// damage amplification.
    fn zealot_delta(&self, caster: Entity) -> StatDelta {
        self.laid_stat(EffectId::HOLY_PERSUASION, caster, 0).delta
    }

    /// Keeps the flat damage of each Anointed Zealot in its base damage, for its amplification to
    /// count: it grows with Chen's level, and goes with the anointing or with Chen's hold.
    fn settle_anointed_damage(&mut self) {
        for at in 0..self.chen.zealots.len() {
            let AnointedZealot {
                chen,
                unit: Some(unit),
                base_damage,
                ..
            } = self.chen.zealots[at]
            else {
                continue;
            };
            let blessed = self.modifiers.get(unit).is_some_and(|held| {
                held.active().any(|held| {
                    held.kind.effect_id() == EffectId::HOLY_PERSUASION && held.source == Some(chen)
                })
            });
            let wanted = if blessed {
                self.lv_int(chen, &CHEN_ZEALOT_V.damage, 0)
            } else {
                0
            };
            if wanted != base_damage {
                self.chen.zealots[at].base_damage = wanted;
                self.add_base_damage(unit, wanted - base_damage);
            }
        }
    }

    fn add_base_damage(&mut self, unit: Entity, change: i32) {
        if change != 0 && self.entities.contains(unit) {
            self.stat_bonus
                .get_or_insert_with(unit, Default::default)
                .damage += change;
            self.ensure_stats(unit);
        }
    }

    /// Whether `unit` is its persuader's living Anointed Zealot.
    pub(crate) fn is_anointed_zealot(&self, unit: Entity) -> bool {
        self.chen
            .zealots
            .iter()
            .any(|zealot| zealot.unit == Some(unit))
    }

    fn bless_convert(&mut self, caster: Entity, creep: Entity) {
        let kind = ModifierKind::stat_mod(
            EffectId::HOLY_PERSUASION,
            self.zealot_delta(caster),
            ModFlags::NONE,
        );
        let inflictor = Some(Inflictor::Ability(AbilityId::ZEALOT));
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(creep),
            Modifier::from_delta(kind, Some(caster), inflictor, None),
        );
        self.ensure_stats(creep);
    }

    /// Keeps each convert's Zealot bonuses and retroactive Aghanim's Shard creep ability bonus
    /// synchronized with its persuader's current level, Shard, and anointing.
    fn tick_zealot_bonuses(&mut self) {
        let mut stale: Vec<(Entity, Entity)> = Vec::new();
        let mut shard_due: Vec<(Entity, Entity)> = Vec::new();
        for (unit, held) in self.modifiers.iter() {
            let Some(blessing) = held
                .active()
                .find(|held| held.kind.effect_id() == EffectId::HOLY_PERSUASION)
            else {
                continue;
            };
            let Some(caster) = blessing.source else {
                continue;
            };
            let ModifierKind::StatMod { .. } = blessing.kind else {
                continue;
            };
            let delta = self.modifiers.delta(blessing);
            let anointed = self.is_anointed_zealot(unit);
            let wanted = self.zealot_delta(caster);
            let hp = self.zealot_health_for(caster, unit, anointed);
            if self.persuaded_hp_changed(unit, hp) || delta != wanted {
                stale.push((unit, caster));
            }
            if self.has_shard(caster) && self.persuaded_needs_shard_upgrade(unit) {
                shard_due.push((unit, caster));
            }
        }
        for (unit, caster) in stale {
            let hp = self.zealot_health_for(caster, unit, self.is_anointed_zealot(unit));
            self.update_persuaded_hp(unit, hp);
            self.remove_modifiers_where(unit, RemovalReason::Replaced, |held| {
                held.kind.effect_id() == EffectId::HOLY_PERSUASION
            });
            self.bless_convert(caster, unit);
        }
        for (unit, caster) in shard_due {
            self.apply_chen_shard_upgrade(caster, unit);
        }
        self.settle_anointed_damage();
    }

    fn queue_chen_recall(&mut self, caster: Entity, level: usize) {
        let Some(seat) = self.owner_seat_of(caster) else {
            return;
        };
        self.chen.recalls.retain(|recall| recall.caster != caster);
        let converts = self.controlled_units(seat);
        if converts.is_empty() || self.chen.recalls.len() >= MAX_CHEN_PENDING {
            return;
        }
        let delay = self
            .lv_ticks(caster, &CHEN_HOLY_PERSUASION_V.teleport_delay, level)
            .max(1);
        for &unit in &converts {
            let kind = ModifierKind::state(EffectId::HOLY_PERSUASION_TELEPORT, ModFlags::NONE);
            let inflictor = Some(Inflictor::Ability(AbilityId::HOLY_PERSUASION));
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(unit),
                Modifier::from_delta(kind, Some(caster), inflictor, Some(delay)),
            );
        }
        self.chen.recalls.push(ChenRecall {
            caster,
            at_tick: self.tick.saturating_add(delay),
            converts,
        });
    }

    fn tick_chen_recalls(&mut self) {
        let tick = self.tick;
        let (due, waiting) = std::mem::take(&mut self.chen.recalls)
            .into_iter()
            .partition(|recall| recall.at_tick <= tick);
        self.chen.recalls = waiting;
        for recall in due {
            let ChenRecall {
                caster, converts, ..
            } = recall;
            let (Some(aim), Some(seat)) = (self.pos(caster), self.owner_seat_of(caster)) else {
                continue;
            };
            if !self.alive(caster) {
                continue;
            }
            let controlled = self.controlled_units(seat);
            for unit in converts
                .into_iter()
                .filter(|unit| controlled.contains(unit))
            {
                if self.is_out_of_world(unit) {
                    continue;
                }
                let at = self
                    .open_landing_for(unit, aim)
                    .unwrap_or_else(|| self.resolve_landing_for(unit, aim).at);
                self.land_teleport(unit, at, super::teleport::TeleportKind::Spell);
            }
        }
    }

    #[inline(never)]
    pub(crate) fn on_damage_chen_recall(&mut self, felt: &[crate::game::Landed]) {
        if self.chen.recalls.is_empty() {
            return;
        }
        for blow in felt {
            if !self.is_positive_hostile_harm(blow) {
                continue;
            }
            let unit = blow.target;
            for recall in &mut self.chen.recalls {
                recall.converts.retain(|&convert| convert != unit);
            }
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
                held.kind.effect_id() == EffectId::HOLY_PERSUASION_TELEPORT
            });
        }
    }

    /// A convert's own button: Chen anoints it as his one Zealot, moving it into the dedicated
    /// Zealot slot (outside Holy Persuasion's `max_units`), swapping its Anoint button for
    /// Martyrdom, and demoting any prior Anointed Zealot back into a regular convert.
    pub(crate) fn cast_anoint(&mut self, unit: Entity, _level: usize) -> bool {
        let Some(caster) = self.main_hero_of(unit).filter(|&main| main != unit) else {
            return false;
        };
        let Some(template) = self.zealot_template(unit) else {
            return false;
        };
        let seat = self.owner_seat_of(unit);
        if !seat.is_some_and(|seat| self.controlled_units(seat).contains(&unit))
            || self.carried_level(caster, AbilityId::ZEALOT) == 0
            || self.is_anointed_zealot(unit)
        {
            return false;
        }
        let old = match self.chen.zealots.iter().position(|z| z.chen == caster) {
            Some(at) => {
                let AnointedZealot {
                    unit, base_damage, ..
                } = self.chen.zealots.remove(at);
                if let Some(unit) = unit {
                    self.add_base_damage(unit, -base_damage);
                }
                unit
            }
            None if self.chen.zealots.len() < MAX_CHEN_PENDING => None,
            None => return false,
        };
        // Move the newly anointed convert into the Zealot pool first so the freed Holy Persuasion
        // slot receives the demoted former Zealot without evicting an unrelated convert.
        self.set_persuasion_family(unit, AbilityId::ZEALOT);
        self.chen.zealots.push(AnointedZealot {
            chen: caster,
            unit: Some(unit),
            template,
            base_damage: 0,
        });
        if let Some(old_unit) = old.filter(|&u| self.alive(u)) {
            self.summoned_by.remove(old_unit);
            if self.persuasion_record(old_unit).is_some() {
                let (family, quota) = self.regular_convert_pool(caster, old_unit);
                self.reclassify_persuasion(old_unit, family, quota);
            }
            if self.alive(old_unit) {
                self.set_zealot_button(old_unit, false);
            }
        }
        self.set_zealot_button(unit, true);
        self.mark_anointed(caster, old, unit);
        true
    }

    /// The regular persuasion pool (`HOLY_PERSUASION` or `HAND_OF_GOD` for ancients) a demoted
    /// former Anointed Zealot returns to when Chen anoints another convert.
    fn regular_convert_pool(&self, caster: Entity, creep: Entity) -> (AbilityId, usize) {
        if self.def.get(creep).is_some_and(|d| d.0.ancient) {
            let hand = self.carried_level(caster, AbilityId::HAND_OF_GOD);
            if self.has_shard(caster) && hand > 0 {
                let at = usize::from(hand - 1);
                let quota = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.ancient_creeps_scepter, at);
                return (AbilityId::HAND_OF_GOD, usize::try_from(quota).unwrap_or(0));
            }
            return (AbilityId::HAND_OF_GOD, 0);
        }
        let hp_level = self.carried_level(caster, AbilityId::HOLY_PERSUASION);
        if hp_level == 0 {
            return (AbilityId::HOLY_PERSUASION, 0);
        }
        let quota = self.lv_int(
            caster,
            &CHEN_HOLY_PERSUASION_V.max_units,
            usize::from(hp_level - 1),
        );
        (
            AbilityId::HOLY_PERSUASION,
            usize::try_from(quota).unwrap_or(0),
        )
    }

    /// Moves the Anoint marker to the newly anointed convert, and settles what comes with it.
    fn mark_anointed(&mut self, caster: Entity, old: Option<Entity>, unit: Entity) {
        if let Some(old) = old {
            self.remove_modifiers_where(old, RemovalReason::Replaced, |held| {
                held.kind.effect_id() == EffectId::ANOINT
            });
        }
        let kind = ModifierKind::state(EffectId::ANOINT, ModFlags::NONE);
        let inflictor = Some(Inflictor::Ability(AbilityId::ANOINT));
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(unit),
            Modifier::from_delta(kind, Some(caster), inflictor, None),
        );
        self.tick_zealot_bonuses();
    }

    /// What a convert would be raised again as: starter Zealot, its neutral kind, or its lane creep.
    fn zealot_template(&self, unit: Entity) -> Option<ZealotTemplate> {
        let def = self.def.get(unit)?.0;
        if def.template == CHEN_ZEALOT_UNIT.template {
            return Some(ZealotTemplate::Starter);
        }
        if let Some(kind) = self.neutral.get(unit) {
            return Some(ZealotTemplate::Neutral(kind.id().0));
        }
        // By the creep's kind and tier: a `const` definition has no address of its own.
        let at = LANE_ZEALOTS
            .iter()
            .position(|lane| (lane.kind, lane.tier) == (def.kind, def.tier))?;
        Some(ZealotTemplate::Lane {
            def: u8::try_from(at).ok()?,
            upgrades: self.upgrades.get(unit).map_or(0, |held| held.0),
        })
    }

    /// Spawns Chen's starting Anointed Zealot (`npc_dota_chen_zealot`) beside every seated hero
    /// carrying `chen_zealot` at match start (`t = 0`), leaving `chen_zealot` off cooldown.
    pub(crate) fn spawn_initial_zealots(&mut self) {
        let carriers: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter(|&hero| self.carried_level(hero, AbilityId::ZEALOT) > 0)
            .collect();
        for hero in carriers {
            if self.chen.zealots.iter().any(|z| z.chen == hero)
                || self.chen.zealots.len() >= MAX_CHEN_PENDING
            {
                continue;
            }
            self.chen.zealots.push(AnointedZealot {
                chen: hero,
                unit: None,
                template: ZealotTemplate::Starter,
                base_damage: 0,
            });
            let at = self.chen.zealots.len() - 1;
            if !self.spawn_zealot_body(hero, at) {
                self.chen.zealots.pop();
            }
        }
    }

    /// Innate: raises Chen's fallen Anointed Zealot beside him in its own dedicated Zealot slot
    /// (independent of Holy Persuasion's `max_units`). Refused while his Anointed Zealot lives.
    pub(crate) fn cast_zealot(&mut self, caster: Entity, _level: usize) -> Option<CooldownAdjust> {
        let at = match self
            .chen
            .zealots
            .iter()
            .position(|zealot| zealot.chen == caster)
        {
            Some(at) => {
                if self.chen.zealots[at]
                    .unit
                    .is_some_and(|unit| self.alive(unit))
                {
                    return None;
                }
                at
            }
            None => {
                if self.chen.zealots.len() >= MAX_CHEN_PENDING {
                    return None;
                }
                self.chen.zealots.push(AnointedZealot {
                    chen: caster,
                    unit: None,
                    template: ZealotTemplate::Starter,
                    base_damage: 0,
                });
                self.chen.zealots.len() - 1
            }
        };
        if !self.spawn_zealot_body(caster, at) {
            return None;
        }
        let cooldown = self.lv_ticks(caster, &CHEN_ZEALOT_V.ability_cooldown, 0);
        Some(CooldownAdjust::Set(
            self.cooldown_after_rate(caster, cooldown),
        ))
    }

    /// Spawns and binds the Anointed Zealot body for `self.chen.zealots[at]`.
    fn spawn_zealot_body(&mut self, caster: Entity, at: usize) -> bool {
        let template = self.chen.zealots[at].template;
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let Some(&side) = self.team.get(caster).filter(|&&side| side != Team::Neutral) else {
            return false;
        };
        let spot = clamp_to_map(from + Vec2::from_ints(ZEALOT_OFFSET.0, ZEALOT_OFFSET.1));
        let Some(zealot) = self.raise_zealot(template, side, spot) else {
            return false;
        };
        let health = self.zealot_health_for(caster, zealot, true);
        let spec = PersuasionSpec {
            family: AbilityId::ZEALOT,
            quota: 1,
            hp_floor: Some(health),
            max_hp: if matches!(template, ZealotTemplate::Starter) {
                None
            } else {
                Some(health)
            },
        };
        if !self.persuade_unit(caster, zealot, spec) {
            self.despawn(zealot);
            return false;
        }
        self.set_zealot_button(zealot, true);
        self.apply_chen_shard_upgrade(caster, zealot);
        self.chen.zealots[at].unit = Some(zealot);
        self.chen.zealots[at].base_damage = 0;
        self.bless_convert(caster, zealot);
        self.mark_anointed(caster, None, zealot);
        true
    }

    /// A fresh body of `template`, of the jungle or of Chen's enemies, for Chen to take.
    fn raise_zealot(&mut self, template: ZealotTemplate, side: Team, at: Vec2) -> Option<Entity> {
        let unit = match template {
            ZealotTemplate::Neutral(id) => {
                let kind = dotaoss_core::NeutralKind::of(dotaoss_proto::NeutralId(id))?;
                self.spawn_neutral_home(kind, at, None, 0)
            }
            ZealotTemplate::Lane { def, upgrades } => {
                let def = LANE_ZEALOTS.get(usize::from(def))?;
                self.spawn_creep(def, side.enemy(), at, 0, upgrades)
            }
            ZealotTemplate::Starter => self.spawn_creep(&CHEN_ZEALOT_UNIT, side.enemy(), at, 0, 0),
        };
        self.summoned_by
            .insert(unit, Inflictor::Ability(AbilityId::ZEALOT));
        self.ensure_stats(unit);
        self.fill_pools(unit);
        Some(unit)
    }

    /// Anointed Zealot's active sacrifice: kills itself immediately (no enemy bounty, does not
    /// put `chen_zealot` on cooldown) and launches a 1000-speed projectile dealing Magical damage
    /// (with Zealot's spell amp) to enemies or healing allies for 50% (without spell amp).
    pub(crate) fn cast_martyrdom(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, AbilityId::MARTYRDOM, target, None, false)
        else {
            return false;
        };
        let cur_hp = self.health.get(caster).map_or(Fixed::ZERO, |h| h.hp);
        let base_value = self.lv_int(caster, &CHEN_MARTYRDOM_V.base_value, level);
        let pct = self.lv_int(caster, &CHEN_MARTYRDOM_V.current_hp_pct, level);
        let heal_factor = self.lv_int(caster, &CHEN_MARTYRDOM_V.heal_factor, level);
        let speed = self.lv_int(caster, &CHEN_MARTYRDOM_V.speed, level).max(1);
        let raw = Fixed::from_int(base_value) + cur_hp.scale_pct(pct);
        let is_ally = self.team.get(cast.target) == Some(&cast.side);
        let amount = if is_ally {
            raw.scale_pct(heal_factor)
        } else {
            // The Zealot dies of this cast, so what its spell amplification makes of the damage is
            // settled before the missile leaves.
            Damage::fixed(raw)
                .basis_points(self.spell_amp_bp_now(caster, DamageKind::Magical))
                .health()
        };
        let attribution = self.main_hero_of(caster).unwrap_or(caster);
        let reflected = self.item_wave_c.reflecting;
        if cast.target != caster {
            let missile = self.spawn_tracking_projectile(
                cast.from,
                cast.side,
                TrackingProjectile {
                    owner: attribution,
                    target: cast.target,
                    last_pos: cast.to,
                    speed,
                    disjointable: !is_ally,
                    payload: TrackingPayload::SpellHit {
                        ability: AbilityId::MARTYRDOM,
                        damage: amount.to_int(),
                        damage_kind: DamageKind::Magical,
                        stun_ticks: 0,
                        modifier: None,
                        modifier_ticks: 0,
                        aoe_radius: 0,
                        pierces_bkb: true,
                        blockable: !is_ally,
                        reflected,
                        source_team: cast.side,
                        lance_summon: None,
                    },
                },
            );
            let frac = (amount.raw & (Fixed::ONE.raw - 1)) as u16;
            if frac != 0 {
                self.tracking_damage_fraction.insert(missile, frac);
            }
        }
        // Sacrifice grants 0 enemy gold/XP bounty and never puts `chen_zealot` on cooldown.
        if let Some(bounty) = self.bounty.get_mut(caster) {
            bounty.gold = GoldRange::ZERO;
            bounty.xp = 0;
            bounty.team = 0;
            bounty.bonus = 0;
        }
        self.kill_by_hp_removal_from(
            Some(caster),
            caster,
            Some(Inflictor::Ability(AbilityId::MARTYRDOM)),
        );
        true
    }

    pub(crate) fn martyrdom_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            damage,
            damage_kind,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        let on = proj.target;
        if !self.alive(on)
            || self.is_out_of_world(on)
            || self.stats.get(on).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        let frac = self
            .tracking_damage_fraction
            .get(missile)
            .copied()
            .unwrap_or(0);
        if self.team.get(on) == Some(&source_team) {
            let heal = Fixed {
                raw: damage
                    .saturating_mul(Fixed::ONE.raw)
                    .saturating_add(i32::from(frac)),
            };
            self.heal_from_ability(proj.owner, on, AbilityId::MARTYRDOM, heal);
            return;
        }
        let hit = crate::game::Hit::spell_damage(
            Some(proj.owner),
            Some(Inflictor::Ability(AbilityId::MARTYRDOM)),
            on,
            Damage::from_parts(damage, frac),
            damage_kind,
        )
        .with_pierces_immunity(true)
        // Chen is credited with it, yet it was the Zealot's to amplify, see `cast_martyrdom`.
        .unamplified();
        self.hits.push_back(hit);
    }

    /// E: armor and heal amplification on an ally; the passive half is Divine Favor's aura.
    pub(crate) fn cast_divine_favor(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(cast) =
            self.validate_unit_cast(caster, AbilityId::DIVINE_FAVOR, target, None, false)
        else {
            return false;
        };
        let kind = ModifierKind::stat_mod(
            EffectId::DIVINE_FAVOR,
            self.laid_stat(EffectId::DIVINE_FAVOR, caster, level).delta,
            ModFlags::NONE,
        );
        let duration = self.lv_ticks(caster, &CHEN_DIVINE_FAVOR_V.duration, level);
        // Cast on Chen, every unit he controls receives it too (6997 `creep_bonus` 1).
        let mut favored = vec![cast.target];
        if let Some(seat) = self.owner_seat_of(caster).filter(|_| cast.target == caster) {
            favored.extend(self.controlled_units(seat));
        }
        for unit in favored {
            self.apply_ability_stat_mod(
                unit,
                kind,
                Some(caster),
                AbilityId::DIVINE_FAVOR,
                Some(duration),
            );
        }
        true
    }

    /// Divine Favor's aura: health regeneration for allies around each unbroken carrier, an
    /// illusion of Chen's among them.
    fn tick_divine_favor_auras(&mut self) {
        let carriers: Vec<(Entity, usize, Vec2)> = self
            .entities
            .iter()
            .filter_map(|unit| {
                let level = self.carried_level(unit, AbilityId::DIVINE_FAVOR);
                if level == 0
                    || !self.passive_active(unit, AbilityId::DIVINE_FAVOR)
                    || !self.can_emit_aura(unit)
                {
                    return None;
                }
                Some((unit, usize::from(level - 1), self.pos(unit)?))
            })
            .collect();
        for (carrier, level, from) in carriers {
            let radius = self.lv_int(carrier, &CHEN_DIVINE_FAVOR_V.aura_radius, level);
            let regen = ModifierKind::stat_mod(
                EffectId::DIVINE_FAVOR_AURA,
                self.laid_stat(EffectId::DIVINE_FAVOR_AURA, carrier, level)
                    .delta,
                ModFlags::NONE,
            );
            for ally in self.allies_in_radius(carrier, from, radius, true) {
                self.hold_chen_buff(
                    ally,
                    carrier,
                    AbilityId::DIVINE_FAVOR,
                    regen,
                    // This tick in the aura, then half a second past it.
                    1 + rules::AURA_LINGER_TICKS,
                );
            }
        }
    }

    /// R: heals every allied hero and Chen's converts, then heals over time. With a Scepter it
    /// is channeled, sheltering nearby allies.
    pub(crate) fn hand_of_god_begins(
        &mut self,
        caster: Entity,
        _target: Target,
    ) -> Option<CooldownAdjust> {
        let level = level_of(self, caster, AbilityId::HAND_OF_GOD);
        let heal = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.heal_amount, level);
        let full = self.lv_int(
            caster,
            &CHEN_HAND_OF_GOD_V.full_heal_on_chen_and_creeps,
            level,
        ) > 0;
        let purge = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.does_purge, level) > 0;
        let hot = self.hand_of_god_hot(caster, level);
        let duration = self.lv_ticks(caster, &CHEN_HAND_OF_GOD_V.hot_duration, level);
        for (unit, own) in self.hand_of_god_targets(caster) {
            if purge {
                self.dispel(unit, crate::game::Dispel::Debuffs, DispelPower::Strong);
            }
            let amount = match self.stats.get(unit) {
                Some(stats) if full && own => stats.max_hp,
                _ => Fixed::from_int(heal),
            };
            self.heal_from_ability(caster, unit, AbilityId::HAND_OF_GOD, amount);
            self.apply_ability_stat_mod(
                unit,
                hot,
                Some(caster),
                AbilityId::HAND_OF_GOD,
                Some(duration),
            );
        }
        self.chen
            .channels
            .retain(|channel| channel.caster != caster);
        if self.has_scepter(caster) && self.chen.channels.len() < MAX_CHEN_PENDING {
            self.chen.channels.push(crate::game::HandOfGodChannel {
                caster,
                started_at: self.tick,
            });
        }
        Some(CooldownAdjust::None)
    }

    fn hand_of_god_hot(&self, caster: Entity, level: usize) -> dotaoss_core::DeltaModifier {
        ModifierKind::periodic(
            EffectId::HAND_OF_GOD,
            Period::SECOND,
            self.lv_int(caster, &CHEN_HAND_OF_GOD_V.heal_per_second, level),
            DamageKind::Pure,
            true,
            false,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        )
    }

    /// Allied heroes anywhere, then Chen and his converts, each once, with whether it is his own.
    fn hand_of_god_targets(&self, caster: Entity) -> Vec<(Entity, bool)> {
        let side = self.team.get(caster).copied();
        let seat = self.owner_seat_of(caster);
        let mut targets: Vec<(Entity, bool)> = self
            .entities
            .iter()
            .filter(|&unit| {
                self.alive(unit)
                    && self.team.get(unit).copied() == side
                    && self.is_non_illusion_hero(unit)
            })
            .map(|unit| (unit, unit == caster))
            .collect();
        if let Some(seat) = seat {
            targets.extend(
                self.controlled_units(seat)
                    .into_iter()
                    .map(|unit| (unit, true)),
            );
        }
        targets
    }

    /// Scepter: allies near the channeling Chen are debuff immune and heal faster over time.
    pub(crate) fn hand_of_god_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(channel) = self
            .chen
            .channels
            .iter()
            .find(|channel| channel.caster == caster)
            .copied()
        else {
            return true;
        };
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let level = level_of(self, caster, AbilityId::HAND_OF_GOD);
        let radius = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.debuff_immune_radius, level);
        let shelter = ModifierKind::stat_mod(
            EffectId::HAND_OF_GOD_SCEPTER,
            self.laid_stat(EffectId::HAND_OF_GOD_SCEPTER, caster, level)
                .delta,
            ModFlags::DEBUFF_IMMUNE,
        );
        let pulse = beats(
            self.tick - channel.started_at,
            period_of(rules::TICKS_PER_SECOND),
        );
        let boost = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.nearby_hot_boost, level);
        let extra = self
            .lv_int(caster, &CHEN_HAND_OF_GOD_V.heal_per_second, level)
            .saturating_mul(boost)
            / 100;
        for ally in self.allies_in_radius(caster, from, radius, false) {
            self.hold_chen_buff(
                ally,
                caster,
                AbilityId::HAND_OF_GOD,
                shelter,
                RENEWED_BUFF_TICKS,
            );
            if pulse && extra > 0 && self.has_effect(ally, EffectId::HAND_OF_GOD) {
                self.heal_from_ability(
                    caster,
                    ally,
                    AbilityId::HAND_OF_GOD,
                    Fixed::from_int(extra),
                );
            }
        }
        true
    }

    pub(crate) fn hand_of_god_ends(&mut self, caster: Entity, _target: Target) {
        self.chen
            .channels
            .retain(|channel| channel.caster != caster);
    }

    #[inline(never)]
    pub(crate) fn tick_chen(&mut self) {
        self.tick_penitence();
        self.tick_divine_favor_auras();
        self.tick_zealot_bonuses();
        self.tick_chen_recalls();
        self.prune_hand_of_god_channels();
    }

    /// Drops what Chen's state holds for a unit leaving the world. An Anointed Zealot that
    /// leaves is fallen: Chen can raise it again.
    pub(crate) fn teardown_chen(&mut self, entity: Entity) {
        self.chen.zealots.retain(|zealot| zealot.chen != entity);
        for zealot in &mut self.chen.zealots {
            if zealot.unit == Some(entity) {
                zealot.unit = None;
                zealot.base_damage = 0;
            }
        }
        self.chen.recalls.retain(|recall| recall.caster != entity);
        self.chen
            .channels
            .retain(|channel| channel.caster != entity);
    }

    /// A channel ends with its cast; one whose caster stopped casting is dropped.
    fn prune_hand_of_god_channels(&mut self) {
        let casting: Vec<bool> = self
            .chen
            .channels
            .iter()
            .map(|channel| self.alive(channel.caster) && self.is_channelling(channel.caster))
            .collect();
        let mut keep = casting.into_iter();
        self.chen.channels.retain(|_| keep.next().unwrap_or(false));
    }
}
