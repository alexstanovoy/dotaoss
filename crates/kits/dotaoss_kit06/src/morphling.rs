use dotaoss_core::heroes::morphling::{MORPH_HUD, data as d};
use dotaoss_core::{Lv, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Target};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::morphling::{MAX_MORPH_ECHOES, lay_morph_form, own_mod};
use dotaoss_sim::game::{
    AbilityBook, AbilityState, AdaptiveStrike, CastCx, CastResult, HudSlots, MAX_ADAPTIVE_STRIKES,
    MAX_MORPHLINGS, MAX_WAVEFORMS, MorphEcho, MorphForm, ShiftedPoints, SlotProvenance,
    StatOverlay, WENT_OFF, Waveform, World, in_batch, plain,
};

#[dotaoss_derive::kit(MorphlingKit)]
impl World {
    /// Waveform: Morphling surges to a point, invulnerable and phased, hitting every enemy it passes.
    pub fn cast_waveform(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (from, to, _) = self.point_aimed(cast)?;
        let data = &d::MORPHLING_WAVEFORM_V;
        let speed = self.lv_int(caster, &data.speed, level).max(1);
        let step = Self::invoker_step(speed);
        let distance = dotaoss_core::isqrt64(from.distance_squared(to));
        // Dota 7.42a build 6997: Waveform travels in complete per-tick steps inside the aimed
        // distance (`floor(distance * TICKS_PER_SECOND / speed)` steps).
        let steps = u32::try_from(
            distance * i64::from(rules::TICKS_PER_SECOND) / i64::from(rules::units(speed).raw),
        )
        .unwrap_or(0);
        let surge = own_mod(Ef::WAVEFORM);
        self.lay_mod(caster, surge, caster, Ab::WAVEFORM, steps.max(1) + 1);
        self.ensure_stats(caster);
        if self.morphling.waveforms.len() >= MAX_WAVEFORMS {
            self.morphling.waveforms.remove(0);
        }
        self.morphling.waveforms.retain(|wave| wave.owner != caster);
        let wave = Waveform {
            owner: caster,
            to,
            step,
            steps_left: u16::try_from(steps).unwrap_or(u16::MAX),
            radius: self.lv_aoe(caster, &data.width, level),
            damage: self.lv_int(caster, &data.ability_damage, level),
            attacks: self.lv_int(caster, &data.process_procs, level) > 0,
            hit: Vec::new(),
        };
        self.morphling.waveforms.push(wave);
        WENT_OFF
    }

    /// Adaptive Strike: a bolt whose damage grows with Agility over Strength and whose stun
    /// and knockback grow with Strength over Agility, each from its least at a ratio of one
    /// half to its most at three halves.
    pub fn cast_adaptive_strike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let data = &d::MORPHLING_ADAPTIVE_STRIKE_AGI_V;
        let attributes = self
            .stats
            .get(caster)
            .map(|s| s.attributes)
            .unwrap_or_default();
        let (agility, strength) = (
            attributes.agility.raw.max(1),
            attributes.strength.raw.max(1),
        );
        let lerp = |least: &Lv, most: &Lv, over: i32, under: i32| {
            let (least, most) = (
                self.lv(caster, least, level).0,
                self.lv(caster, most, level).0,
            );
            // Thousandths of the way from a ratio of 0.5 to one of 1.5.
            let share = (i64::from(over) * 1000 / i64::from(under) - 500).clamp(0, 1000);
            i64::from(least) + (i64::from(most) - i64::from(least)) * share / 1000
        };
        let multiplier = lerp(&data.damage_min, &data.damage_max, agility, strength);
        let damage = self.lv_int(caster, &data.damage_base, level)
            + i32::try_from(i64::from(attributes.agility.to_int()) * multiplier / 1000)
                .unwrap_or(0);
        let stun = lerp(&data.stun_min, &data.stun_max, strength, agility);
        let stun_ticks = dotaoss_core::Ms(u32::try_from(stun).unwrap_or(0)).ticks();
        let knockback = lerp(&data.knockback_min, &data.knockback_max, strength, agility) / 1000;
        let speed = self.lv_int(caster, &data.projectile_speed, level).max(1);
        let distance =
            dotaoss_core::isqrt64(uc.from.distance_squared(uc.to)) / i64::from(Fixed::ONE.raw);
        let land_in = u32::try_from(
            (distance * i64::from(rules::TICKS_PER_SECOND) + i64::from(speed) - 1)
                / i64::from(speed),
        )
        .unwrap_or(0)
        .max(1);
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::ADAPTIVE_STRIKE,
            speed,
            true,
            damage,
            dotaoss_proto::DamageKind::Magical,
            u16::try_from(stun_ticks.max(1)).unwrap_or(u16::MAX),
            None,
            0,
            0,
            false,
            true,
        );
        if self.morphling.strikes.len() >= MAX_ADAPTIVE_STRIKES {
            self.morphling.strikes.remove(0);
        }
        let knockback_ticks = self.lv_ticks(caster, &data.knockback_duration, level);
        self.morphling.strikes.push(AdaptiveStrike {
            owner: caster,
            target: uc.target,
            land_in,
            damage,
            stun_ticks,
            knockback: i32::try_from(knockback).unwrap_or(0),
            knockback_ticks,
        });
        WENT_OFF
    }

    /// Attribute Shift: turning one shift on turns the other off; Aghanim's Shard lets it start
    /// while stunned.
    pub fn cast_attribute_shift(
        &mut self,
        caster: Entity,
        level: usize,
        toward_agility: bool,
    ) -> bool {
        let (ability, effect, other) = if toward_agility {
            (
                Ab::ATTRIBUTE_SHIFT_AGI,
                Ef::ATTRIBUTE_SHIFT_AGI,
                Ef::ATTRIBUTE_SHIFT_STR,
            )
        } else {
            (
                Ab::ATTRIBUTE_SHIFT_STR,
                Ef::ATTRIBUTE_SHIFT_STR,
                Ef::ATTRIBUTE_SHIFT_AGI,
            )
        };
        let castable_while_stunned = if toward_agility {
            &d::MORPHLING_MORPH_AGI_V.castable_while_stunned
        } else {
            &d::MORPHLING_MORPH_STR_V.castable_while_stunned
        };
        let stunned = self.held(caster);
        if stunned && self.lv_int(caster, castable_while_stunned, level) == 0 {
            return false;
        }
        let was_on = self.has_effect(caster, effect);
        self.remove_modifiers_where(
            caster,
            dotaoss_sim::game::RemovalReason::Replaced,
            |m| matches!(m.kind.effect_id(), id if id == effect || id == other),
        );
        if !was_on {
            let toggle = own_mod(effect);
            self.apply_ability_mod(caster, toggle, Some(caster), ability, None);
            if !self
                .morphling
                .shifted
                .iter()
                .any(|held| held.owner == caster)
                && self.morphling.shifted.len() < MAX_MORPHLINGS
            {
                let points = ShiftedPoints {
                    owner: caster,
                    agility: Fixed::ZERO,
                    progress: 0,
                };
                self.morphling.shifted.push(points);
            }
        }
        self.ensure_stats(caster);
        true
    }

    pub fn cast_shift_agility(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        plain(self.cast_attribute_shift(caster, level, true))
    }

    pub fn cast_shift_strength(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        plain(self.cast_attribute_shift(caster, level, false))
    }
}

#[dotaoss_derive::kit(MorphlingKit2)]
impl World {
    /// Morph: lays the target hero's basic abilities, at their ranks, over Morphling's HUD
    /// slots 0, 1 and 2, its innate hidden behind them and the toggle at 5. Its ultimate is not
    /// copied, and Morphling keeps its own body. With Scepter the copied unit-target spells
    /// are echoed after a short delay.
    pub fn cast_morph(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if !self.is_primary_hero(uc.target) {
            return None;
        }
        let (Some(shape), Some(def)) =
            (self.stats.get(uc.target).copied(), self.def.get(uc.target))
        else {
            return None;
        };
        let base_range = Fixed::from_int(def.0.attack_range);
        let base_move_speed = Fixed::from_int(def.0.move_speed);
        self.revert_morph(caster);
        // A form the match has no room to remember could never be reverted: refuse it before
        // the book or the HUD changes.
        if self.morphling.forms.len() >= MAX_MORPHLINGS {
            return None;
        }
        let copied = self.morph_copies(caster, uc.target);
        let own_hud = self.own_hud_with_toggle(caster)?;
        let mut form_hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
        let laid = self.edit_ability_book(caster, |book| {
            form_hud = lay_morph_form(book, &copied, &own_hud);
            book.set_hud_slots(form_hud)
        });
        if !laid {
            return None;
        }
        for (state, _) in &copied {
            if let Some(saved) = self.morphling.remembered_charges(caster, state.id) {
                self.restore_charge_history(caster, state.id, saved);
            }
        }
        self.adopt_kez_stance(caster, uc.target);
        let duration = self.lv_ticks(caster, &d::MORPHLING_REPLICATE_V.duration, level);
        let worn = own_mod(Ef::MORPH);
        self.lay_mod(caster, worn, caster, Ab::MORPH, duration);
        let expires_at = self.tick + duration;
        self.morphling.forms.push(MorphForm {
            owner: caster,
            expires_at,
            worn: true,
            own_hud,
            form_hud,
            primary_attribute: shape.primary.map(|attribute| attribute as u8),
            projectile_speed: shape.projectile_speed,
            attack_range: base_range,
            move_speed: base_move_speed,
        });
        self.ensure_stats(caster);
        WENT_OFF
    }

    pub fn queue_morph_echoes(&mut self, caster: Entity, slot: usize, ability: Ab, target: Target) {
        if !dotaoss_core::morph_echoable(ability) {
            return;
        }
        let Some(target) = self
            .unit_aimed_at(target)
            .filter(|_| matches!(target, Target::Unit(_)))
        else {
            return;
        };
        if !self.abilities.get(caster).is_some_and(|book| {
            matches!(book.provenance(slot), SlotProvenance::MorphedOverlay { .. })
        }) || !self
            .morphling
            .forms
            .iter()
            .any(|form| form.owner == caster && form.worn)
            || !self.has_scepter(caster)
        {
            return;
        }

        let value = |key| self.talented(caster, d::MORPHLING_REPLICATE.value(key), 0);
        let count = value("scepter_echo_count").trunc().clamp(0, 2);
        let delay = value("scepter_echo_cast_delay").secs().ticks();
        let first = value("scepter_echo_damage_outgoing_pct").trunc();
        let falloff = value("scepter_echo_damage_falloff_pct").trunc();
        let retarget_radius = rules::units(value("scepter_echo_retarget_radius").trunc());
        let Some((center, side)) = self.pos(target).zip(self.team.get(target).copied()) else {
            return;
        };
        for index in 0..count {
            if self.morphling.echoes.len() >= MAX_MORPH_ECHOES {
                break;
            }
            self.morphling.echoes.push(MorphEcho {
                caster,
                target,
                ability,
                due_at: self.tick + (index as u32 + 1) * delay,
                origin: dotaoss_sim::game::CastOrigin::Echo {
                    potency_pct: (first - index * falloff).clamp(0, 100) as u8,
                },
                retarget_radius,
                center,
                side,
            });
        }
    }

    pub fn tick_morph_echoes(&mut self) {
        let mut echoes = std::mem::take(&mut self.morphling.echoes);
        echoes.retain(|&echo| {
            if echo.due_at > self.tick {
                return true;
            }
            let level = self.carried_level(echo.caster, echo.ability);
            if level > 0
                && self.alive(echo.caster)
                && self
                    .morphling
                    .forms
                    .iter()
                    .any(|form| form.owner == echo.caster && form.worn)
            {
                let cause = dotaoss_proto::Inflictor::Ability(echo.ability);
                self.within_cast_of(echo.caster, cause, echo.origin, |world| {
                    world.cast_morph_echo(echo, level);
                });
            }
            false
        });
        self.morphling.echoes = echoes;
    }

    fn cast_morph_echo(&mut self, echo: MorphEcho, level: u8) {
        let center = self.pos(echo.target).unwrap_or(echo.center);
        let side = self.team.get(echo.target).copied().unwrap_or(echo.side);
        let aim = |unit| Target::Unit(dotaoss_sim::game::wire_id(unit));
        let valid = |unit| {
            self.can_see_of(echo.caster, unit)
                && self
                    .validate_unit_cast(echo.caster, echo.ability, aim(unit), None, false)
                    .is_some()
        };
        let other = self
            .positioned_within(center, echo.retarget_radius)
            .into_iter()
            .filter(|&unit| {
                unit != echo.target
                    && unit != echo.caster
                    && self.team.get(unit) == Some(&side)
                    && valid(unit)
            })
            .min_by_key(|&unit| self.pos(unit).map(|at| at.distance_squared(center)));
        let Some(target) = other
            .or_else(|| valid(echo.target).then_some(echo.target))
            .map(aim)
        else {
            return;
        };
        if let Some(def) = dotaoss_core::ability_def(echo.ability)
            && self
                .block_aimed_ability(echo.caster, def, target, false)
                .is_some_and(|shield| !shield.blocked)
        {
            self.apply_ability_cast_from(echo.caster, echo.ability, level, target, echo.origin);
        }
    }

    /// What Morph copies from `hero` onto `caster`: its first three shown non-ultimate spells at
    /// their ranks, each with its HUD slot, and its innate with none. A companion action comes
    /// with its spell, never as a spell of its own, and a Shard or Scepter ability only to a
    /// `caster` holding that item (`morphling_replicate_Note1`).
    fn morph_copies(&self, caster: Entity, hero: Entity) -> Vec<(AbilityState, Option<u8>)> {
        let mut copies = Vec::new();
        let Some(book) = self.abilities.get(hero) else {
            return copies;
        };
        let innate = self.hero_innate(hero);
        let (shard, scepter) = (self.has_shard(caster), self.has_scepter(caster));
        let companion = |id: Ab| {
            book.slots
                .iter()
                .any(|spell| dotaoss_core::companion_actions(spell.id).contains(&id))
        };
        let mut slot = 0u8;
        for index in self.visible_ability_slots(hero, book) {
            let held = &book.slots[index];
            let Some(def) = dotaoss_core::ability_def(held.id) else {
                continue;
            };
            if def.ultimate
                || def.innate
                || Some(held.id) == innate
                || slot > 2
                || held.level == 0
                || (def.granted_by_shard && !shard)
                || (def.granted_by_scepter && !scepter)
                || companion(held.id)
            {
                continue;
            }
            copies.push((
                AbilityState {
                    cooldown: 0,
                    auto_cast: false,
                    ..*held
                },
                Some(slot),
            ));
            slot += 1;
        }
        let innates = book.slots.iter().filter(|held| {
            Some(held.id) == innate
                || dotaoss_core::ability_def(held.id).is_some_and(|def| def.innate)
        });
        for held in innates.filter(|held| held.level > 0) {
            copies.push((
                AbilityState {
                    cooldown: 0,
                    auto_cast: false,
                    ..*held
                },
                None,
            ));
        }
        // A hero's innate may live on its body rather than in its book.
        if let Some(id) = innate.filter(|&id| copies.iter().all(|(held, _)| held.id != id)) {
            let held = AbilityState {
                id,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            };
            copies.push((held, None));
        }
        copies
    }

    /// Morphling's own HUD with the Morph toggle in place of Morph.
    fn own_hud_with_toggle(&self, unit: Entity) -> Option<HudSlots> {
        let book = self.abilities.get(unit)?;
        let mut hud = match book.explicit_hud() {
            Some(hud) => *hud,
            None => {
                let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
                for (at, index) in self
                    .visible_ability_slots(unit, book)
                    .into_iter()
                    .enumerate()
                    .take(hud.len())
                {
                    hud[at] = u8::try_from(index).ok();
                }
                hud
            }
        };
        let find = |id: Ab| {
            book.slots
                .iter()
                .position(|held| held.id == id)
                .and_then(|at| u8::try_from(at).ok())
        };
        let toggle = find(Ab::MORPH_REPLICATE)?;
        let morph = find(Ab::MORPH)?;
        match hud.iter().position(|&entry| entry == Some(morph)) {
            Some(at) => hud[at] = Some(toggle),
            None => hud[usize::from(MORPH_HUD)] = Some(toggle),
        }
        Some(hud)
    }

    /// Morph Replicate: trades between Morphling's own abilities and the copied form's.
    pub fn cast_morph_replicate(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let form = self
            .morphling
            .forms
            .iter_mut()
            .find(|form| form.owner == caster)?;
        form.worn = !form.worn;
        let hud = if form.worn {
            form.form_hud
        } else {
            form.own_hud
        };
        let changed = self.edit_ability_book(caster, |book| book.set_hud_slots(hud));
        self.ensure_stats(caster);
        plain(changed)
    }

    /// Ends a Morph: the copied abilities leave the book, taking what they left on Morphling with
    /// them ([`World::on_ability_lost`]), and Morph returns to its slot.
    pub fn revert_morph(&mut self, unit: Entity) {
        let Some(at) = self
            .morphling
            .forms
            .iter()
            .position(|form| form.owner == unit)
        else {
            return;
        };
        let form = self.morphling.forms.remove(at);
        self.morphling.echoes.retain(|echo| echo.caster != unit);
        let mut own = form.own_hud;
        let find = |book: &AbilityBook, id: Ab| {
            book.slots
                .iter()
                .position(|held| held.id == id)
                .and_then(|at| u8::try_from(at).ok())
        };
        if let Some(book) = self.abilities.get(unit)
            && let (Some(toggle), Some(morph)) =
                (find(book, Ab::MORPH_REPLICATE), find(book, Ab::MORPH))
            && let Some(slot) = own.iter().position(|&entry| entry == Some(toggle))
        {
            own[slot] = Some(morph);
        }
        self.remember_morphed_charges(unit);
        self.edit_ability_book_losing(unit, |book| {
            book.remove_grants(|source| matches!(source, SlotProvenance::MorphedOverlay { .. }));
            book.set_hud_slots(own)
        });
        self.remove_effect(unit, dotaoss_sim::game::RemovalReason::Expired, Ef::MORPH);
        self.drop_kez_stance(unit);
        self.ensure_stats(unit);
    }

    fn remember_morphed_charges(&mut self, unit: Entity) {
        let Some(book) = self.abilities.get(unit) else {
            return;
        };
        let mut remembered = [None; dotaoss_sim::game::MAX_MORPH_CHARGE_HISTORY_PER_OWNER];
        let mut count = 0;
        for (at, slot) in book.slots.iter().enumerate() {
            if !matches!(book.provenance(at), SlotProvenance::MorphedOverlay { .. }) {
                continue;
            }
            if let Some(charges) = self.snapshot_charge_history(unit, slot.id)
                && count < remembered.len()
            {
                remembered[count] = Some(dotaoss_sim::game::MorphedChargeHistory {
                    owner: unit,
                    ability: slot.id,
                    charges,
                });
                count += 1;
            }
        }
        for held in remembered.into_iter().flatten() {
            self.morphling.remember_charges(held);
        }
    }
}

#[dotaoss_derive::kit(MorphlingKit3)]
impl World {
    /// Ebb and Flow's [`StatOverlay`]s for the units of `only` (sorted; every unit when `None`):
    /// shares of Morphling's current Agility become attack range and movement speed, and of his
    /// current Strength cast range and slow resistance. Break suppresses it; a Morph keeps it,
    /// as it keeps his body.
    pub fn gather_ebb_and_flow(
        &mut self,
        only: Option<&[Entity]>,
        overlays: &mut Vec<(Entity, StatOverlay)>,
    ) {
        use dotaoss_sim::game::carriers::Carrier;
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::EBB_AND_FLOW), false);
        for &unit in holders.iter().filter(|&&unit| in_batch(only, unit)) {
            let broken = self
                .modifiers
                .get(unit)
                .is_some_and(dotaoss_sim::game::has_break);
            if broken || self.carried_level(unit, Ab::EBB_AND_FLOW) == 0 {
                continue;
            }
            let data = &d::MORPHLING_EBB_AND_FLOW_V;
            let share = |value: &Lv| value.first().int();
            let overlay = StatOverlay::EbbAndFlow {
                range: share(&data.attack_range_per_agi),
                speed: share(&data.move_speed_per_agi),
                cast: share(&data.cast_range_per_str),
                resist: share(&data.slow_resist_per_str),
            };
            overlays.push((unit, overlay));
        }
        self.recycle_entity_snapshot(holders);
    }
}
