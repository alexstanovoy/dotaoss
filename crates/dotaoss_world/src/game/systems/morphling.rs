//! Morphling (`npc_dota_hero_morphling`): Waveform, Adaptive Strike, Attribute Shift and
//! Morph. What the casts leave running is ticked in `morphling_ticks`.

use dotaoss_core::heroes::morphling::{MORPH_HUD, SHIFT_HUD, data as d};
use dotaoss_core::{Lv, ModFlags, ModifierKind, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Target};

const MAX_MORPH_ECHOES: usize = 4 * MAX_MORPHLINGS;

use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, AdaptiveStrike, HudSlots, MAX_ADAPTIVE_STRIKES, MAX_MORPHLINGS,
    MAX_WAVEFORMS, MorphEcho, MorphForm, ShiftedPoints, SlotProvenance, StatOverlay, Waveform,
    World, in_batch,
};

/// HUD slots a body's other visible abilities fill around the two shifts and its ultimate.
const OTHER_HUD: [usize; 5] = [0, 1, 2, 6, 7];

/// Gives a book holding both Attribute Shifts the Oracle B17 HUD: its other visible abilities
/// from slot 0, the shifts at 3 and 4, and its ultimate at 5.
pub(crate) fn lay_out_shifts(book: &mut AbilityBook) {
    let find = |id: Ab| book.slots.iter().position(|held| held.id == id);
    let (Some(agility), Some(strength)) =
        (find(Ab::ATTRIBUTE_SHIFT_AGI), find(Ab::ATTRIBUTE_SHIFT_STR))
    else {
        return;
    };
    if book.explicit_hud().is_some() {
        return;
    }
    let shown = |at: usize| {
        let id = book.slots[at].id;
        !dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
            && dotaoss_core::ability_def(id).is_some_and(|def| !def.hidden)
            && at != agility
            && at != strength
    };
    let ultimate = (0..book.slots.len()).find(|&at| {
        shown(at) && dotaoss_core::ability_def(book.slots[at].id).is_some_and(|def| def.ultimate)
    });
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    let others = (0..book.slots.len()).filter(|&at| shown(at) && Some(at) != ultimate);
    for (position, at) in OTHER_HUD.into_iter().zip(others) {
        hud[position] = u8::try_from(at).ok();
    }
    hud[usize::from(SHIFT_HUD[0])] = u8::try_from(agility).ok();
    hud[usize::from(SHIFT_HUD[1])] = u8::try_from(strength).ok();
    hud[usize::from(MORPH_HUD)] = ultimate.and_then(|at| u8::try_from(at).ok());
    let laid = book.set_hud_slots(hud);
    debug_assert!(laid, "the shift HUD names held entries once each");
}

/// HUD slots a form's companion actions take, in order, beside its three copied spells at 0, 1
/// and 2 and the toggle at 5.
const FORM_COMPANION_HUD: [usize; 4] = [3, 4, 6, 7];

/// Lays a Morph form into `book`: each copied entry (`copied`, with its HUD slot) and the
/// companion actions of each, all of one grant, then the toggle where `own_hud` holds it. Gives
/// the form's HUD.
fn lay_morph_form(
    book: &mut AbilityBook,
    copied: &[(AbilityState, Option<u8>)],
    own_hud: &HudSlots,
) -> HudSlots {
    let mut hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
    // The toggle keeps the slot Morph had: 5 on Morphling, anywhere on a drafted body.
    let toggle = book
        .slots
        .iter()
        .position(|held| held.id == Ab::MORPH_REPLICATE)
        .and_then(|at| u8::try_from(at).ok());
    let toggle_at = own_hud
        .iter()
        .position(|&entry| entry.is_some() && entry == toggle);
    let mut companion_slots = FORM_COMPANION_HUD
        .into_iter()
        .filter(|&place| Some(place) != toggle_at);
    for (original_slot, (held, shown)) in copied.iter().enumerate() {
        let source = SlotProvenance::MorphedOverlay {
            original_slot: u8::try_from(original_slot).unwrap_or(u8::MAX),
        };
        let Some(entry) = book.push_entry(*held, source) else {
            continue;
        };
        let Some(at) = shown else {
            continue;
        };
        hud[usize::from(*at)] = Some(entry);
        let pushed = book.push_companions(*held, source, std::iter::empty());
        for companion in pushed.into_iter().flatten() {
            if let Some(place) = companion_slots.next() {
                hud[place] = u8::try_from(companion).ok();
            }
        }
    }
    if let Some(at) = toggle_at {
        hud[at] = toggle;
    }
    hud
}

/// A self buff of Morphling's.
fn own_mod(effect: Ef) -> dotaoss_core::DeltaModifier {
    ModifierKind::state(effect, ModFlags::NONE)
}

impl World {
    /// Waveform: Morphling surges to a point, invulnerable and phased, hitting every enemy it passes.
    pub(crate) fn cast_waveform(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::WAVEFORM, target, None)
        else {
            return false;
        };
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
        self.apply_ability_mod(
            caster,
            surge,
            Some(caster),
            Ab::WAVEFORM,
            Some(steps.max(1) + 1),
        );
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
        true
    }

    /// Adaptive Strike: a bolt whose damage grows with Agility over Strength and whose stun
    /// and knockback grow with Strength over Agility, each from its least at a ratio of one
    /// half to its most at three halves.
    pub(crate) fn cast_adaptive_strike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::ADAPTIVE_STRIKE, target, None, false)
        else {
            return false;
        };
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
        true
    }

    /// Attribute Shift: turning one shift on turns the other off; Aghanim's Shard lets it start
    /// while stunned.
    pub(crate) fn cast_attribute_shift(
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
        let was_on = self.has_morphling_effect(caster, effect);
        self.remove_modifiers_where(
            caster,
            crate::game::RemovalReason::Replaced,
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

    pub(crate) fn cast_shift_agility(&mut self, caster: Entity, level: usize) -> bool {
        self.cast_attribute_shift(caster, level, true)
    }

    pub(crate) fn cast_shift_strength(&mut self, caster: Entity, level: usize) -> bool {
        self.cast_attribute_shift(caster, level, false)
    }

    pub(crate) fn has_morphling_effect(&self, unit: Entity, effect: Ef) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|on_it| on_it.active().any(|m| m.kind.effect_id() == effect))
    }
}

impl World {
    /// Morph: lays the target hero's basic abilities, at their ranks, over Morphling's HUD
    /// slots 0, 1 and 2, its innate hidden behind them and the toggle at 5. Its ultimate is not
    /// copied, and Morphling keeps its own body. With Scepter the copied unit-target spells
    /// are echoed after a short delay.
    pub(crate) fn cast_morph(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::MORPH, target, None, false) else {
            return false;
        };
        if !self.is_primary_hero(uc.target) {
            return false;
        }
        let (Some(shape), Some(def)) =
            (self.stats.get(uc.target).copied(), self.def.get(uc.target))
        else {
            return false;
        };
        let base_range = Fixed::from_int(def.0.attack_range);
        let base_move_speed = Fixed::from_int(def.0.move_speed);
        self.revert_morph(caster);
        // A form the match has no room to remember could never be reverted: refuse it before
        // the book or the HUD changes.
        if self.morphling.forms.len() >= MAX_MORPHLINGS {
            return false;
        }
        let copied = self.morph_copies(caster, uc.target);
        let Some(own_hud) = self.own_hud_with_toggle(caster) else {
            return false;
        };
        let mut form_hud: HudSlots = [None; dotaoss_proto::game_limits::MAX_ABILITY_SLOTS];
        let laid = self.edit_ability_book(caster, |book| {
            form_hud = lay_morph_form(book, &copied, &own_hud);
            book.set_hud_slots(form_hud)
        });
        if !laid {
            return false;
        }
        for (state, _) in &copied {
            if let Some(saved) = self.morphling.remembered_charges(caster, state.id) {
                self.restore_charge_history(caster, state.id, saved);
            }
        }
        self.adopt_kez_stance(caster, uc.target);
        let duration = self.lv_ticks(caster, &d::MORPHLING_REPLICATE_V.duration, level);
        let worn = own_mod(Ef::MORPH);
        self.apply_ability_mod(caster, worn, Some(caster), Ab::MORPH, Some(duration));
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
        true
    }

    pub(super) fn queue_morph_echoes(
        &mut self,
        caster: Entity,
        slot: usize,
        ability: Ab,
        target: Target,
    ) {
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
                origin: crate::game::CastOrigin::Echo {
                    potency_pct: (first - index * falloff).clamp(0, 100) as u8,
                },
                retarget_radius,
                center,
                side,
            });
        }
    }

    pub(super) fn tick_morph_echoes(&mut self) {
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
        let aim = |unit| Target::Unit(crate::game::wire_id(unit));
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
    pub(crate) fn cast_morph_replicate(&mut self, caster: Entity) -> bool {
        let Some(form) = self
            .morphling
            .forms
            .iter_mut()
            .find(|form| form.owner == caster)
        else {
            return false;
        };
        form.worn = !form.worn;
        let hud = if form.worn {
            form.form_hud
        } else {
            form.own_hud
        };
        let changed = self.edit_ability_book(caster, |book| book.set_hud_slots(hud));
        self.ensure_stats(caster);
        changed
    }

    /// Ends a Morph: the copied abilities leave the book, taking what they left on Morphling with
    /// them ([`World::on_ability_lost`]), and Morph returns to its slot.
    pub(crate) fn revert_morph(&mut self, unit: Entity) {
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
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Expired, |m| {
            m.kind.effect_id() == Ef::MORPH
        });
        self.drop_kez_stance(unit);
        self.ensure_stats(unit);
    }

    fn remember_morphed_charges(&mut self, unit: Entity) {
        let Some(book) = self.abilities.get(unit) else {
            return;
        };
        let mut remembered = [None; crate::game::MAX_MORPH_CHARGE_HISTORY_PER_OWNER];
        let mut count = 0;
        for (at, slot) in book.slots.iter().enumerate() {
            if !matches!(book.provenance(at), SlotProvenance::MorphedOverlay { .. }) {
                continue;
            }
            if let Some(charges) = self.snapshot_charge_history(unit, slot.id)
                && count < remembered.len()
            {
                remembered[count] = Some(crate::game::MorphedChargeHistory {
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

impl World {
    /// Ebb and Flow's [`StatOverlay`]s for the units of `only` (sorted; every unit when `None`):
    /// shares of Morphling's current Agility become attack range and movement speed, and of his
    /// current Strength cast range and slow resistance. Break suppresses it; a Morph keeps it,
    /// as it keeps his body.
    pub(crate) fn gather_ebb_and_flow(
        &mut self,
        only: Option<&[Entity]>,
        overlays: &mut Vec<(Entity, StatOverlay)>,
    ) {
        use crate::game::carriers::Carrier;
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::EBB_AND_FLOW), false);
        for &unit in holders.iter().filter(|&&unit| in_batch(only, unit)) {
            let broken = self.modifiers.get(unit).is_some_and(crate::game::has_break);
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
