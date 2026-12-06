//! Chen (`npc_dota_hero_chen`): Penitence, Holy Persuasion and the Anoint of its converts,
//! Divine Favor, the innate Zealot, and Hand of God.

use bota_core::heroes::chen::data::{
    CHEN_DIVINE_FAVOR_V, CHEN_HAND_OF_GOD_V, CHEN_HOLY_PERSUASION, CHEN_HOLY_PERSUASION_V,
    CHEN_PENITENCE_V, CHEN_ZEALOT_V,
};
use bota_core::{ModFlags, ModifierKind, StatDelta, UnitDef, clamp_to_map, rules, ticks_of_ms};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::Entity;
use crate::game::{
    AbilityState, AnointedZealot, ChenRecall, CooldownAdjust, DispelPower, GoldPool, HudSlots,
    MAX_CHEN_PENDING, Modifier, PersuasionSpec, RemovalReason, SlotProvenance, World,
    ZealotTemplate, level_of,
};

/// Where Zealot raises the Anointed Zealot, beside Chen.
const ZEALOT_OFFSET: (i32, i32) = (120, 0);

/// The lane creeps an Anointed Zealot can be, by the index its template names.
pub(crate) const LANE_ZEALOTS: [&UnitDef; 12] = [
    &bota_core::MELEE_CREEP,
    &bota_core::RANGED_CREEP,
    &bota_core::SIEGE_CREEP,
    &bota_core::FLAGBEARER_CREEP,
    &bota_core::SUPER_MELEE_CREEP,
    &bota_core::SUPER_RANGED_CREEP,
    &bota_core::SUPER_SIEGE_CREEP,
    &bota_core::SUPER_FLAGBEARER_CREEP,
    &bota_core::MEGA_MELEE_CREEP,
    &bota_core::MEGA_RANGED_CREEP,
    &bota_core::MEGA_SIEGE_CREEP,
    &bota_core::MEGA_FLAGBEARER_CREEP,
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
            StatDelta {
                move_speed_pct: self.lv_int(caster, &CHEN_PENITENCE_V.bonus_movement_speed, level)
                    as i16,
                ..StatDelta::ZERO
            },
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
            let bonus = self.lv_int(caster, &CHEN_PENITENCE_V.bonus_attack_speed, level) as i16;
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
                    EffectId::PENITENCE_ATTACK_SPEED,
                    StatDelta {
                        attack_speed: bonus,
                        ..StatDelta::ZERO
                    },
                );
            }
        }
    }

    /// Refreshes a two-tick buff Chen keeps on `unit` while its condition holds.
    fn hold_chen_buff(
        &mut self,
        unit: Entity,
        caster: Entity,
        ability: AbilityId,
        effect: EffectId,
        delta: StatDelta,
    ) {
        self.hold_chen_flags(unit, caster, ability, effect, delta, ModFlags::NONE);
    }

    fn hold_chen_flags(
        &mut self,
        unit: Entity,
        caster: Entity,
        ability: AbilityId,
        effect: EffectId,
        delta: StatDelta,
        flags: ModFlags,
    ) {
        let kind = ModifierKind::stat_mod(effect, delta, flags);
        let held = Modifier::new(
            kind,
            Some(caster),
            Some(Inflictor::Ability(ability)),
            Some(2),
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
            self.queue_chen_recall(caster, level).then_some(())?;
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
                AbilityId::HOLY_PERSUASION | AbilityId::HAND_OF_GOD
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
        let ability_level = self.lv_int(caster, &CHEN_HOLY_PERSUASION_V.creep_ability_level, level);
        self.anoint_convert(creep, ability_level);
        self.bless_convert(caster, creep);
        true
    }

    /// Zealot on a creep Chen dominates (Helm of the Dominator, Overlord): its speed and
    /// amplification and the Anoint button, as a persuaded creep's (7.42 patch notes: creeps
    /// "persuaded and dominated by Chen").
    pub(crate) fn on_creep_dominated_chen(&mut self, controller: Entity, creep: Entity) {
        if self.carried_level(controller, AbilityId::ZEALOT) == 0 {
            return;
        }
        self.anoint_convert(creep, 0);
        self.bless_convert(controller, creep);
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

    /// Adds Anoint to a convert's book after its own abilities, where Dota's HUD shows it: a
    /// neutral's hidden `neutral_upgrade` keeps the place before it.
    fn anoint_convert(&mut self, creep: Entity, ability_level: i32) {
        let neutral = self.neutral.contains(creep);
        let book = self.abilities.get_or_insert_with(creep, Default::default);
        if let Ok(raised) = u8::try_from(ability_level) {
            for held in &mut book.slots {
                let cap = bota_core::ability_def(held.id).map_or(1, |def| def.max_level);
                held.level = held.level.max(raised.min(cap));
            }
        }
        let own = book.slots.len();
        let anoint = AbilityState {
            id: AbilityId::ANOINT,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        };
        let Some(entry) = book.push_entry(anoint, SlotProvenance::NativeFixed) else {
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
    /// damage amplification; his Anointed Zealot adds flat base damage.
    fn zealot_delta(&self, caster: Entity, anointed: bool) -> StatDelta {
        let amp = self.lv_int(caster, &CHEN_ZEALOT_V.damage_bonus, 0) as i16;
        let flat = if anointed {
            self.lv_int(caster, &CHEN_ZEALOT_V.damage, 0) as i16
        } else {
            0
        };
        StatDelta {
            move_speed: self.lv_int(caster, &CHEN_ZEALOT_V.movement_speed_bonus, 0) as i16,
            damage_pct: amp,
            spell_amp_pct: amp,
            damage: flat,
            ..StatDelta::ZERO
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
            self.zealot_delta(caster, self.is_anointed_zealot(creep)),
            ModFlags::NONE,
        );
        let inflictor = Some(Inflictor::Ability(AbilityId::ZEALOT));
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(creep),
            Modifier::new(kind, Some(caster), inflictor, None),
        );
        self.ensure_stats(creep);
    }

    /// Keeps each convert's Zealot bonuses at its persuader's current level and anointing.
    fn tick_zealot_bonuses(&mut self) {
        let stale: Vec<(Entity, Entity)> = self
            .modifiers
            .iter()
            .filter_map(|(unit, held)| {
                let blessing = held
                    .active()
                    .find(|held| held.kind.effect_id() == EffectId::HOLY_PERSUASION)?;
                let caster = blessing.source?;
                let ModifierKind::StatMod { delta, .. } = blessing.kind else {
                    return None;
                };
                let wanted = self.zealot_delta(caster, self.is_anointed_zealot(unit));
                let hp = self.zealot_health(caster, self.is_anointed_zealot(unit));
                let hp_changed = self.persuaded_hp_changed(unit, hp);
                (hp_changed || delta != wanted).then_some((unit, caster))
            })
            .collect();
        for (unit, caster) in stale {
            let hp = self.zealot_health(caster, self.is_anointed_zealot(unit));
            self.update_persuaded_hp(unit, hp);
            self.remove_modifiers_where(unit, RemovalReason::Replaced, |held| {
                held.kind.effect_id() == EffectId::HOLY_PERSUASION
            });
            self.bless_convert(caster, unit);
        }
    }

    fn queue_chen_recall(&mut self, caster: Entity, level: usize) -> bool {
        let Some(seat) = self.owner_seat_of(caster) else {
            return false;
        };
        let converts = self.controlled_units(seat);
        if converts.is_empty() || self.chen.recalls.len() >= MAX_CHEN_PENDING {
            return false;
        }
        let delay = self
            .lv_ticks(caster, &CHEN_HOLY_PERSUASION_V.teleport_delay, level)
            .max(1);
        self.chen.recalls.retain(|recall| recall.caster != caster);
        self.chen.recalls.push(ChenRecall {
            caster,
            hero: caster,
            at_tick: self.tick.saturating_add(delay),
            converts: converts.clone(),
        });
        for unit in converts {
            let kind = ModifierKind::state(EffectId::HOLY_PERSUASION_TELEPORT, ModFlags::NONE);
            let inflictor = Some(Inflictor::Ability(AbilityId::HOLY_PERSUASION));
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(unit),
                Modifier::new(kind, Some(caster), inflictor, Some(delay)),
            );
        }
        true
    }

    fn tick_chen_recalls(&mut self) {
        let tick = self.tick;
        let (due, waiting) = std::mem::take(&mut self.chen.recalls)
            .into_iter()
            .partition(|recall| recall.at_tick <= tick);
        self.chen.recalls = waiting;
        for recall in due {
            let ChenRecall {
                caster,
                hero,
                converts,
                ..
            } = recall;
            let (Some(aim), Some(seat)) = (self.pos(hero), self.owner_seat_of(caster)) else {
                continue;
            };
            if !self.alive(hero) {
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

    /// A convert's own button: Chen anoints it as his one Zealot, raised again by the Zealot
    /// innate when it falls.
    ///
    /// Three parts of the 7.42 Zealot are not modelled, each pending an Oracle probe: the melee
    /// lane creep Chen starts the match with as his Zealot, the Anointed Zealot counting as a
    /// creep-hero, and the `chen_martyrdom` ability it carries.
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
            Some(at) => self.chen.zealots.remove(at).unit,
            None if self.chen.zealots.len() < MAX_CHEN_PENDING => None,
            None => return false,
        };
        self.chen.zealots.push(AnointedZealot {
            chen: caster,
            unit: Some(unit),
            template,
        });
        self.mark_anointed(caster, old, unit);
        true
    }

    /// Moves the Anoint marker and the Zealot's flat damage to the newly anointed convert.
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
            Modifier::new(kind, Some(caster), inflictor, None),
        );
        self.tick_zealot_bonuses();
    }

    /// What a convert would be raised again as: its neutral kind, or its lane creep.
    fn zealot_template(&self, unit: Entity) -> Option<ZealotTemplate> {
        if let Some(kind) = self.neutral.get(unit) {
            return Some(ZealotTemplate::Neutral(kind.id().0));
        }
        // By the creep's kind and tier: a `const` definition has no address of its own.
        let def = self.def.get(unit)?.0;
        let at = LANE_ZEALOTS
            .iter()
            .position(|lane| (lane.kind, lane.tier) == (def.kind, def.tier))?;
        Some(ZealotTemplate::Lane {
            def: u8::try_from(at).ok()?,
            upgrades: self.upgrades.get(unit).map_or(0, |held| held.0),
        })
    }

    /// Innate: raises Chen's fallen Anointed Zealot beside him, into Holy Persuasion's own
    /// army so it never stands beyond `max_units`. Chen starts the match with a melee lane creep
    /// as his Anointed Zealot; refused while his Anointed Zealot lives.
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
                    template: ZealotTemplate::Lane {
                        def: 0,
                        upgrades: 0,
                    },
                });
                self.chen.zealots.len() - 1
            }
        };
        let template = self.chen.zealots[at].template;
        let from = self.pos(caster)?;
        let side = *self
            .team
            .get(caster)
            .filter(|&&side| side != Team::Neutral)?;
        let spot = clamp_to_map(from + Vec2::from_ints(ZEALOT_OFFSET.0, ZEALOT_OFFSET.1));
        let zealot = self.raise_zealot(template, side, spot)?;
        let level = level_of(self, caster, AbilityId::HOLY_PERSUASION);
        let pool = self.persuasion_pool(caster, zealot, level);
        let health = self.zealot_health(caster, true);
        let spec = pool.map(|(family, quota)| PersuasionSpec {
            family,
            quota: usize::try_from(quota).unwrap_or(0),
            hp_floor: Some(health),
            max_hp: Some(health),
        });
        if !spec.is_some_and(|spec| self.persuade_unit(caster, zealot, spec)) {
            self.despawn(zealot);
            return None;
        }
        self.anoint_convert(zealot, 0);
        self.chen.zealots[at].unit = Some(zealot);
        self.mark_anointed(caster, None, zealot);
        self.bless_convert(caster, zealot);
        let cooldown = self.lv_ticks(caster, &CHEN_ZEALOT_V.ability_cooldown, 0);
        Some(CooldownAdjust::Set(
            self.cooldown_after_rate(caster, cooldown),
        ))
    }

    /// A fresh body of `template`, of the jungle or of Chen's enemies, for Chen to take.
    fn raise_zealot(&mut self, template: ZealotTemplate, side: Team, at: Vec2) -> Option<Entity> {
        let unit = match template {
            ZealotTemplate::Neutral(id) => {
                let kind = bota_core::NeutralKind::of(bota_proto::NeutralId(id))?;
                self.spawn_neutral_home(kind, at, None, 0)
            }
            ZealotTemplate::Lane { def, upgrades } => {
                let def = LANE_ZEALOTS.get(usize::from(def))?;
                self.spawn_creep(def, side.enemy(), at, 0, upgrades)
            }
        };
        self.ensure_stats(unit);
        self.fill_pools(unit);
        Some(unit)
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
        let armor = self.lv_int(caster, &CHEN_DIVINE_FAVOR_V.bonus_armor, level);
        let kind = ModifierKind::stat_mod(
            EffectId::DIVINE_FAVOR,
            StatDelta {
                armor_tenths: armor.saturating_mul(10).clamp(0, i32::from(i16::MAX)) as i16,
                heal_amp_pct: self.lv_int(caster, &CHEN_DIVINE_FAVOR_V.heal_amp, level) as i16,
                ..StatDelta::ZERO
            },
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

    /// Divine Favor's aura: health regeneration for allies around each unbroken carrier.
    fn tick_divine_favor_auras(&mut self) {
        let carriers: Vec<(Entity, usize, Vec2)> = self
            .entities
            .iter()
            .filter_map(|unit| {
                let level = self.carried_level(unit, AbilityId::DIVINE_FAVOR);
                let quiet = self.broken(unit) || self.wears_illusion(unit);
                if level == 0 || quiet || !self.can_emit_aura(unit) {
                    return None;
                }
                Some((unit, usize::from(level - 1), self.pos(unit)?))
            })
            .collect();
        for (carrier, level, from) in carriers {
            let radius = self.lv_int(carrier, &CHEN_DIVINE_FAVOR_V.aura_radius, level);
            let regen = self.lv(carrier, &CHEN_DIVINE_FAVOR_V.heal_rate, level).0 / 100;
            let delta = StatDelta {
                hp_regen_tenths: regen.clamp(0, i32::from(i16::MAX)) as i16,
                ..StatDelta::ZERO
            };
            for ally in self.allies_in_radius(carrier, from, radius, true) {
                self.hold_chen_buff(
                    ally,
                    carrier,
                    AbilityId::DIVINE_FAVOR,
                    EffectId::DIVINE_FAVOR_AURA,
                    delta,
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

    fn hand_of_god_hot(&self, caster: Entity, level: usize) -> ModifierKind {
        ModifierKind::Periodic {
            effect: EffectId::HAND_OF_GOD,
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: self.lv_int(caster, &CHEN_HAND_OF_GOD_V.heal_per_second, level),
            kind: DamageKind::Pure,
            is_heal: true,
            lethal: false,
            since: self.tick,
            delta: bota_core::PeriodicStats::ZERO,
            flags: ModFlags::NONE,
        }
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
        let delta = StatDelta {
            magic_resist_pct: self.lv_int(caster, &CHEN_HAND_OF_GOD_V.debuff_immune_resist, level)
                as i16,
            ..StatDelta::ZERO
        };
        let pulse = (self.tick - channel.started_at).is_multiple_of(rules::TICKS_PER_SECOND);
        let boost = self.lv_int(caster, &CHEN_HAND_OF_GOD_V.nearby_hot_boost, level);
        let extra = self
            .lv_int(caster, &CHEN_HAND_OF_GOD_V.heal_per_second, level)
            .saturating_mul(boost)
            / 100;
        for ally in self.allies_in_radius(caster, from, radius, false) {
            self.hold_chen_flags(
                ally,
                caster,
                AbilityId::HAND_OF_GOD,
                EffectId::HAND_OF_GOD_SCEPTER,
                delta,
                ModFlags::DEBUFF_IMMUNE,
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
            }
        }
        self.chen
            .recalls
            .retain(|recall| recall.caster != entity && recall.hero != entity);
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
