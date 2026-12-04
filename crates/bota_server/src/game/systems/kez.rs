//! Kez (`npc_dota_hero_kez`): Switch Discipline trades the Katana and Sai abilities on HUD
//! slots 0, 1, 2 and 5; each pair learns and cools down together. What the casts leave running
//! is ticked in `kez_ticks`.

use bota_core::heroes::kez::{DISCIPLINE_HUD, KATANA, SAI, SWITCH_HUD, data as d};
use bota_core::{AbilityData, Lv, ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    AbilityBook, CooldownAdjust, EchoSlash, Grapple, HudSlots, MAX_DANCES, MAX_ECHOES,
    MAX_GRAPPLES, MAX_PARRIES, MAX_VEIL_MARKS, Modifiers, Parry, Radius, RaptorDance,
    SlotProvenance, StatOverlay, Stats, Table, VeilMark, World, in_batch,
};

/// An ability's cast range at a zero-based `level`: the claw and the talon reach farther with
/// each rank (`650 750 850 950`), which the shared ability definition flattens to the first.
fn ranked_cast_range(data: &AbilityData, level: usize) -> i32 {
    let ranges = data.cast_range;
    ranges.get(level).or(ranges.last()).copied().unwrap_or(0)
}

/// Aghanim's Shard's impale backstab cone, in degrees from the target's back: the import leaves
/// this key out of the Katana's values.
const IMPALE_BACKSTAB_ANGLE: Lv = Lv::new(
    d::KEZ_KAZURAI_KATANA.value("backstab_angle"),
    &[bota_core::BonusRef::Shard],
);

/// The share of vision Raven's Veil's blind leaves. The script names only its duration
/// (`blind_duration`) and the tooltip says it briefly reduces vision; half is this model's.
const RAVENS_VEIL_VISION_PCT: i32 = 50;

/// Gives a book holding Switch Discipline and both disciplines the Katana HUD: the Katana
/// abilities on 0, 1, 2 and 5 and Switch Discipline on 3, with the Sai abilities kept behind.
pub(crate) fn lay_out_disciplines(book: &mut AbilityBook) {
    let holds = |id: Ab| book.slots.iter().any(|held| held.id == id);
    if !holds(Ab::SWITCH_DISCIPLINE) || !KATANA.iter().chain(&SAI).all(|&id| holds(id)) {
        return;
    }
    for (discipline, abilities) in [(0u8, KATANA), (1, SAI)] {
        for (&id, &hud_slot) in abilities.iter().zip(&DISCIPLINE_HUD) {
            let Some(at) = book.slots.iter().position(|held| held.id == id) else {
                return;
            };
            let source = SlotProvenance::StanceBound {
                discipline,
                hud_slot,
            };
            book.bind_entry(at, source);
        }
    }
    let laid = discipline_hud(book, 0).is_some_and(|hud| book.set_hud_slots(hud));
    debug_assert!(laid, "the Katana HUD names held entries once each");
}

/// The HUD that shows `discipline`, with Switch Discipline at its slot.
fn discipline_hud(book: &AbilityBook, discipline: u8) -> Option<HudSlots> {
    let mut hud: HudSlots = [None; bota_proto::game_limits::MAX_ABILITY_SLOTS];
    let switch = book
        .slots
        .iter()
        .position(|held| held.id == Ab::SWITCH_DISCIPLINE)?;
    hud[usize::from(SWITCH_HUD)] = u8::try_from(switch).ok();
    for at in 0..book.slots.len() {
        if let SlotProvenance::StanceBound {
            discipline: bound,
            hud_slot,
        } = book.provenance(at)
            && bound == discipline
        {
            hud[usize::from(hud_slot)] = u8::try_from(at).ok();
        }
    }
    Some(hud)
}

/// Kez's discipline in [`Stats`]: the Sai's shorter range and Base Attack Time (scaling what
/// else changed it), or the Katana's bonus base damage.
pub(crate) fn discipline_stats(now: &mut Stats, sai: bool) {
    let data = &d::KEZ_SWITCH_WEAPONS_V;
    if sai {
        let shorter = data.katana_attack_range.first().int() - data.sai_attack_range.first().int();
        now.attack_range -= Fixed::from_int(shorter);
        let katana = u64::try_from(data.katana_base_attack_time.first().0.max(1)).unwrap_or(1);
        let sai = u64::try_from(data.sai_base_attack_time.first().0).unwrap_or(1);
        let scaled = u64::from(now.attack_time) * sai / katana;
        now.attack_time = u32::try_from(scaled).unwrap_or(u32::MAX).max(1);
    } else {
        let pct = data.katana_agility_bonus_base_damage.first().int();
        let bonus = now.attributes.agility.scale_pct(pct).to_int().max(0);
        now.damage += bonus;
        now.base_attack_damage += bonus;
    }
}

/// The discipline a laid-out book shows: the one its stance-bound HUD entries belong to.
fn shown_discipline(book: &AbilityBook) -> Option<u8> {
    let hud = book.explicit_hud()?;
    hud.iter()
        .flatten()
        .find_map(|&at| match book.provenance(usize::from(at)) {
            SlotProvenance::StanceBound { discipline, .. } => Some(discipline),
            _ => None,
        })
}

/// Without both disciplines laid out (a drafted body), the Sai's stance modifier holds it.
fn in_sai(modifiers: &Table<Modifiers>, entity: Entity) -> bool {
    modifiers.get(entity).is_some_and(|on_it| {
        on_it
            .active()
            .any(|m| m.kind.effect_id() == Ef::KEZ_SAI_STANCE)
    })
}

/// A permanent or timed self modifier of Kez's.
fn kez_mod(effect: Ef, delta: StatDelta, flags: ModFlags) -> ModifierKind {
    ModifierKind::stat_mod(effect, delta, flags)
}

/// Raven's Veil's blind on derived [`Stats`]: the share of vision it leaves.
pub(crate) fn ravens_veil_blind_stats(now: &mut Stats) {
    let kept = i64::from(now.vision.raw) * i64::from(RAVENS_VEIL_VISION_PCT) / 100;
    now.vision = Fixed {
        raw: i32::try_from(kept).unwrap_or(0),
    };
}

impl World {
    /// Kez's [`StatOverlay`]s for the units of `only` (sorted; every unit when `None`): each
    /// discipline holder's stance, then Falcon Rush's slow resistance and phase, then Raven's
    /// Veil's loss of vision.
    pub(crate) fn gather_discipline_overlays(
        &mut self,
        only: Option<&[Entity]>,
        overlays: &mut Vec<(Entity, StatOverlay)>,
    ) {
        use crate::game::carriers::Carrier;
        let within = |unit: &&Entity| in_batch(only, **unit);
        // Only a body that has learned Switch Discipline holds a discipline.
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::SWITCH_DISCIPLINE), false);
        for &kez in holders.iter().filter(|unit| within(unit)) {
            if self.carried_level(kez, Ab::SWITCH_DISCIPLINE) > 0 {
                let sai = self.kez_in_sai(kez);
                overlays.push((kez, StatOverlay::Stance { sai }));
            }
        }
        self.recycle_entity_snapshot(holders);
        let rushers = self.snapshot_carrier(Carrier::Effect(Ef::FALCON_RUSH), false);
        for &kez in rushers.iter().filter(|unit| within(unit)) {
            let level = usize::from(self.carried_level(kez, Ab::FALCON_RUSH).max(1) - 1);
            let resist = self.lv_int(kez, &d::KEZ_FALCON_RUSH_V.slow_resist, level);
            let resist_bp = (resist * rules::NOMINAL_BP / 100).clamp(0, rules::NOMINAL_BP);
            overlays.push((kez, StatOverlay::FalconRush { resist_bp }));
        }
        self.recycle_entity_snapshot(rushers);
        let blinded = self.snapshot_carrier(Carrier::Effect(Ef::RAVENS_VEIL_BLIND), false);
        for &unit in blinded.iter().filter(|unit| within(unit)) {
            overlays.push((unit, StatOverlay::Blind));
        }
        self.recycle_entity_snapshot(blinded);
    }

    /// Whether `unit` stands in the Sai discipline: what its book's HUD shows, the one owner of
    /// the stance, so a death that strips modifiers leaves it as it was.
    pub(crate) fn kez_in_sai(&self, unit: Entity) -> bool {
        match self.abilities.get(unit).and_then(shown_discipline) {
            Some(discipline) => discipline == 1,
            None => in_sai(&self.modifiers, unit),
        }
    }

    /// Gives `body` the discipline `source` stands in, for a body that wears `source`'s
    /// abilities (Morph): a body with no stance-bound HUD of its own holds its stance in the Sai
    /// modifier, so Morph into a Sai Kez is a Sai body.
    pub(crate) fn adopt_kez_stance(&mut self, body: Entity, source: Entity) {
        if self.carried_level(source, Ab::SWITCH_DISCIPLINE) == 0 || !self.kez_in_sai(source) {
            return;
        }
        let stance = kez_mod(Ef::KEZ_SAI_STANCE, StatDelta::ZERO, ModFlags::NONE);
        self.apply_ability_mod(body, stance, Some(body), Ab::SWITCH_DISCIPLINE, None);
    }

    /// Takes off the stance a body adopted with another's abilities.
    pub(crate) fn drop_kez_stance(&mut self, body: Entity) {
        self.remove_modifiers_where(body, crate::game::RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::KEZ_SAI_STANCE
        });
    }

    /// Whether `ability` is usable now: shown in its discipline's HUD, or held outside any.
    pub(crate) fn discipline_holds(&self, unit: Entity, ability: Ab) -> bool {
        let Some(book) = self.abilities.get(unit) else {
            return false;
        };
        let Some(at) = book.slots.iter().position(|held| held.id == ability) else {
            return false;
        };
        let shown = book
            .explicit_hud()
            .is_some_and(|hud| hud.contains(&u8::try_from(at).ok()));
        let held = &book.slots[at];
        if matches!(book.provenance(at), SlotProvenance::StanceBound { .. }) {
            return shown && held.level > 0;
        }
        // A hidden counterpart a draft brought along (Shodo Sai beside Kazurai Katana) waits for
        // a discipline its body lacks.
        let hidden = bota_core::ability_def(held.id).is_none_or(|def| def.hidden);
        held.level > 0 && (!hidden || shown)
    }

    /// Switch Discipline: trades the disciplines on the HUD and grants the incoming one's
    /// swap bonus. Its cooldown falls with the hero's level and the caster's cooldown rate.
    pub(crate) fn cast_switch_discipline(
        &mut self,
        caster: Entity,
        _level: usize,
    ) -> Option<CooldownAdjust> {
        let to_sai = !self.kez_in_sai(caster);
        let discipline = u8::from(to_sai);
        let hud = self
            .abilities
            .get(caster)
            .and_then(|book| discipline_hud(book, discipline));
        if let Some(hud) = hud.filter(|hud| hud[0].is_some()) {
            self.edit_ability_book(caster, |book| book.set_hud_slots(hud));
        }
        self.apply_discipline(caster, to_sai);
        if self.has_scepter(caster) {
            let timer = self.lv_ticks(caster, &d::KEZ_SWITCH_WEAPONS_V.scepter_cooldown_timer, 0);
            self.apply_ability_mod(
                caster,
                ModifierKind::Marker {
                    effect: Ef::KEZ_SWITCH_AGHS,
                },
                Some(caster),
                Ab::SWITCH_DISCIPLINE,
                Some(timer),
            );
        }
        let base = self.lv_ticks(caster, &d::KEZ_SWITCH_WEAPONS_V.ability_cooldown, 0);
        Some(CooldownAdjust::Set(self.cooldown_after_rate(caster, base)))
    }

    pub(super) fn share_discipline_cooldown(
        &mut self,
        caster: Entity,
        ability: Ab,
        at: usize,
        cooldown: u32,
    ) {
        let Some(alternate) = bota_core::heroes::kez::counterpart(ability) else {
            return;
        };
        if !self.has_ability_slot(caster, Ab::SWITCH_DISCIPLINE) {
            return;
        }
        let scepter = self.has_scepter(caster);
        let alternate_on_cd = self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|held| held.id == alternate && held.cooldown > 0)
        });
        let consume_window =
            scepter && !alternate_on_cd && self.wears_effect(caster, Ef::KEZ_SWITCH_AGHS);
        let spare_alternate = scepter && (alternate_on_cd || consume_window);
        if consume_window {
            self.remove_modifiers_where(caster, crate::game::RemovalReason::Consumed, |held| {
                held.kind.effect_id() == Ef::KEZ_SWITCH_AGHS
            });
        }
        if let Some(book) = self.abilities.get_mut(caster) {
            let mut shared = cooldown;
            for held in &mut book.slots {
                if scepter && held.id == Ab::SWITCH_DISCIPLINE {
                    held.cooldown = 0;
                }
                if !spare_alternate && held.id == alternate {
                    shared = shared.max(held.cooldown);
                    held.cooldown = shared;
                }
            }
            if let Some(held) = book.slots.get_mut(at) {
                held.cooldown = shared;
            }
        }
    }

    fn apply_discipline(&mut self, caster: Entity, to_sai: bool) {
        let data = &d::KEZ_SWITCH_WEAPONS_V;
        let swap_ticks = self.lv_ticks(caster, &data.sai_swap_duration, 0);
        let narrow = |value: i32| i16::try_from(value).unwrap_or(i16::MAX);
        let laid_out = self
            .abilities
            .get(caster)
            .and_then(shown_discipline)
            .is_some();
        let (effect, delta) = if to_sai {
            let ms = narrow(self.lv_int(caster, &data.sai_swap_bonus_movement_speed, 0));
            if !laid_out {
                let stance = kez_mod(Ef::KEZ_SAI_STANCE, StatDelta::ZERO, ModFlags::NONE);
                self.apply_ability_mod(caster, stance, Some(caster), Ab::SWITCH_DISCIPLINE, None);
            }
            let delta = StatDelta {
                move_speed_pct: ms,
                ..StatDelta::ZERO
            };
            (Ef::KEZ_SAI_SWAP, delta)
        } else {
            self.remove_modifiers_where(caster, crate::game::RemovalReason::Replaced, |m| {
                m.kind.effect_id() == Ef::KEZ_SAI_STANCE
            });
            let damage = narrow(self.lv_int(caster, &data.katana_swap_bonus_damage, 0));
            (
                Ef::KEZ_KATANA_SWAP,
                StatDelta {
                    damage,
                    ..StatDelta::ZERO
                },
            )
        };
        let bonus = kez_mod(effect, delta, ModFlags::NONE);
        self.apply_ability_mod(
            caster,
            bonus,
            Some(caster),
            Ab::SWITCH_DISCIPLINE,
            Some(swap_ticks),
        );
        self.ensure_stats(caster);
    }

    /// Echo Slash: Kez steps forward and slashes along a line; the line strikes again after
    /// each interval.
    pub(crate) fn cast_echo_slash(&mut self, caster: Entity, level: usize) -> bool {
        let (Some(from), Some(facing)) = (
            self.pos(caster),
            self.transform.get(caster).map(|t| t.facing),
        ) else {
            return false;
        };
        let data = &d::KEZ_ECHO_SLASH_V;
        let dir = Self::facing_dir(facing);
        let step =
            Self::invoker_ahead(from, dir, self.lv_int(caster, &data.travel_distance, level));
        if self.clearance.stands_clear(step)
            && let Some(transform) = self.transform.get_mut(caster)
        {
            transform.pos = step;
        }
        let start = self.pos(caster).unwrap_or(from);
        let slash = EchoSlash {
            owner: caster,
            start,
            end: Self::invoker_ahead(
                start,
                dir,
                self.lv_int(caster, &data.katana_distance, level),
            ),
            radius: self.lv_aoe(caster, &data.katana_radius, level),
            attack_pct: self.lv_int(caster, &data.katana_echo_damage, level),
            strikes_left: u8::try_from(self.lv_int(caster, &data.katana_strikes, level) - 1)
                .unwrap_or(0),
            next_in: self.lv_ticks(caster, &data.strike_interval, level).max(1),
            interval: self.lv_ticks(caster, &data.strike_interval, level).max(1),
        };
        let opening_bonus = self.lv_int(caster, &data.echo_base_damage, level);
        self.strike_echo_line(&slash, Some(opening_bonus));
        if slash.strikes_left > 0 {
            if self.kez.echoes.len() >= MAX_ECHOES {
                self.kez.echoes.remove(0);
            }
            self.kez.echoes.push(slash);
        }
        true
    }

    /// Whether a Kez effect locks `unit`'s facing: its own Shodo Sai parry, or a Kazurai Katana
    /// impale holding it.
    pub(crate) fn is_kez_parrying(&self, unit: Entity) -> bool {
        let parrying = self.has_effect(unit, Ef::SHODO_SAI_PARRY)
            && self.kez.parries.iter().any(|parry| parry.owner == unit);
        parrying || self.impaled(unit)
    }

    /// Whether a Kazurai Katana impale holds `unit` in place.
    fn impaled(&self, unit: Entity) -> bool {
        let impale = Some(Inflictor::Ability(Ab::KAZURAI_KATANA));
        self.modifiers.get(unit).is_some_and(|on_it| {
            on_it
                .active()
                .any(|m| m.kind == ModifierKind::Rooted && m.inflictor == impale)
        })
    }

    /// Known tree within Grappling Claw's snap radius for a ground-point cast.
    pub(crate) fn grappling_claw_tree_target(
        &self,
        caster: Entity,
        target: Target,
    ) -> Option<Vec2> {
        let Target::Pos(at) = target else {
            return None;
        };
        let side = *self.team.get(caster)?;
        self.trees
            .nearest_known(side, at, rules::units(150))
            .map(|(tree_at, _)| tree_at)
    }

    fn cast_grappling_claw_tree(&mut self, caster: Entity, level: usize, tree_at: Vec2) -> bool {
        let (Some(from), Some(&side)) = (
            self.pos(caster).filter(|_| self.alive(caster)),
            self.team.get(caster),
        ) else {
            return false;
        };
        let range = ranked_cast_range(&d::KEZ_GRAPPLING_CLAW, level);
        if !from.within(
            tree_at,
            rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
        ) {
            return false;
        }
        let frame = (from, tree_at, side);
        let push = self.grappling_claw_tree_push(caster, level, frame);
        if !self.can_start_forced_motion(caster, &push) {
            return false;
        }
        let tree = self.trees.nearest(tree_at, Fixed::ZERO);
        self.spawn_ground_missile(
            caster,
            frame,
            Ab::GRAPPLING_CLAW,
            self.lv_int(caster, &d::KEZ_GRAPPLING_CLAW_V.projectile_speed, level),
            self.tick,
            crate::game::WaveArrival::GrapplingClawTree {
                tree,
                level: level as u8,
            },
        );
        true
    }

    pub(super) fn grappling_claw_tree_push(
        &self,
        caster: Entity,
        level: usize,
        (from, tree_at, side): (Vec2, Vec2, Team),
    ) -> crate::game::Push {
        let data = &d::KEZ_GRAPPLING_CLAW_V;
        let land_dist = rules::units(self.lv_int(caster, &data.land_distance, level).max(0));
        let dest = if from.within(tree_at, land_dist) {
            from
        } else {
            bota_core::clamp_to_map(bota_core::move_towards(tree_at, from, land_dist))
        };
        let speed = Fixed::from_int(self.lv_int(caster, &data.grapple_speed, level).max(1));
        crate::game::Push {
            team: side,
            ..self.push_from(
                caster,
                bota_proto::Inflictor::Ability(Ab::GRAPPLING_CLAW),
                [from, dest],
                speed,
            )
        }
    }

    /// Grappling Claw: Kez flies to an enemy or tree; on an enemy he slows and attacks on arrival.
    pub(crate) fn cast_grappling_claw(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if let Some(tree_at) = self.grappling_claw_tree_target(caster, target) {
            return self.cast_grappling_claw_tree(caster, level, tree_at);
        }
        let range = ranked_cast_range(&d::KEZ_GRAPPLING_CLAW, level);
        let Some(uc) =
            self.validate_unit_cast(caster, Ab::GRAPPLING_CLAW, target, Some(range), false)
        else {
            return false;
        };
        let speed = self.lv_int(caster, &d::KEZ_GRAPPLING_CLAW_V.projectile_speed, level);
        self.spawn_unit_tracking(
            caster,
            uc.target,
            speed,
            crate::game::TrackingPayload::GrapplingClaw {
                level: level as u8,
                reflected: self.item_wave_c.reflecting,
            },
        )
    }

    pub(super) fn grappling_claw_impact(
        &mut self,
        missile: Entity,
        proj: crate::game::TrackingProjectile,
        level: u8,
        reflected: bool,
    ) {
        let caster = proj.owner;
        let target = proj.target;
        let ab = Ab::GRAPPLING_CLAW;
        let Some(from) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let side = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        self.emit_projectile_landed(
            missile,
            bota_proto::Inflictor::Ability(ab),
            caster,
            target,
            proj.last_pos,
        );
        if self.team.get(target) == Some(&side)
            || self.is_spell_blocked(target, false)
            || self.check_ability_spell_shield(caster, target, ab, level + 1, side, reflected)
        {
            return;
        }
        let level = usize::from(level);
        let data = &d::KEZ_GRAPPLING_CLAW_V;
        let speed = Fixed::from_int(self.lv_int(caster, &data.grapple_speed, level).max(1));
        let push = crate::game::Push {
            team: side,
            ..self.push_from(
                caster,
                bota_proto::Inflictor::Ability(ab),
                [from, proj.last_pos],
                speed,
            )
        };
        if !self.start_forced_motion(caster, push) {
            return;
        }
        let pull = crate::game::systems::item_runtime::GrapplePull {
            owner: caster,
            target,
            land_distance: self.lv_int(caster, &data.land_distance, level),
            break_distance: self.lv_int(caster, &data.max_distance_break, level),
            slow_pct: self.lv_int(caster, &data.katana_ms_slow_pct, level),
            slow_ticks: self.lv_ticks(caster, &data.debuff_duration, level),
        };
        if self.item_wave_c.grapple_pulls.len() >= MAX_GRAPPLES {
            self.item_wave_c.grapple_pulls.remove(0);
        }
        self.item_wave_c.grapple_pulls.push(pull);
        if self.kez.grapples.len() >= MAX_GRAPPLES {
            self.kez.grapples.remove(0);
        }
        self.kez.grapples.push(Grapple {
            owner: caster,
            target,
        });
    }

    /// Kazurai Katana's active: impales the target with an attack, holding it from moving or
    /// turning (with Aghanim's Shard, from behind, stunning it), and opens its bleed for a
    /// share at once.
    pub(crate) fn cast_kazurai_katana(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::KAZURAI_KATANA, target, None, false)
        else {
            return false;
        };
        if !self.resolve_unit_spell_target(caster, uc.target, Ab::KAZURAI_KATANA, true) {
            return true;
        }
        let data = &d::KEZ_KAZURAI_KATANA_V;
        let impale = self.lv_ticks(caster, &data.impale_duration, level);
        let control = if self.impales_from_behind(caster, uc.target, level) {
            ModifierKind::Stunned
        } else {
            ModifierKind::Rooted
        };
        self.apply_ability_mod(
            uc.target,
            control,
            Some(caster),
            Ab::KAZURAI_KATANA,
            Some(impale),
        );
        self.ensure_stats(uc.target);
        self.perform_instant_attack(super::strike::InstantAttackSpec::with_procs(
            caster, uc.target,
        ));
        let share = self.lv_int(caster, &data.bleed_as_rupture_pct, level);
        if let Some(bleed) = self
            .kez
            .bleeds
            .iter_mut()
            .find(|bleed| bleed.owner == caster && bleed.target == uc.target)
        {
            let opened = bleed.pool.scale_pct(share);
            bleed.pool -= opened.min(bleed.pool);
            self.bleed_hit(caster, uc.target, opened);
            if opened > Fixed::ZERO {
                let mut pct = self.lv_int(caster, &data.lifesteal_pct, level);
                if !self.is_hero(uc.target) {
                    pct = pct
                        * (100 - self.lv_int(caster, &data.creep_lifesteal_reduction_pct, level))
                        / 100;
                }
                self.kez_heal(caster, opened.scale_pct(pct));
            }
        }
        true
    }

    /// Whether Kez's impale comes from within Aghanim's Shard's `backstab_angle` of the
    /// target's back (no angle without the Shard).
    fn impales_from_behind(&self, kez: Entity, target: Entity, level: usize) -> bool {
        let degrees = self.lv_int(kez, &IMPALE_BACKSTAB_ANGLE, level);
        let (Some(from), Some(on)) = (self.transform.get(kez), self.transform.get(target)) else {
            return false;
        };
        let brads = i64::from(degrees.clamp(0, 180)) * 65_536 / 360;
        let toward = bota_core::facing_towards(from.pos, on.pos);
        degrees > 0 && i64::from(bota_core::facing_gap(toward, on.facing)) <= brads
    }

    /// Raptor Dance: after its cast point Kez is dispelled and invulnerable while it attacks
    /// everything around it, healing for what its slashes take from heroes.
    pub(crate) fn cast_raptor_dance(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let data = &d::KEZ_RAPTOR_DANCE_V;
        let windup_points = d::KEZ_RAPTOR_DANCE.cast_point;
        if self.lv_int(caster, &data.basic_dispel, level) > 0 {
            self.dispel(
                caster,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
        }
        let windup = windup_points
            .get(level)
            .or(windup_points.last())
            .map_or(1, |point| point.ticks())
            .max(1);
        let invulnerable = self.lv_ticks(caster, &data.invuln_period, level);
        let flags = ModFlags::INVULNERABLE.and(ModFlags::DEBUFF_IMMUNE);
        let shield = kez_mod(Ef::RAPTOR_DANCE, StatDelta::ZERO, flags);
        self.apply_ability_mod(
            caster,
            shield,
            Some(caster),
            Ab::RAPTOR_DANCE,
            Some(invulnerable),
        );
        // The windup is uncontrollable: Kez cannot act until the slashes begin.
        self.apply_ability_mod(
            caster,
            ModifierKind::Stunned,
            Some(caster),
            Ab::RAPTOR_DANCE,
            Some(windup),
        );
        self.ensure_stats(caster);
        if self.kez.dances.len() >= MAX_DANCES {
            self.kez.dances.remove(0);
        }
        self.kez.dances.push(RaptorDance {
            owner: caster,
            strikes_left: u8::try_from(self.lv_int(caster, &data.strikes, level).max(1))
                .unwrap_or(1),
            next_in: windup,
            interval: self.lv_ticks(caster, &data.strike_interval, level).max(1),
            radius: self.lv_aoe(caster, &data.radius, level),
            damage: self.lv_int(caster, &data.base_damage, level),
            max_health_milli_pct: self.lv(caster, &data.max_health_damage_pct, level).0,
            interruptible_at: self.tick + invulnerable,
            slashing: false,
        });
        true
    }
}

impl World {
    /// Falcon Rush: for its duration Kez's attacks echo for extra damage and he resists slows.
    pub(crate) fn cast_falcon_rush(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let data = &d::KEZ_FALCON_RUSH_V;
        let delta = StatDelta {
            attack_speed: i16::try_from(self.lv_int(caster, &data.bonus_attack_speed, level))
                .unwrap_or(0),
            ..StatDelta::ZERO
        };
        let rush = ModifierKind::stat_mod(Ef::FALCON_RUSH, delta, ModFlags::NONE);
        let duration = self.lv_ticks(caster, &data.duration, level);
        self.apply_ability_mod(caster, rush, Some(caster), Ab::FALCON_RUSH, Some(duration));
        self.ensure_stats(caster);
        true
    }

    /// Talon Toss: a talon that damages and silences its target.
    pub(crate) fn cast_talon_toss(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let range = ranked_cast_range(&d::KEZ_TALON_TOSS, level);
        let Some(uc) = self.validate_unit_cast(caster, Ab::TALON_TOSS, target, Some(range), false)
        else {
            return false;
        };
        let data = &d::KEZ_TALON_TOSS_V;
        let silence = ModifierKind::state(Ef::TALON_TOSS_SILENCE, ModFlags::SILENCED);
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::TALON_TOSS,
            self.lv_int(caster, &data.speed, level),
            true,
            self.lv_int(caster, &data.damage, level),
            DamageKind::Physical,
            0,
            Some(silence),
            self.lv_ticks(caster, &data.silence_duration, level),
            // The projectile widens its radius itself.
            self.lv_int(caster, &data.radius, level),
            false,
            true,
        );
        true
    }

    /// Shodo Sai's active: Kez parries attacks from the heroes in front of him, moving slower.
    /// Parry Cancel takes Shodo Sai's slot while he parries.
    pub(crate) fn cast_shodo_sai(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(from) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        // The parry locks the direction it faces: toward the aimed point, else Kez's facing.
        let facing = match target {
            Target::Pos(toward) if toward != from => bota_core::facing_towards(from, toward),
            _ => self
                .transform
                .get(caster)
                .map(|t| t.facing)
                .unwrap_or_default(),
        };
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.facing = facing;
        }
        self.kez.parries.retain(|parry| parry.owner != caster);
        if self.kez.parries.len() >= MAX_PARRIES {
            self.kez.parries.remove(0);
        }
        let dir = Self::facing_dir(facing);
        self.kez.parries.push(Parry { owner: caster, dir });
        let data = &d::KEZ_SHODO_SAI_V;
        let penalty = i16::try_from(self.lv_int(caster, &data.speed_penalty, level)).unwrap_or(0);
        let delta = StatDelta {
            move_speed_pct: -penalty,
            ..StatDelta::ZERO
        };
        let parry = kez_mod(Ef::SHODO_SAI_PARRY, delta, ModFlags::DISARMED);
        let duration = self.lv_ticks(caster, &data.parry_duration, level);
        self.apply_ability_mod(caster, parry, Some(caster), Ab::SHODO_SAI, Some(duration));
        self.ensure_stats(caster);
        self.show_parry_cancel(caster, true);
        true
    }

    /// Parry Cancel: ends the parry early.
    pub(crate) fn cast_parry_cancel(&mut self, caster: Entity) -> bool {
        self.end_parry(caster);
        true
    }

    pub(crate) fn end_parry(&mut self, unit: Entity) {
        self.kez.parries.retain(|parry| parry.owner != unit);
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |m| {
            m.kind.effect_id() == Ef::SHODO_SAI_PARRY
        });
        self.ensure_stats(unit);
        self.show_parry_cancel(unit, false);
    }

    /// Puts Parry Cancel on Shodo Sai's HUD slot, or Shodo Sai back.
    pub(crate) fn show_parry_cancel(&mut self, unit: Entity, parrying: bool) {
        let Some(book) = self.abilities.get(unit) else {
            return;
        };
        let find = |id: Ab| book.slots.iter().position(|held| held.id == id);
        let (Some(shodo), Some(cancel), Some(hud)) = (
            find(Ab::SHODO_SAI),
            find(Ab::SHODO_SAI_PARRY_CANCEL),
            book.explicit_hud().copied(),
        ) else {
            return;
        };
        let (from, to) = if parrying {
            (shodo, cancel)
        } else {
            (cancel, shodo)
        };
        let Some(at) = hud
            .iter()
            .position(|&entry| entry == u8::try_from(from).ok())
        else {
            return;
        };
        let mut next = hud;
        next[at] = u8::try_from(to).ok();
        self.edit_ability_book(unit, |book| book.set_hud_slots(next));
    }

    /// Raven's Veil: Kez is dispelled and turns invisible and fast; its blast marks every enemy
    /// hero it reaches with Shodo Sai's mark.
    pub(crate) fn cast_ravens_veil(&mut self, caster: Entity, level: usize) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let data = &d::KEZ_RAVENS_VEIL_V;
        if self.lv_int(caster, &data.basic_dispel, level) > 0 {
            self.dispel(
                caster,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
        }
        let ms = i16::try_from(self.lv_int(caster, &data.bonus_ms, level)).unwrap_or(0);
        let veil = kez_mod(
            Ef::RAVENS_VEIL,
            StatDelta {
                move_speed_pct: ms,
                ..StatDelta::ZERO
            },
            ModFlags::INVISIBLE,
        );
        let lasts = self.lv_ticks(caster, &data.buff_duration, level);
        self.apply_ability_mod(caster, veil, Some(caster), Ab::RAVENS_VEIL, Some(lasts));
        self.ensure_stats(caster);
        let radius = self.lv_radius(caster, &data.blast_radius, level);
        let speed = Self::invoker_step(self.lv_int(caster, &data.blast_speed, level));
        let mark_ticks = self.lv_ticks(caster, &d::KEZ_SHODO_SAI_V.vuln_duration, 0);
        let mut heroes = self.enemy_area_targets(caster, from, radius, true);
        heroes.retain(|&unit| self.is_non_illusion_hero(unit));
        for &hero in heroes.iter() {
            let distance = self
                .pos(hero)
                .map_or(0, |at| bota_core::isqrt64(at.distance_squared(from)));
            let land_in = u32::try_from(distance / i64::from(speed.raw.max(1)))
                .unwrap_or(0)
                .max(1);
            if self.kez.veil_marks.len() >= MAX_VEIL_MARKS {
                self.kez.veil_marks.remove(0);
            }
            let mark = VeilMark {
                owner: caster,
                target: hero,
                land_in,
                mark_ticks,
            };
            self.kez.veil_marks.push(mark);
        }
        true
    }

    /// Ends Raven's Veil's invisibility when Kez attacks or casts.
    pub(crate) fn break_ravens_veil(&mut self, unit: Entity) {
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |m| {
            m.kind.effect_id() == Ef::RAVENS_VEIL
        }) > 0
        {
            self.ensure_stats(unit);
        }
    }

    /// Physical bleed damage from Kazurai Katana. Aghanim's Shard lifesteal applies only on the
    /// active impale burst in [`World::cast_kazurai_katana`].
    pub(crate) fn bleed_hit(&mut self, owner: Entity, target: Entity, damage: Fixed) {
        if damage <= Fixed::ZERO || !self.alive(target) {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Physical);
        self.hits.push_back(crate::game::Hit::spell_fixed(
            Some(owner),
            Some(bota_proto::Inflictor::Ability(Ab::KAZURAI_KATANA)),
            target,
            damage,
            DamageKind::Physical,
            amp,
        ));
    }

    pub(crate) fn kez_heal(&mut self, unit: Entity, amount: Fixed) {
        if amount <= Fixed::ZERO {
            return;
        }
        super::restoration::heal_from(
            Some(unit),
            unit,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
    }

    /// Attacks the enemies along an Echo Slash line and tags them with its slow. The opening
    /// slash is a whole attack with `opening_bonus` added; each echo deals the line's share of
    /// it. Neither cleaves.
    pub(crate) fn strike_echo_line(&mut self, slash: &EchoSlash, opening_bonus: Option<i32>) {
        self.fell_trees_along(slash.start, slash.end, slash.radius, slash.owner);
        let data = &d::KEZ_ECHO_SLASH_V;
        let slow_pct = i16::try_from(self.lv_int(slash.owner, &data.tag_slow, 0)).unwrap_or(0);
        let slow_ticks = self
            .lv_ticks(slash.owner, &data.tag_slow_duration, 0)
            .max(1);
        let Some(query) =
            self.enemy_area_query(slash.owner, slash.start, Radius::fixed(slash.radius), false)
        else {
            return;
        };
        let victims = self.area_targets_along(query, slash.end);
        let slow = ModifierKind::stat_mod(
            Ef::ECHO_SLASH_SLOW,
            StatDelta {
                move_speed_pct: -slow_pct,
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        let echo_scale_bp =
            (slash.attack_pct * rules::NOMINAL_BP / 100).clamp(0, i32::from(u16::MAX));
        for &victim in victims.iter() {
            let mut attack = super::strike::InstantAttackSpec::with_procs(slash.owner, victim);
            attack.inflictor = Some(bota_proto::Inflictor::Ability(Ab::ECHO_SLASH));
            attack.no_cleave = true;
            match opening_bonus {
                Some(bonus) => attack.bonus_flat_damage = bonus,
                None => attack.damage_scale_bp = echo_scale_bp as u16,
            }
            self.perform_instant_attack(attack);
            let owner = Some(slash.owner);
            self.apply_ability_mod(victim, slow, owner, Ab::ECHO_SLASH, Some(slow_ticks));
            self.ensure_stats(victim);
        }
    }
}

impl World {
    /// Drops what a Kez leaves running when it leaves the match or is reset.
    pub(crate) fn teardown_kez(&mut self, entity: Entity) {
        let state = &mut self.kez;
        state.echoes.retain(|echo| echo.owner != entity);
        state
            .grapples
            .retain(|g| g.owner != entity && g.target != entity);
        state
            .bleeds
            .retain(|b| b.owner != entity && b.target != entity);
        state.dances.retain(|dance| dance.owner != entity);
        state
            .veil_marks
            .retain(|m| m.owner != entity && m.target != entity);
        state
            .ripostes
            .retain(|r| r.owner != entity && r.target != entity);
        state.parries.retain(|parry| parry.owner != entity);
        state
            .rushes
            .retain(|r| r.owner != entity && r.target != entity);
    }
}
