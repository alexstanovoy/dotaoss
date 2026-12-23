//! Visage (`npc_dota_hero_visage`) abilities: Grave Chill, Soul Assumption, Gravekeeper's Cloak,
//! Stone Form (Shard self-cast), Silent as the Grave (innate / Scepter), Summon Familiars, and
//! Familiar Stone Form.

use dotaoss_core::heroes::visage::{
    VISAGE_CLOAK_STONE_FORM_V, VISAGE_FAMILIAR_UNITS, VISAGE_SUMMON_FAMILIARS_RECALL_DURATION,
};
use dotaoss_core::{Dispel, Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use super::hitting::DamageBasis;
use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, CloakRecovery, CooldownAdjust, FamiliarRecall, Landed,
    MAX_CLOAK_RECOVERIES_PER_OWNER, MAX_FAMILIARS_PER_OWNER, MAX_PENDING_STONE_FORMS,
    MAX_SOUL_ENTRIES_PER_OWNER, Modifier, PendingStoneForm, Purpose, RemovalReason,
    SoulDamageEntry, World, wire_id,
};
use dotaoss_core::heroes::visage::data::{
    VISAGE_GRAVE_CHILL_V, VISAGE_GRAVEKEEPERS_CLOAK_V, VISAGE_SILENT_AS_THE_GRAVE_V,
    VISAGE_SOUL_ASSUMPTION_V, VISAGE_SUMMON_FAMILIARS_STONE_FORM_V, VISAGE_SUMMON_FAMILIARS_V,
};

impl World {
    /// Mana cost of Visage's Shard Gravekeeper's Cloak active when held.
    pub(crate) fn visage_cloak_shard_mana(id: AbilityId, shard: bool) -> Option<i32> {
        (id == AbilityId::GRAVEKEEPERS_CLOAK && shard)
            .then(|| VISAGE_GRAVEKEEPERS_CLOAK_V.shard_manacost.at(0).int())
    }

    /// Returns all currently alive Visage Familiars owned by `owner`.
    pub(crate) fn visage_familiars_of(&self, owner: Entity) -> Vec<Entity> {
        self.timed_summons
            .0
            .iter()
            .filter(|s| {
                s.owner == owner && s.ability == AbilityId::SUMMON_FAMILIARS && self.alive(s.entity)
            })
            .map(|s| s.entity)
            .collect()
    }

    /// Returns the current Soul Assumption charge count for `caster` at 0-indexed `level`.
    pub(crate) fn soul_assumption_charges(&self, caster: Entity, level: usize) -> i32 {
        let limit = self
            .lv_int(caster, &VISAGE_SOUL_ASSUMPTION_V.damage_limit, level)
            .max(1);
        let max_stacks = self
            .lv_int(caster, &VISAGE_SOUL_ASSUMPTION_V.stack_limit, level)
            .max(0);
        let total = self
            .visage
            .soul_damage
            .iter()
            .filter(|e| e.owner == caster && e.remaining_ticks > 0)
            .map(|e| e.amount)
            .fold(Fixed::ZERO, std::ops::Add::add);
        (total.to_int() / limit).min(max_stacks)
    }

    /// Q — Grave Chill: steals enemy MS% & AS, granting them to Visage and nearby Familiars
    /// within `radius` (900u).
    pub(crate) fn cast_grave_chill(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::GRAVE_CHILL, target, None, false)
        else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, AbilityId::GRAVE_CHILL, true)
        {
            return true;
        }
        let dur = self.lv_ticks(caster, &VISAGE_GRAVE_CHILL_V.chill_duration, level);
        let rad = self.lv_aoe(caster, &VISAGE_GRAVE_CHILL_V.radius, level);

        self.apply_ability_stat_mod(
            uc.target,
            ModifierKind::stat_mod(
                EffectId::GRAVE_CHILL_DEBUFF,
                self.laid_stat(EffectId::GRAVE_CHILL_DEBUFF, caster, level)
                    .delta,
                ModFlags::NONE,
            ),
            Some(caster),
            AbilityId::GRAVE_CHILL,
            Some(dur),
        );

        let buff = ModifierKind::stat_mod(
            EffectId::GRAVE_CHILL_BUFF,
            self.laid_stat(EffectId::GRAVE_CHILL_BUFF, caster, level)
                .delta,
            ModFlags::NONE,
        );
        self.apply_grave_chill_buff(caster, caster, buff, dur);
        let reach = rules::units(rad);
        for familiar in self.visage_familiars_of(caster) {
            if self
                .pos(familiar)
                .is_some_and(|at| at.within(uc.from, reach))
            {
                self.apply_grave_chill_buff(caster, familiar, buff, dur);
            }
        }
        true
    }

    fn apply_grave_chill_buff(
        &mut self,
        caster: Entity,
        unit: Entity,
        buff: dotaoss_core::DeltaModifier,
        duration: u32,
    ) {
        self.apply_ability_stat_mod(
            unit,
            buff,
            Some(caster),
            AbilityId::GRAVE_CHILL,
            Some(duration),
        );
    }

    /// W — Soul Assumption: consumes accumulated soul charges and launches homing Magical
    /// projectile(s) (1 target, or 3 targets with L15L talent).
    pub(crate) fn cast_soul_assumption(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::SOUL_ASSUMPTION, target, None, false)
        else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, AbilityId::SOUL_ASSUMPTION, true)
        {
            return true;
        }
        // A bolt sent back is as strong as the one it answers, whose souls stay its caster's.
        let charges = if self.running_reflected_cast() && self.planar_redirect.is_none() {
            self.soul_assumption_charges(uc.target, level)
        } else {
            let charges = self.soul_assumption_charges(caster, level);
            self.visage.soul_damage.retain(|e| e.owner != caster);
            charges
        };
        let base = self.lv_int(caster, &VISAGE_SOUL_ASSUMPTION_V.soul_base_damage, level);
        let per_charge = self.lv_int(caster, &VISAGE_SOUL_ASSUMPTION_V.soul_charge_damage, level);
        let dmg = base + charges * per_charge;
        let speed = self
            .lv_int(caster, &VISAGE_SOUL_ASSUMPTION_V.bolt_speed, level)
            .max(1);
        let target_count = self
            .lv_int(caster, &VISAGE_SOUL_ASSUMPTION_V.target_count, level)
            .max(1) as usize;
        let targets = self.soul_assumption_targets(caster, uc, level, target_count);
        for victim in targets {
            self.spawn_spell_projectile(
                caster,
                victim,
                AbilityId::SOUL_ASSUMPTION,
                speed,
                true,
                dmg,
                DamageKind::Magical,
                0,
                None,
                0,
                0,
                true, // Immunity admission only. The resolved hit uses the spell’s resistance rule.
                false,
            );
        }
        true
    }

    fn soul_assumption_targets(
        &self,
        caster: Entity,
        cast: super::cast_helpers::UnitCast,
        level: usize,
        count: usize,
    ) -> Vec<Entity> {
        let mut targets = vec![cast.target];
        if count <= 1 {
            return targets;
        }
        let range =
            self.ability_cast_range(caster, AbilityId::SOUL_ASSUMPTION, (level + 1) as u8, false);
        let mut rng = self
            .rng
            .for_unit(Purpose::SoulAssumption, wire_id(caster), self.tick as u8);
        let mut candidates: Vec<_> = self
            .enemy_area_targets(caster, cast.from, crate::game::Radius::aoe(range), true)
            .into_iter()
            .filter(|&unit| unit != cast.target && self.can_see_of(caster, unit))
            .filter_map(|unit| {
                let distance = self.pos(unit)?.distance_squared(cast.from);
                Some((!self.is_hero(unit), distance, rng.next_u32(), unit))
            })
            .collect();
        candidates.sort_unstable();
        targets.extend(
            candidates
                .into_iter()
                .take(count - 1)
                .map(|(_, _, _, unit)| unit),
        );
        targets
    }

    pub(crate) fn cast_cloak_stone_form(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        // Dota 7.42a build 6997: Shard Stone Form requires Summon Familiars to be learned.
        let Some(level) = self
            .carried_level(caster, AbilityId::SUMMON_FAMILIARS)
            .checked_sub(1)
        else {
            return false;
        };
        let level = usize::from(level).min(2);
        let mut form = self.stone_form(caster, caster, AbilityId::CLOAK_STONE_FORM, level);
        let heal_pct = self.lv_int(
            caster,
            &VISAGE_GRAVEKEEPERS_CLOAK_V.shard_hp_restoration_pct,
            0,
        );
        let max_hp = self.stats.get(caster).map_or(1, |s| s.max_hp.to_int());
        let regen =
            i64::from(max_hp) * i64::from(heal_pct) * 10 * i64::from(rules::TICKS_PER_SECOND)
                / (100 * i64::from(form.stone_ticks.max(1)));
        form.hp_regen_tenths = regen.clamp(0, i64::from(i16::MAX)) as i16;
        self.queue_stone_form(form);
        true
    }

    /// The effect a Stone Form of `ability` wears: Visage's own, or a familiar's.
    fn stone_form_effect(ability: AbilityId) -> EffectId {
        if ability == AbilityId::CLOAK_STONE_FORM {
            EffectId::VISAGE_STONE_FORM
        } else {
            EffectId::FAMILIAR_STONE_FORM
        }
    }

    fn stone_form(
        &self,
        owner: Entity,
        unit: Entity,
        ability: AbilityId,
        level: usize,
    ) -> PendingStoneForm {
        let (radius, delay, damage, stun, stone) = if ability == AbilityId::CLOAK_STONE_FORM {
            let d = &VISAGE_CLOAK_STONE_FORM_V;
            (
                &d.stun_radius,
                &d.stun_delay,
                &d.stun_damage,
                &d.stun_duration,
                &d.stone_duration,
            )
        } else {
            let d = &VISAGE_SUMMON_FAMILIARS_STONE_FORM_V;
            (
                &d.stun_radius,
                &d.stun_delay,
                &d.stun_damage,
                &d.stun_duration,
                &d.stone_duration,
            )
        };
        PendingStoneForm {
            owner,
            unit,
            ability,
            delay_left: self.lv_ticks(owner, delay, level).max(1) as u16,
            stun_radius: self.lv_int(owner, radius, level),
            stun_damage: self.lv_int(owner, damage, level),
            stun_ticks: self.lv_ticks(owner, stun, level),
            stone_ticks: self.lv_ticks(owner, stone, level),
            hp_regen_tenths: self
                .laid_stat(Self::stone_form_effect(ability), owner, level)
                .delta
                .hp_regen_tenths(),
        }
    }

    fn queue_stone_form(&mut self, entry: PendingStoneForm) {
        self.visage
            .pending_stone_forms
            .retain(|p| p.unit != entry.unit);
        if self.visage.pending_stone_forms.len() >= MAX_PENDING_STONE_FORMS {
            self.visage.pending_stone_forms.remove(0);
        }
        self.visage.pending_stone_forms.push(entry);
    }

    /// F (Innate, Scepter-upgraded) — Silent as the Grave: grants Visage and Familiars flying
    /// movement + bonus MS (and Invisibility with Aghanim's Scepter), plus bonus attack damage.
    pub(crate) fn cast_silent_as_the_grave(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self.lv_ticks(caster, &VISAGE_SILENT_AS_THE_GRAVE_V.flight_duration, 0);
        let invis = self.lv_int(caster, &VISAGE_SILENT_AS_THE_GRAVE_V.invis, 0) > 0;
        let flags = ModFlags::INVISIBLE.when(invis);
        let buff = ModifierKind::stat_mod(
            EffectId::SILENT_AS_THE_GRAVE,
            self.laid_stat(EffectId::SILENT_AS_THE_GRAVE, caster, 0)
                .delta,
            flags,
        );
        self.apply_silent_as_the_grave(caster, buff, dur);
        true
    }

    fn apply_silent_as_the_grave(
        &mut self,
        caster: Entity,
        kind: dotaoss_core::DeltaModifier,
        duration: u32,
    ) {
        for unit in std::iter::once(caster).chain(self.visage_familiars_of(caster)) {
            self.apply_ability_stat_mod(
                unit,
                kind,
                Some(caster),
                AbilityId::SILENT_AS_THE_GRAVE,
                Some(duration),
            );
        }
    }

    pub(crate) fn break_silent_as_the_grave(&mut self, unit: Entity) -> bool {
        let Some(caster) = self.modifiers.get(unit).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::SILENT_AS_THE_GRAVE)?
                .source
        }) else {
            return false;
        };
        self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == EffectId::SILENT_AS_THE_GRAVE && h.source == Some(caster)
        });
        self.grant_silent_as_the_grave_bonus(caster, unit);
        if unit == caster {
            for familiar in self.visage_familiars_of(caster) {
                self.grant_silent_as_the_grave_bonus(caster, familiar);
            }
        }
        true
    }

    pub(crate) fn land_after_silent_as_the_grave(&mut self, unit: Entity) {
        self.ensure_stats(unit);
        if self.alive(unit)
            && self.stats.get(unit).is_some_and(|s| !s.flies)
            && let Some(at) = self.pos(unit)
        {
            let landed = self.resolve_landing_for(unit, at).at;
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.step_to(landed);
            }
        }
    }

    fn grant_silent_as_the_grave_bonus(&mut self, caster: Entity, unit: Entity) {
        let mut bonus = self
            .laid_stat(EffectId::SILENT_AS_THE_GRAVE_BONUS, caster, 0)
            .delta;
        let bonus_dur = self.lv_ticks(caster, &VISAGE_SILENT_AS_THE_GRAVE_V.bonus_duration, 0);
        if bonus.damage_bp <= 0 || bonus_dur == 0 {
            return;
        }
        // Dota 7.42a (build 7029): one still in its own flight has the bonus from that already.
        if self.has_effect(unit, EffectId::SILENT_AS_THE_GRAVE) {
            bonus = StatDelta::ZERO;
        }
        let bonus_mod =
            ModifierKind::stat_mod(EffectId::SILENT_AS_THE_GRAVE_BONUS, bonus, ModFlags::NONE);
        self.apply_ability_stat_mod(
            unit,
            bonus_mod,
            Some(caster),
            AbilityId::SILENT_AS_THE_GRAVE,
            Some(bonus_dur),
        );
    }

    pub(crate) fn cast_summon_familiars(&mut self, caster: Entity, level: usize) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        self.remove_visage_familiars(caster);
        let count = self
            .lv_int(caster, &VISAGE_SUMMON_FAMILIARS_V.familiar_count, level)
            .clamp(1, MAX_FAMILIARS_PER_OWNER as i32) as usize;
        let offsets = [(-80, 0), (80, 0), (0, -80)];
        for (x, y) in offsets.into_iter().take(count) {
            self.spawn_visage_familiar(
                caster,
                clamp_to_map(from + Vec2::from_ints(x, y)),
                level.min(2),
            );
        }
        true
    }

    pub(crate) fn cast_summon_or_recall_familiars(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        if !self.ability_auto_cast(caster, AbilityId::SUMMON_FAMILIARS) {
            return self
                .cast_summon_familiars(caster, level)
                .then_some(CooldownAdjust::None);
        }
        let remaining = self
            .abilities
            .get(caster)?
            .slots
            .iter()
            .find(|s| s.id == AbilityId::SUMMON_FAMILIARS)?
            .cooldown;
        let mut recalled = false;
        for familiar in self.visage_familiars_of(caster) {
            if let Some(slot) =
                self.familiar_ability_slot(familiar, AbilityId::SUMMON_FAMILIARS_RECALL)
            {
                recalled |= self.begin_ability(familiar, slot, Target::None);
            }
        }
        recalled.then_some(CooldownAdjust::Set(remaining))
    }

    fn remove_visage_familiars(&mut self, caster: Entity) {
        for familiar in self.visage_familiars_of(caster) {
            self.visage
                .pending_stone_forms
                .retain(|p| p.unit != familiar);
            self.visage.recalls.retain(|r| r.unit != familiar);
            self.timed_summons.0.retain(|s| s.entity != familiar);
            self.despawn(familiar);
        }
    }

    fn spawn_visage_familiar(&mut self, caster: Entity, pos: Vec2, level: usize) {
        let familiar = self.spawn_timed_summon(
            caster,
            AbilityId::SUMMON_FAMILIARS,
            &VISAGE_FAMILIAR_UNITS[level],
            pos,
            0,
            None,
            MAX_FAMILIARS_PER_OWNER,
        );
        let abilities = [
            (AbilityId::SUMMON_FAMILIARS_STONE_FORM, level as u8 + 1),
            (AbilityId::SUMMON_FAMILIARS_RECALL, 1),
            (
                AbilityId::GRAVEKEEPERS_CLOAK,
                self.carried_level(caster, AbilityId::GRAVEKEEPERS_CLOAK),
            ),
        ]
        .map(|(id, level)| AbilityState {
            id,
            level,
            cooldown: 0,
            auto_cast: false,
        });
        let mut slots = Vec::from(abilities);
        if let Some(book) = self.abilities.get_mut(familiar) {
            slots.append(&mut book.slots);
        }
        self.abilities.insert(
            familiar,
            AbilityBook {
                slots,
                ..AbilityBook::default()
            },
        );
        self.apply_familiar_cloak(familiar, caster, StatDelta::ZERO);
    }

    pub(crate) fn cast_stone_form_self_cast(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> bool {
        let Some(aim) = self.familiar_stone_form_aim(caster, target) else {
            return false;
        };
        let nearest = self
            .visage_familiars_of(caster)
            .into_iter()
            .filter_map(|unit| {
                let position = self.pos(unit)?;
                let slot =
                    self.familiar_ability_slot(unit, AbilityId::SUMMON_FAMILIARS_STONE_FORM)?;
                let ability = *self.abilities.get(unit)?.slot(usize::from(slot.0))?;
                let def = dotaoss_core::ability_def(ability.id)?;
                if self.cast_blocked(unit, ability, def).is_some()
                    || self.silenced(unit)
                    || self
                        .visage
                        .pending_stone_forms
                        .iter()
                        .any(|p| p.unit == unit)
                {
                    return None;
                }
                Some((position.distance_squared(aim), unit, slot))
            })
            .min();
        nearest.is_some_and(|(_, unit, slot)| self.begin_ability(unit, slot, Target::None))
    }

    pub(crate) fn familiar_stone_form_aim(&self, caster: Entity, target: Target) -> Option<Vec2> {
        if target == Target::None {
            return self.pos(caster);
        }
        if !self.ability_auto_cast(caster, AbilityId::STONE_FORM_SELF_CAST) {
            return None;
        }
        match target {
            Target::Pos(at) => Some(clamp_to_map(at)),
            Target::Unit(id) => self
                .of_wire(id)
                .filter(|&unit| self.alive(unit) && self.can_see_of(caster, unit))
                .and_then(|unit| self.pos(unit)),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    pub(crate) fn familiar_recall_cooldown(&self, owner: Entity) -> u32 {
        self.visage_familiars_of(owner)
            .into_iter()
            .filter_map(|unit| {
                let book = self.abilities.get(unit)?;
                book.slots
                    .iter()
                    .find(|slot| slot.id == AbilityId::SUMMON_FAMILIARS_RECALL)
                    .map(|slot| slot.cooldown)
            })
            .min()
            .unwrap_or(0)
    }

    fn familiar_ability_slot(&self, unit: Entity, id: AbilityId) -> Option<crate::game::BookSlot> {
        let index = self
            .abilities
            .get(unit)?
            .slots
            .iter()
            .position(|slot| slot.id == id)?;
        Some(crate::game::BookSlot::new(index as u8))
    }

    fn familiar_owner(&self, unit: Entity) -> Option<Entity> {
        self.timed_summons
            .iter()
            .find(|s| s.entity == unit && s.ability == AbilityId::SUMMON_FAMILIARS)
            .map(|s| s.owner)
    }

    pub(crate) fn cast_summon_familiars_stone_form(&mut self, unit: Entity, level: usize) -> bool {
        let Some(owner) = self.familiar_owner(unit) else {
            return false;
        };
        if self
            .visage
            .pending_stone_forms
            .iter()
            .any(|p| p.unit == unit)
        {
            return false;
        }
        let form = self.stone_form(owner, unit, AbilityId::SUMMON_FAMILIARS_STONE_FORM, level);
        self.queue_stone_form(form);
        true
    }

    pub(crate) fn cast_familiar_recall(&mut self, unit: Entity, _level: usize) -> bool {
        let Some(owner) = self.familiar_owner(unit).filter(|&owner| self.alive(owner)) else {
            return false;
        };
        if self.visage.recalls.iter().any(|r| r.unit == unit) {
            return false;
        }
        let delay = self.lv_ticks(unit, &VISAGE_SUMMON_FAMILIARS_RECALL_DURATION, 0);
        self.visage.recalls.push(FamiliarRecall {
            owner,
            unit,
            at_tick: self.tick.saturating_add(delay),
        });
        true
    }

    fn tick_visage_recalls(&mut self) {
        let recalls = std::mem::take(&mut self.visage.recalls);
        for recall in recalls {
            if !self.alive(recall.unit) || !self.alive(recall.owner) {
                continue;
            }
            if self.tick < recall.at_tick {
                self.visage.recalls.push(recall);
            } else if let Some(aim) = self.pos(recall.owner) {
                let at = self.resolve_landing_for(recall.unit, aim).at;
                self.place_unit(recall.unit, at, dotaoss_proto::RelocationCause::Teleport);
            }
        }
    }

    /// Damage hook for Visage: Soul Assumption charge accumulation & Gravekeeper's Cloak shedding.
    #[inline(never)]
    pub(crate) fn on_damage_visage(&mut self, felt: &[Landed]) {
        if felt.is_empty() {
            return;
        }
        let soul_carriers = self.collect_soul_carriers();
        let mut shed = Vec::new();
        for blow in felt {
            if blow.removal || blow.amount <= 0 {
                continue;
            }
            if !soul_carriers.is_empty() && self.is_non_illusion_hero(blow.target) {
                self.record_soul_assumption_damage(blow, &soul_carriers);
            }
            if let Some(lvl) = self.shed_cloak_layer(blow) {
                shed.push((blow.target, lvl));
            }
        }
        // Every blow was softened by the layers there were before the first of them.
        for (owner, lvl) in shed {
            self.sync_gravekeepers_cloak(owner, lvl);
        }
    }

    fn collect_soul_carriers(&self) -> Vec<(Entity, Vec2, i32, i32, i32, u32)> {
        let mut out = Vec::new();
        self.for_each_kit_carrying_hero(|u| {
            let Some(lvl) = self
                .carried_level(u, AbilityId::SOUL_ASSUMPTION)
                .checked_sub(1)
            else {
                return;
            };
            if !self.alive(u) {
                return;
            }
            let lvl = usize::from(lvl);
            let Some(pos) = self.pos(u) else {
                return;
            };
            out.push((
                u,
                pos,
                self.lv_aoe(u, &VISAGE_SOUL_ASSUMPTION_V.radius, lvl),
                self.lv_int(u, &VISAGE_SOUL_ASSUMPTION_V.damage_min, lvl),
                self.lv_int(u, &VISAGE_SOUL_ASSUMPTION_V.damage_max, lvl),
                self.lv_ticks(u, &VISAGE_SOUL_ASSUMPTION_V.stack_duration, lvl),
            ));
        });
        out
    }

    fn record_soul_assumption_damage(
        &mut self,
        blow: &Landed,
        carriers: &[(Entity, Vec2, i32, i32, i32, u32)],
    ) {
        let Some(source) = blow.source.filter(|&source| source != blow.target) else {
            return;
        };
        if !self.owner.contains(source) && self.kind.get(source) != Some(&UnitKind::Roshan) {
            return;
        }
        // What was dealt, whatever the hero's armor and resistances leave of it.
        let dealt = blow.amount(DamageBasis::AfterAmp).health();
        for &(owner, opos, rad, dmin, dmax, dur) in carriers {
            if (source == owner
                && blow.inflictor == Some(Inflictor::Ability(AbilityId::SOUL_ASSUMPTION)))
                || dealt < Fixed::from_int(dmin)
                || dealt > Fixed::from_int(dmax)
                || !blow.at.within(opos, rules::units(rad))
            {
                continue;
            }
            let count = self
                .visage
                .soul_damage
                .iter()
                .filter(|e| e.owner == owner)
                .count();
            if count >= MAX_SOUL_ENTRIES_PER_OWNER
                && let Some(idx) = self
                    .visage
                    .soul_damage
                    .iter()
                    .position(|e| e.owner == owner)
            {
                self.visage.soul_damage.remove(idx);
            }
            self.visage.soul_damage.push(SoulDamageEntry {
                owner,
                amount: dealt,
                remaining_ticks: dur.max(1),
            });
        }
    }

    /// Takes a layer off a Gravekeeper's Cloak that `blow` tears, and answers the cloak's rank.
    fn shed_cloak_layer(&mut self, blow: &Landed) -> Option<usize> {
        // Break leaves the cloak's layers on, and so they still come off.
        if !self.is_non_illusion_hero(blow.target) || !self.is_positive_hostile_harm(blow) {
            return None;
        }
        let lvl = self
            .carried_level(blow.target, AbilityId::GRAVEKEEPERS_CLOAK)
            .checked_sub(1)
            .map(usize::from)?;
        let min_dmg = self.lv_int(
            blow.target,
            &VISAGE_GRAVEKEEPERS_CLOAK_V.minimum_damage,
            lvl,
        );
        let max_layers = self
            .lv_int(blow.target, &VISAGE_GRAVEKEEPERS_CLOAK_V.max_layers, lvl)
            .clamp(1, MAX_CLOAK_RECOVERIES_PER_OWNER as i32) as usize;
        let lost = self
            .visage
            .cloak_recoveries
            .iter()
            .filter(|r| r.owner == blow.target)
            .count();
        if self.felt_without_cloak(blow) < Fixed::from_int(min_dmg) || lost >= max_layers {
            return None;
        }
        let rec = self
            .lv_ticks(blow.target, &VISAGE_GRAVEKEEPERS_CLOAK_V.recovery_time, lvl)
            .max(1);
        self.visage.cloak_recoveries.push(CloakRecovery {
            owner: blow.target,
            remaining_ticks: rec,
        });
        Some(lvl)
    }

    /// What `blow` would have left for its target's health had its Gravekeeper's Cloak taken nothing
    /// off it. Damage taken off adds up, so the cloak's share comes out of the sum.
    fn felt_without_cloak(&self, blow: &Landed) -> Fixed {
        let felt = blow.amount(DamageBasis::AfterMitigation);
        let taken_bp = self
            .stats
            .get(blow.target)
            .map_or(rules::NOMINAL_BP, |stats| stats.damage_taken_bp);
        let cloak_bp = self
            .modifiers
            .get(blow.target)
            .into_iter()
            .flat_map(|mods| mods.active())
            .find(|held| held.kind.effect_id() == EffectId::GRAVEKEEPERS_CLOAK)
            .map_or(0, |held| self.modifiers.delta(held).incoming_damage_bp);
        if taken_bp <= 0 {
            return felt.health();
        }
        felt.ratio(i64::from(taken_bp - cloak_bp), i64::from(taken_bp))
            .health()
    }

    /// The L20 talent reduces the armor of surviving attack targets.
    pub(crate) fn on_attack_landed_visage(&mut self, by: Entity, on: Entity, dealt: i32) {
        if dealt > 0 && self.alive(on) {
            self.apply_visage_armor_reduction(by, on);
        }
    }

    fn apply_visage_armor_reduction(&mut self, by: Entity, on: Entity) {
        let carrier = if self.carried_level(by, AbilityId::SUMMON_FAMILIARS) > 0 {
            Some(by)
        } else {
            self.familiar_owner(by)
        };
        let Some(owner) = carrier else {
            return;
        };
        let Some(lvl) = self
            .carried_level(owner, AbilityId::SUMMON_FAMILIARS)
            .checked_sub(1)
        else {
            return;
        };
        let lvl = usize::from(lvl);
        let red = self.lv_int(
            owner,
            &VISAGE_SUMMON_FAMILIARS_V.armor_reduction_per_hit,
            lvl,
        );
        let dur = self.lv_ticks(
            owner,
            &VISAGE_SUMMON_FAMILIARS_V.armor_reduction_duration,
            lvl,
        );
        if red <= 0 || dur == 0 {
            return;
        }
        let cur = self
            .modifiers
            .get(on)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::Stacks {
                        effect: EffectId::VISAGE_ARMOR_REDUCTION,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        self.apply_ability_stat_mod(
            on,
            ModifierKind::stacks_mod(
                EffectId::VISAGE_ARMOR_REDUCTION,
                Dispel::Basic,
                cur.saturating_add(1).min(20),
                20,
                self.laid_stat(EffectId::VISAGE_ARMOR_REDUCTION, owner, lvl)
                    .delta,
            ),
            Some(owner),
            AbilityId::SUMMON_FAMILIARS,
            Some(dur),
        );
    }

    /// Cleans all Visage state belonging to `entity` on `ResetHero`, death, or reincarnation.
    #[inline(never)]
    pub(crate) fn teardown_visage(&mut self, entity: Entity, full: bool) {
        self.visage
            .pending_stone_forms
            .retain(|p| p.unit != entity && (!full || p.owner != entity));
        if full {
            self.visage.soul_damage.retain(|e| e.owner != entity);
            self.visage.cloak_recoveries.retain(|r| r.owner != entity);
            self.remove_visage_familiars(entity);
        }
        self.visage
            .recalls
            .retain(|r| r.unit != entity && r.owner != entity);
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::VISAGE_STONE_FORM
                    | EffectId::FAMILIAR_STONE_FORM
                    | EffectId::SILENT_AS_THE_GRAVE
                    | EffectId::SILENT_AS_THE_GRAVE_BONUS
            )
        });
    }

    /// Per-tick pass for Visage: expires Soul Assumption damage & Cloak recoveries, syncs Cloak
    /// layers/aura for hero seats carrying Gravekeeper's Cloak, and resolves delayed Stone Forms.
    #[inline(never)]
    pub(crate) fn tick_visage(&mut self) {
        if !self.visage.soul_damage.is_empty() {
            self.visage.soul_damage.retain_mut(|e| {
                e.remaining_ticks = e.remaining_ticks.saturating_sub(1);
                e.remaining_ticks > 0
            });
        }
        self.tick_cloak_recoveries();
        self.tick_visage_recalls();
        for owner in self.kit_carrying_heroes() {
            if let Some(lvl) = self
                .carried_level(owner, AbilityId::GRAVEKEEPERS_CLOAK)
                .checked_sub(1)
                && self.alive(owner)
            {
                self.sync_gravekeepers_cloak(owner, usize::from(lvl));
            }
        }
        if !self.visage.pending_stone_forms.is_empty() {
            self.tick_visage_stone_forms();
        }
    }

    fn tick_cloak_recoveries(&mut self) {
        let recoveries = std::mem::take(&mut self.visage.cloak_recoveries);
        for mut recovery in recoveries {
            if !self.is_passive_broken(recovery.owner, AbilityId::GRAVEKEEPERS_CLOAK) {
                recovery.remaining_ticks = recovery.remaining_ticks.saturating_sub(1);
            }
            if recovery.remaining_ticks > 0 {
                self.visage.cloak_recoveries.push(recovery);
            }
        }
    }

    fn sync_gravekeepers_cloak(&mut self, owner: Entity, lvl: usize) {
        let max_layers = self
            .lv_int(owner, &VISAGE_GRAVEKEEPERS_CLOAK_V.max_layers, lvl)
            .clamp(0, MAX_CLOAK_RECOVERIES_PER_OWNER as i32);
        let rad = self.lv_aoe(owner, &VISAGE_GRAVEKEEPERS_CLOAK_V.radius, lvl);
        let lost = self
            .visage
            .cloak_recoveries
            .iter()
            .filter(|r| r.owner == owner)
            .count() as i32;
        // Break stops the cloak's layers from mending, and leaves those it has.
        let layers = (max_layers - lost).max(0);
        let protection = self.cloak_layers_stat(EffectId::GRAVEKEEPERS_CLOAK, owner, lvl, layers);
        let aura = self.cloak_layers_stat(EffectId::GRAVEKEEPERS_CLOAK_AURA, owner, lvl, layers);
        self.sync_cloak_protection(owner, layers, protection);
        self.sync_familiar_cloak_aura(owner, rad, aura);
    }

    /// What `effect` takes off the damage its wearer takes while `owner`'s cloak holds `layers`.
    fn cloak_layers_stat(
        &self,
        effect: EffectId,
        owner: Entity,
        lvl: usize,
        layers: i32,
    ) -> StatDelta {
        let values = self.caster_values(owner);
        let laying = Laying::new(lvl, &values).with_stacks(layers as u16);
        Self::effect_stat(effect, &laying).delta
    }

    fn sync_cloak_protection(&mut self, owner: Entity, layers: i32, protection: StatDelta) {
        let total_dr = -protection.incoming_damage_pct();
        let cur_cached = self.modifiers.get(owner).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == EffectId::GRAVEKEEPERS_CLOAK)
                    .then_some(self.modifiers.cached_radius(h).unwrap_or(-1))
            })
        });
        let desired = layers * 1000 + i32::from(total_dr);
        if layers > 0 && cur_cached != Some(desired) {
            self.put_stat_modifier(
                owner,
                Modifier::from_delta(
                    ModifierKind::stat_mod(
                        EffectId::GRAVEKEEPERS_CLOAK,
                        protection,
                        ModFlags::NONE,
                    ),
                    Some(owner),
                    Some(Inflictor::Ability(AbilityId::GRAVEKEEPERS_CLOAK)),
                    None,
                )
                .with_cached_radius(Some(desired)),
            );
        } else if layers == 0 && cur_cached.is_some() {
            self.remove_stat_modifiers_where(owner, crate::game::RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::GRAVEKEEPERS_CLOAK
            });
        }
    }

    fn sync_familiar_cloak_aura(&mut self, owner: Entity, rad: i32, aura: StatDelta) {
        let opos = self.pos(owner);
        let lim = rules::units(rad.max(0));
        for fam in self.visage_familiars_of(owner) {
            let in_range = opos
                .zip(self.pos(fam))
                .is_some_and(|(a, b)| a.within(b, lim));
            let fam_aura = if in_range { aura } else { StatDelta::ZERO };
            let cur = self.modifiers.get(fam).and_then(|m| {
                m.active().find_map(|h| {
                    (h.kind.effect_id() == EffectId::GRAVEKEEPERS_CLOAK_AURA)
                        .then_some(self.modifiers.cached_radius(h).unwrap_or(-1))
                })
            });
            if cur != Some(i32::from(-fam_aura.incoming_damage_pct())) {
                self.apply_familiar_cloak(fam, owner, fam_aura);
            }
        }
    }

    fn apply_familiar_cloak(&mut self, familiar: Entity, owner: Entity, aura: StatDelta) {
        self.put_stat_modifier(
            familiar,
            Modifier::from_delta(
                ModifierKind::stat_mod(EffectId::GRAVEKEEPERS_CLOAK_AURA, aura, ModFlags::NONE),
                Some(owner),
                Some(Inflictor::Ability(AbilityId::GRAVEKEEPERS_CLOAK)),
                None,
            )
            .with_cached_radius(Some(i32::from(-aura.incoming_damage_pct()))),
        );
    }

    fn tick_visage_stone_forms(&mut self) {
        let pending = std::mem::take(&mut self.visage.pending_stone_forms);
        let mut kept = Vec::with_capacity(pending.len());
        for mut p in pending {
            if !self.alive(p.unit) {
                continue;
            }
            p.delay_left = p.delay_left.saturating_sub(1);
            if p.delay_left == 0 {
                self.resolve_stone_form_drop(p);
            } else {
                kept.push(p);
            }
        }
        self.visage.pending_stone_forms = kept;
    }

    fn resolve_stone_form_drop(&mut self, p: PendingStoneForm) {
        if let Some(pos) = self.pos(p.unit) {
            let landed = self.resolve_landing_for(p.unit, pos).at;
            if let Some(tr) = self.transform.get_mut(p.unit) {
                tr.step_to(landed);
            }
            for enemy in self.enemy_area_targets(
                p.owner,
                landed,
                crate::game::Radius::aoe(p.stun_radius),
                true,
            ) {
                if p.stun_damage > 0 {
                    self.push_spell_hit(
                        Some(p.owner),
                        p.ability,
                        enemy,
                        p.stun_damage,
                        DamageKind::Magical,
                    );
                }
                self.apply_ability_stat_mod(
                    enemy,
                    ModifierKind::Stunned,
                    Some(p.owner),
                    p.ability,
                    Some(p.stun_ticks),
                );
            }
        }
        let effect = Self::stone_form_effect(p.ability);
        self.apply_ability_stat_mod(
            p.unit,
            ModifierKind::stat_mod(
                effect,
                Self::effect_stat(
                    effect,
                    &Laying::unbonused(0).with_kept(&[i32::from(p.hp_regen_tenths)]),
                )
                .delta,
                ModFlags::NONE,
            ),
            Some(p.owner),
            p.ability,
            Some(p.stone_ticks),
        );
    }
}
