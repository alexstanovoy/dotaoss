use crate::kits::KezTicksKit;
use dotaoss_core::heroes::kez::data as d;
use dotaoss_core::{ModFlags, ModifierKind, StatDelta, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor, RelocationCause, Target, Team,
    Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::kez::{
    IMPALE_BACKSTAB_ANGLE, discipline_hud, in_sai, kez_mod, ranked_cast_range, shown_discipline,
};
use dotaoss_sim::game::{
    CastCx, CastResult, CooldownAdjust, EchoSlash, Grapple, Impale, MAX_DANCES, MAX_ECHOES,
    MAX_GRAPPLES, MAX_IMPALES, MAX_PARRIES, MAX_VEIL_MARKS, Parry, Radius, RaptorDance,
    SlotProvenance, StatOverlay, VeilMark, WENT_OFF, World, in_batch, plain, push_bounded,
};

#[dotaoss_derive::kit(KezKit)]
impl World {
    /// Kez's [`StatOverlay`]s for the units of `only` (sorted; every unit when `None`): each
    /// discipline holder's stance, then Falcon Rush's slow resistance and phase, then Raven's
    /// Veil's loss of vision.
    pub fn gather_discipline_overlays(
        &mut self,
        only: Option<&[Entity]>,
        overlays: &mut Vec<(Entity, StatOverlay)>,
    ) {
        use dotaoss_sim::game::carriers::Carrier;
        let within = |unit: &&Entity| in_batch(only, **unit);
        // Only a body that has learned Switch Discipline holds a discipline.
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::SWITCH_DISCIPLINE), false);
        for &kez in holders.iter().filter(|unit| within(unit)) {
            if self.carried_level(kez, Ab::SWITCH_DISCIPLINE) > 0 {
                let sai = self.kez_in_sai(kez);
                let swap_pct = if self.has_effect(kez, Ef::KEZ_KATANA_SWAP) {
                    self.lv_int(kez, &d::KEZ_SWITCH_WEAPONS_V.katana_swap_bonus_damage, 0)
                } else {
                    0
                };
                overlays.push((kez, StatOverlay::Stance { sai, swap_pct }));
            }
        }
        self.recycle_entity_snapshot(holders);
        let blinded = self.snapshot_carrier(Carrier::Effect(Ef::RAVENS_VEIL_BLIND), false);
        for &unit in blinded.iter().filter(|unit| within(unit)) {
            overlays.push((unit, StatOverlay::Blind));
        }
        self.recycle_entity_snapshot(blinded);
    }

    /// Whether `unit` stands in the Sai discipline: what its book's HUD shows, the one owner of
    /// the stance, so a death that strips modifiers leaves it as it was.
    pub fn kez_in_sai(&self, unit: Entity) -> bool {
        match self.abilities.get(unit).and_then(shown_discipline) {
            Some(discipline) => discipline == 1,
            None => in_sai(&self.modifiers, unit),
        }
    }

    /// Gives `body` the discipline `source` stands in, for a body that wears `source`'s
    /// abilities (Morph): a body with no stance-bound HUD of its own holds its stance in the Sai
    /// modifier, so Morph into a Sai Kez is a Sai body.
    pub fn adopt_kez_stance(&mut self, body: Entity, source: Entity) {
        if self.carried_level(source, Ab::SWITCH_DISCIPLINE) == 0 || !self.kez_in_sai(source) {
            return;
        }
        let stance = kez_mod(Ef::KEZ_SAI_STANCE, StatDelta::ZERO, ModFlags::NONE);
        self.apply_ability_mod(body, stance, Some(body), Ab::SWITCH_DISCIPLINE, None);
    }

    /// Takes off the stance a body adopted with another's abilities.
    pub fn drop_kez_stance(&mut self, body: Entity) {
        self.remove_effect(
            body,
            dotaoss_sim::game::RemovalReason::Replaced,
            Ef::KEZ_SAI_STANCE,
        );
    }

    /// Whether `ability` is usable now: shown in its discipline's HUD, or held outside any.
    pub fn discipline_holds(&self, unit: Entity, ability: Ab) -> bool {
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
        let hidden = dotaoss_core::ability_def(held.id).is_none_or(|def| def.hidden);
        held.level > 0 && (!hidden || shown)
    }

    /// Switch Discipline: trades the disciplines on the HUD and grants the incoming one's
    /// swap bonus. Its cooldown falls with the hero's level and the caster's cooldown rate.
    pub fn cast_switch_discipline(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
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
            self.lay_mod(
                caster,
                ModifierKind::Marker {
                    effect: Ef::KEZ_SWITCH_AGHS,
                },
                caster,
                Ab::SWITCH_DISCIPLINE,
                timer,
            );
        }
        let base = self.lv_ticks(caster, &d::KEZ_SWITCH_WEAPONS_V.ability_cooldown, 0);
        Some(CooldownAdjust::Set(self.cooldown_after_rate(caster, base)))
    }

    pub fn share_discipline_cooldown(
        &mut self,
        caster: Entity,
        ability: Ab,
        at: usize,
        cooldown: u32,
    ) {
        let Some(alternate) = dotaoss_core::heroes::kez::counterpart(ability) else {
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
            scepter && !alternate_on_cd && self.has_effect(caster, Ef::KEZ_SWITCH_AGHS);
        let spare_alternate = scepter && (alternate_on_cd || consume_window);
        if consume_window {
            self.remove_effect(
                caster,
                dotaoss_sim::game::RemovalReason::Consumed,
                Ef::KEZ_SWITCH_AGHS,
            );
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

    /// Lays what taking up a discipline gives: the Sai's speed for a while, the Katana's damage
    /// until he next attacks (measured on build 7029).
    pub fn apply_discipline(&mut self, caster: Entity, to_sai: bool) {
        let data = &d::KEZ_SWITCH_WEAPONS_V;
        let lasts = to_sai.then(|| self.lv_ticks(caster, &data.sai_swap_duration, 0));
        let laid_out = self
            .abilities
            .get(caster)
            .and_then(shown_discipline)
            .is_some();
        let effect = if to_sai {
            self.remove_effect(
                caster,
                dotaoss_sim::game::RemovalReason::Replaced,
                Ef::KEZ_KATANA_SWAP,
            );
            if !laid_out {
                let stance = kez_mod(Ef::KEZ_SAI_STANCE, StatDelta::ZERO, ModFlags::NONE);
                self.apply_ability_mod(caster, stance, Some(caster), Ab::SWITCH_DISCIPLINE, None);
            }
            Ef::KEZ_SAI_SWAP
        } else {
            self.remove_effect(
                caster,
                dotaoss_sim::game::RemovalReason::Replaced,
                Ef::KEZ_SAI_STANCE,
            );
            Ef::KEZ_KATANA_SWAP
        };
        let bonus = kez_mod(
            effect,
            self.laid_stat(effect, caster, 0).delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(caster, bonus, Some(caster), Ab::SWITCH_DISCIPLINE, lasts);
        self.ensure_stats(caster);
    }

    /// Echo Slash: Kez steps forward and slashes along a line; the line strikes again after
    /// each interval.
    pub fn cast_echo_slash(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (Some(from), Some(facing)) = (
            self.pos(caster),
            self.transform.get(caster).map(|t| t.facing),
        ) else {
            return None;
        };
        let data = &d::KEZ_ECHO_SLASH_V;
        let dir = Self::facing_dir(facing);
        let step =
            Self::invoker_ahead(from, dir, self.lv_int(caster, &data.travel_distance, level));
        if self.clearance.stands_clear(step) {
            self.place_unit(caster, step, RelocationCause::Blink);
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
        let base_damage = self.lv_int(caster, &data.echo_base_damage, level);
        self.strike_echo_line(&slash, base_damage);
        if slash.strikes_left > 0 {
            push_bounded(&mut self.kez.echoes, MAX_ECHOES, slash);
        }
        WENT_OFF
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
            dotaoss_sim::game::WaveArrival::GrapplingClawTree {
                tree,
                level: level as u8,
            },
        );
        true
    }

    /// Grappling Claw: Kez flies to an enemy or tree; on an enemy he slows and attacks on arrival.
    pub fn cast_grappling_claw(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if let Some(tree_at) = self.grappling_claw_tree_target(caster, target) {
            return plain(self.cast_grappling_claw_tree(caster, level, tree_at));
        }
        let range = ranked_cast_range(&d::KEZ_GRAPPLING_CLAW, level);
        let uc = self.validate_unit_cast(caster, Ab::GRAPPLING_CLAW, target, Some(range), false)?;
        let speed = self.lv_int(caster, &d::KEZ_GRAPPLING_CLAW_V.projectile_speed, level);
        plain(self.spawn_unit_tracking(
            caster,
            uc.target,
            speed,
            dotaoss_sim::game::TrackingPayload::GrapplingClaw {
                level: level as u8,
                reflected: self.is_reflecting_cast(),
            },
        ))
    }

    pub fn grappling_claw_impact(
        &mut self,
        missile: Entity,
        proj: dotaoss_sim::game::TrackingProjectile,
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
            dotaoss_proto::Inflictor::Ability(ab),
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
        let push = dotaoss_sim::game::Push {
            team: side,
            ..self.push_from(
                caster,
                dotaoss_proto::Inflictor::Ability(ab),
                [from, proj.last_pos],
                speed,
            )
        };
        if !self.start_forced_motion(caster, push) {
            return;
        }
        let pull = dotaoss_sim::game::systems::item_runtime::GrapplePull {
            owner: caster,
            target,
            land_distance: self.lv_int(caster, &data.land_distance, level),
            break_distance: self.lv_int(caster, &data.max_distance_break, level),
            slow_pct: -i32::from(
                self.laid_stat(Ef::GRAPPLING_CLAW_SLOW, caster, level)
                    .delta
                    .move_speed_pct(),
            ),
            slow_ticks: self.lv_ticks(caster, &data.debuff_duration, level),
        };
        push_bounded(&mut self.motion_assist.grapple_pulls, MAX_GRAPPLES, pull);
        push_bounded(
            &mut self.kez.grapples,
            MAX_GRAPPLES,
            Grapple {
                owner: caster,
                target,
            },
        );
    }

    /// Kazurai Katana's active: impales the target, holding it from walking (with Aghanim's Shard,
    /// from behind, stunning it); the attack and the rupture of its bleed come as the katana does
    /// out of it.
    pub fn cast_kazurai_katana(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        // Kazurai Katana active has DOTA_ABILITY_BEHAVIOR_ATTACK and cannot be cast while disarmed.
        if self.disarmed(caster) {
            return None;
        }
        let uc = self.unit_aimed(cast)?;
        if !self.resolve_unit_spell_target(caster, uc.target, Ab::KAZURAI_KATANA, true) {
            return WENT_OFF;
        }
        let data = &d::KEZ_KAZURAI_KATANA_V;
        let impale = self.lv_ticks(caster, &data.impale_duration, level);
        if self.impales_from_behind(caster, uc.target, level) {
            self.lay_mod(
                uc.target,
                ModifierKind::Stunned,
                caster,
                Ab::KAZURAI_KATANA,
                impale,
            );
            self.ensure_stats(uc.target);
        }
        push_bounded(
            &mut self.kez.impales,
            MAX_IMPALES,
            Impale {
                owner: caster,
                target: uc.target,
                level: level as u8,
                ticks_left: impale.max(1),
                out: false,
            },
        );
        self.set_orb_attack_cooldown(caster);
        WENT_OFF
    }

    /// Whether Kez's impale comes from within Aghanim's Shard's `backstab_angle` of the
    /// target's back (no angle without the Shard).
    fn impales_from_behind(&self, kez: Entity, target: Entity, level: usize) -> bool {
        let degrees = self.lv_int(kez, &IMPALE_BACKSTAB_ANGLE, level);
        let (Some(from), Some(on)) = (self.transform.get(kez), self.transform.get(target)) else {
            return false;
        };
        let brads = i64::from(degrees.clamp(0, 180)) * 65_536 / 360;
        let toward = dotaoss_core::facing_towards(from.pos, on.pos);
        degrees > 0 && i64::from(dotaoss_core::facing_gap(toward, on.facing)) <= brads
    }

    pub fn on_cast_raptor_dance(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let level = dotaoss_sim::game::level_of(self, caster, Ab::RAPTOR_DANCE);
        dotaoss_sim::game::plain(self.cast_raptor_dance(caster, level))
    }

    /// Raptor Dance windup start: basic dispels Kez and grants `invuln_period` invulnerability
    /// while the 1.0s cast point winds up without spending mana or stunning him (Dota 7.42a build 6997).
    pub fn begin_raptor_dance_windup(&mut self, caster: Entity, _target: Target) {
        if !self.alive(caster) {
            return;
        }
        let level = dotaoss_sim::game::level_of(self, caster, Ab::RAPTOR_DANCE);
        let data = &d::KEZ_RAPTOR_DANCE_V;
        if self.lv_int(caster, &data.basic_dispel, level) > 0 {
            self.dispel(
                caster,
                dotaoss_sim::game::Dispel::Debuffs,
                dotaoss_sim::game::DispelPower::Basic,
            );
        }
        let invulnerable = self.lv_ticks(caster, &data.invuln_period, level);
        if invulnerable > 0 {
            self.lay_mod(
                caster,
                ModifierKind::Shielded,
                caster,
                Ab::RAPTOR_DANCE,
                invulnerable,
            );
        }
        self.ensure_stats(caster);
    }

    /// Raptor Dance windup cancellation: drops any remaining windup invulnerability shield.
    pub fn cancel_raptor_dance_windup(&mut self, caster: Entity, _target: Target) {
        let own = Some(Inflictor::Ability(Ab::RAPTOR_DANCE));
        if self.remove_modifiers_where(caster, dotaoss_sim::game::RemovalReason::Consumed, |m| {
            m.kind == ModifierKind::Shielded && m.source == Some(caster) && m.inflictor == own
        }) > 0
        {
            self.ensure_stats(caster);
        }
    }

    /// Raptor Dance: after its cast point completes, attacks everything around Kez across
    /// `strikes` slashes, healing for what its slashes take from heroes.
    pub fn cast_raptor_dance(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let data = &d::KEZ_RAPTOR_DANCE_V;
        let strikes = u8::try_from(self.lv_int(caster, &data.strikes, level).max(1)).unwrap_or(1);
        let interval = self.lv_ticks(caster, &data.strike_interval, level).max(1);
        let radius = self.lv_aoe(caster, &data.radius, level);
        let damage = self.lv_int(caster, &data.base_damage, level);
        let max_health_milli_pct = self.lv(caster, &data.max_health_damage_pct, level).0;
        self.run_raptor_dance_slash(caster, interval, radius, damage, max_health_milli_pct);
        if strikes > 1 && self.alive(caster) {
            push_bounded(
                &mut self.kez.dances,
                MAX_DANCES,
                RaptorDance {
                    owner: caster,
                    strikes_left: strikes - 1,
                    next_in: interval,
                    interval,
                    radius,
                    damage,
                    max_health_milli_pct,
                },
            );
        }
        true
    }
}

#[dotaoss_derive::kit(KezKit2)]
impl World {
    /// Falcon Rush: for its duration Kez's attacks echo for extra damage and he resists slows.
    pub fn cast_falcon_rush(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let data = &d::KEZ_FALCON_RUSH_V;
        let stat = self.laid_stat(Ef::FALCON_RUSH, caster, level);
        let rush = ModifierKind::stat_mod(Ef::FALCON_RUSH, stat.delta, ModFlags::NONE);
        let duration = self.lv_ticks(caster, &data.duration, level);
        let mut input = dotaoss_sim::game::Modifier::from_delta(
            rush,
            Some(caster),
            Some(Inflictor::Ability(Ab::FALCON_RUSH)),
            Some(duration.max(1)),
        );
        input.extra.slow_resist_bp = i16::try_from(stat.slow_resist_bp).unwrap_or(0);
        self.put_modifier(caster, input);
        self.ensure_stats(caster);
        WENT_OFF
    }

    /// Talon Toss: a talon that damages and silences its target.
    pub fn cast_talon_toss(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let range = ranked_cast_range(&d::KEZ_TALON_TOSS, level);
        let uc = self.validate_unit_cast(caster, Ab::TALON_TOSS, target, Some(range), false)?;
        let data = &d::KEZ_TALON_TOSS_V;
        let silence = ModifierKind::Marker {
            effect: Ef::TALON_TOSS_SILENCE,
        };
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::TALON_TOSS,
            self.lv_int(caster, &data.speed, level),
            true,
            self.lv_int(caster, &data.damage, level),
            DamageKind::Physical,
            0,
            Some(silence.into()),
            self.lv_ticks(caster, &data.silence_duration, level),
            // The projectile widens its radius itself.
            self.lv_int(caster, &data.radius, level),
            false,
            true,
        );
        WENT_OFF
    }

    /// Shodo Sai's active: Kez parries attacks from the heroes in front of him, moving slower.
    /// Parry Cancel takes Shodo Sai's slot while he parries.
    pub fn cast_shodo_sai(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let from = self.pos(caster).filter(|_| self.alive(caster))?;
        // The parry locks the direction it faces: toward the aimed point, else Kez's facing.
        let facing = match target {
            Target::Pos(toward) if toward != from => dotaoss_core::facing_towards(from, toward),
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
        let delta = self.laid_stat(Ef::SHODO_SAI_PARRY, caster, level).delta;
        let parry = kez_mod(Ef::SHODO_SAI_PARRY, delta, ModFlags::NONE);
        let duration = self.lv_ticks(caster, &data.parry_duration, level);
        self.lay_mod(caster, parry, caster, Ab::SHODO_SAI, duration);
        self.ensure_stats(caster);
        self.show_parry_cancel(caster, true);
        WENT_OFF
    }

    /// Parry Cancel: ends the parry early.
    pub fn cast_parry_cancel(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        self.end_parry(caster);
        WENT_OFF
    }

    pub fn end_parry(&mut self, unit: Entity) {
        self.kez.parries.retain(|parry| parry.owner != unit);
        self.remove_effect(
            unit,
            dotaoss_sim::game::RemovalReason::Consumed,
            Ef::SHODO_SAI_PARRY,
        );
        self.ensure_stats(unit);
        self.show_parry_cancel(unit, false);
    }

    /// Puts Parry Cancel on Shodo Sai's HUD slot, or Shodo Sai back.
    pub fn show_parry_cancel(&mut self, unit: Entity, parrying: bool) {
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
    pub fn cast_ravens_veil(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let from = self.pos(caster)?;
        let data = &d::KEZ_RAVENS_VEIL_V;
        if self.lv_int(caster, &data.basic_dispel, level) > 0 {
            self.dispel(
                caster,
                dotaoss_sim::game::Dispel::Debuffs,
                dotaoss_sim::game::DispelPower::Basic,
            );
        }
        let veil = kez_mod(
            Ef::RAVENS_VEIL,
            self.laid_stat(Ef::RAVENS_VEIL, caster, level).delta,
            ModFlags::NONE,
        );
        let lasts = self.lv_ticks(caster, &data.buff_duration, level);
        self.lay_mod(caster, veil, caster, Ab::RAVENS_VEIL, lasts);
        self.ensure_stats(caster);
        let radius = self.lv_radius(caster, &data.blast_radius, level);
        let speed = Self::invoker_step(self.lv_int(caster, &data.blast_speed, level));
        let mark_ticks = self.lv_ticks(caster, &d::KEZ_SHODO_SAI_V.vuln_duration, 0);
        let mut heroes = self.enemy_area_targets(caster, from, radius, true);
        heroes.retain(|&unit| self.is_non_illusion_hero(unit));
        for &hero in heroes.iter() {
            let distance = self
                .pos(hero)
                .map_or(0, |at| dotaoss_core::isqrt64(at.distance_squared(from)));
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
        WENT_OFF
    }

    /// Ends Raven's Veil's invisibility when Kez attacks or casts.
    pub fn break_ravens_veil(&mut self, unit: Entity) {
        if self.remove_effect(
            unit,
            dotaoss_sim::game::RemovalReason::Consumed,
            Ef::RAVENS_VEIL,
        ) > 0
        {
            self.ensure_stats(unit);
        }
    }

    /// Physical bleed damage from Kazurai Katana.
    pub fn bleed_hit(&mut self, owner: Entity, target: Entity, damage: Fixed) {
        if damage <= Fixed::ZERO || !self.alive(target) {
            return;
        }
        self.hits.push_back(dotaoss_sim::game::Hit::spell_damage(
            Some(owner),
            dotaoss_core::Credit::Ability(Ab::KAZURAI_KATANA),
            target,
            damage,
            DamageKind::Physical,
        ));
    }

    pub fn kez_heal(&mut self, unit: Entity, amount: Fixed) {
        if amount <= Fixed::ZERO {
            return;
        }
        dotaoss_sim::game::systems::restoration::heal_from(
            Some(unit),
            unit,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
    }

    /// Attacks the enemies along an Echo Slash line and tags them with its slow. Both the opening
    /// slash and each echo strike deal `base_damage + attack_pct%` of Kez's attack damage.
    /// Neither cleaves.
    pub fn strike_echo_line(&mut self, slash: &EchoSlash, base_damage: i32) {
        self.fell_trees_along(slash.start, slash.end, slash.radius, slash.owner);
        let data = &d::KEZ_ECHO_SLASH_V;
        let slow_ticks = self
            .lv_ticks(slash.owner, &data.tag_slow_duration, 0)
            .max(1);
        let Some(query) =
            self.enemy_area_query(slash.owner, slash.start, Radius::fixed(slash.radius), false)
        else {
            return;
        };
        let victims = self.area_targets_along(query, slash.end);
        let slow = self.laid_mod(Ef::ECHO_SLASH_SLOW, slash.owner, 0);
        let echo_scale_bp =
            (slash.attack_pct * rules::NOMINAL_BP / 100).clamp(0, i32::from(u16::MAX));
        for &victim in victims.iter() {
            let mut attack = dotaoss_sim::game::systems::strike::InstantAttackSpec::with_procs(
                slash.owner,
                victim,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ECHO_SLASH),
            );
            attack.inflictor = Some(dotaoss_proto::Inflictor::Ability(Ab::ECHO_SLASH));
            attack.no_cleave = true;
            attack.damage_scale_bp = echo_scale_bp as u16;
            attack.post_scale_bonus_damage = base_damage;
            self.perform_instant_attack(attack);
            let owner = Some(slash.owner);
            self.apply_ability_mod(victim, slow, owner, Ab::ECHO_SLASH, Some(slow_ticks));
            self.ensure_stats(victim);
        }
    }
}

#[dotaoss_derive::kit(KezKit3)]
impl World {
    /// Drops what a Kez leaves running when it leaves the match or is reset.
    pub fn teardown_kez(&mut self, entity: Entity) {
        let state = &mut self.kez;
        state.echoes.retain(|echo| echo.owner != entity);
        state
            .grapples
            .retain(|g| g.owner != entity && g.target != entity);
        state
            .bleeds
            .retain(|b| b.owner != entity && b.target != entity);
        state
            .impales
            .retain(|impale| impale.owner != entity && impale.target != entity);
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
