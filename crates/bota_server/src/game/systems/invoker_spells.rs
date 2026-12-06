//! The casts of Invoker's ten invoked spells. What they leave running is ticked in
//! `invoker_ticks`.

use bota_core::heroes::invoker::{FORGED_SPIRIT_UNITS, data as d};
use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Target, Vec2};

use crate::engine::Entity;
use crate::game::{
    BlastKind, ColdSnap, DelayedBlast, Front, FrontKind, IceWall, MAX_COLD_SNAPS, MAX_ICE_WALLS,
    MAX_INVOKER_BLASTS, MAX_INVOKER_FRONTS, World,
};

/// Deafening Blast's push has no script number: its targets slide this fast while knocked back.
pub(crate) const DEAFENING_BLAST_KNOCKBACK_SPEED: i32 = 100;

/// Forged Spirits a cast keeps at most (`extra_spirit_count_*` tops out at three).
pub(crate) const MAX_FORGED_SPIRITS: usize = 3;

impl World {
    /// QQQ Cold Snap: freezes the target now and whenever it takes enough damage again.
    pub(crate) fn cast_cold_snap(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::COLD_SNAP, target, None, false) else {
            return false;
        };
        if !self.resolve_unit_spell_target(caster, uc.target, Ab::COLD_SNAP, true) {
            return true;
        }
        let data = &d::INVOKER_COLD_SNAP_V;
        let snap = ColdSnap {
            owner: caster,
            target: uc.target,
            ready_at: self.tick,
            freeze_ticks: self.invoked_ticks(caster, &data.freeze_duration),
            cooldown_ticks: self.invoked_ticks(caster, &data.freeze_cooldown),
            damage: self.invoked_int(caster, &data.freeze_damage),
            trigger: self.invoked_int(caster, &data.damage_trigger),
        };
        let duration = self.invoked_ticks(caster, &data.duration);
        let mark = ModifierKind::state(Ef::COLD_SNAP, ModFlags::NONE);
        self.apply_ability_mod(uc.target, mark, Some(caster), Ab::COLD_SNAP, Some(duration));
        self.invoker
            .cold_snaps
            .retain(|held| held.target != uc.target);
        if self.invoker.cold_snaps.len() >= MAX_COLD_SNAPS {
            self.invoker.cold_snaps.remove(0);
        }
        self.invoker.cold_snaps.push(snap);
        self.freeze_cold_snapped(self.invoker.cold_snaps.len() - 1);
        true
    }

    /// Freezes the unit of the Cold Snap at `at` and starts its freeze cooldown.
    pub(crate) fn freeze_cold_snapped(&mut self, at: usize) {
        let snap = self.invoker.cold_snaps[at];
        self.invoker.cold_snaps[at].ready_at = self.tick + snap.cooldown_ticks;
        let stun = Some(snap.freeze_ticks);
        self.apply_ability_mod(
            snap.target,
            ModifierKind::Stunned,
            Some(snap.owner),
            Ab::COLD_SNAP,
            stun,
        );
        self.ensure_stats(snap.target);
        let amp = self.outgoing_spell_amp_bp(Some(snap.owner), DamageKind::Magical);
        let (owner, target) = (Some(snap.owner), snap.target);
        self.push_spell_hit(
            owner,
            Ab::COLD_SNAP,
            target,
            snap.damage,
            DamageKind::Magical,
            amp,
        );
    }

    /// QQW Ghost Walk: invisibility that changes the caster's speed, regenerates, and slows the
    /// enemies around it.
    pub(crate) fn cast_ghost_walk(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let data = &d::INVOKER_GHOST_WALK_V;
        let tenths = |dec: bota_core::Dec| i16::try_from(dec.0 / 100).unwrap_or(i16::MAX);
        let delta = StatDelta {
            move_speed_pct: i16::try_from(self.invoked_int(caster, &data.self_slow)).unwrap_or(0),
            hp_regen_tenths: tenths(self.invoked_value(caster, &data.health_regen)),
            mana_regen_hundredths: (self.invoked_value(caster, &data.mana_regen).0 / 10)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                as i16,
            ..StatDelta::ZERO
        };
        let walk = ModifierKind::stat_mod(Ef::GHOST_WALK, delta, ModFlags::INVISIBLE);
        let duration = self.invoked_ticks(caster, &data.duration);
        self.apply_ability_mod(caster, walk, Some(caster), Ab::GHOST_WALK, Some(duration));
        self.ensure_stats(caster);
        true
    }

    /// Ends Ghost Walk when its walker attacks or casts.
    pub(crate) fn break_ghost_walk(&mut self, unit: Entity) {
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
            held.kind.effect_id() == Ef::GHOST_WALK
        }) > 0
        {
            self.ensure_stats(unit);
        }
    }

    /// WWQ Tornado: a cyclone travelling along the line, lifting each enemy it reaches.
    pub(crate) fn cast_tornado(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::TORNADO, target, None)
        else {
            return false;
        };
        let data = &d::INVOKER_TORNADO_V;
        let distance = self.invoked_int(caster, &data.travel_distance);
        let radius = self.invoked_aoe(caster, &data.area_of_effect);
        let damage = self.invoked_int(caster, &data.base_damage)
            + self.invoked_int(caster, &data.quas_damage)
            + self.invoked_int(caster, &data.wex_damage);
        let front = Front {
            owner: caster,
            kind: FrontKind::Tornado,
            pos: from,
            dir: self.invoker_heading(caster, from, to),
            speed_per_tick: Self::invoker_step(self.invoked_int(caster, &data.travel_speed)),
            distance_left: rules::units(distance),
            total_distance: rules::units(distance),
            start_radius: radius,
            end_radius: radius,
            wait: 0,
            next_pulse: 0,
            damage,
            effect_ticks: self.invoked_ticks(caster, &data.lift_duration),
            secondary: self.invoked_int(caster, &data.twister_distance_interval),
            hit: Vec::new(),
            cast_group: None,
        };
        self.push_invoker_front(front);
        true
    }

    /// WWW E.M.P.: after a delay, burns mana around a point and deals a share of it as damage.
    pub(crate) fn cast_emp(&mut self, caster: Entity, target: Target) -> bool {
        let Some((_, at, _)) = self.validate_point_cast(caster, Ab::EMP, target, None) else {
            return false;
        };
        let data = &d::INVOKER_EMP_V;
        let blast = DelayedBlast {
            owner: caster,
            kind: BlastKind::Emp,
            at,
            land_in: self.invoked_ticks(caster, &data.delay),
            radius: self.invoked_aoe(caster, &data.area_of_effect),
            amount: self.invoked_int(caster, &data.mana_burned),
            damage_pct: self.invoked_int(caster, &data.damage_per_mana_pct),
            drag_per_tick: Self::invoker_step(self.invoked_int(caster, &data.drag_speed)),
        };
        self.push_invoker_blast(blast);
        true
    }

    /// WWE Alacrity: attack speed and damage on an ally or the caster.
    pub(crate) fn cast_alacrity(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::ALACRITY, target, None, false) else {
            return false;
        };
        let data = &d::INVOKER_ALACRITY_V;
        let narrow = |value: i32| i16::try_from(value).unwrap_or(i16::MAX);
        let buff = ModifierKind::StatMod {
            effect: Ef::ALACRITY,
            stackable: false,
            delta: StatDelta {
                attack_speed: narrow(self.invoked_int(caster, &data.bonus_attack_speed)),
                damage: narrow(self.invoked_int(caster, &data.bonus_damage)),
                attack_range: narrow(self.invoked_int(caster, &data.bonus_attack_range)),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let duration = self.invoked_ticks(caster, &data.duration);
        self.apply_ability_mod(uc.target, buff, Some(caster), Ab::ALACRITY, Some(duration));
        self.ensure_stats(uc.target);
        true
    }

    /// EEW Chaos Meteor: lands at the point and rolls on, burning what it passes. The L25
    /// talent's extra meteors roll beside it, one radius to either side.
    pub(crate) fn cast_chaos_meteor(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::CHAOS_METEOR, target, None)
        else {
            return false;
        };
        let data = &d::INVOKER_CHAOS_METEOR_V;
        let dir = self.invoker_heading(caster, from, to);
        let distance = self.invoked_int(caster, &data.travel_distance);
        let radius = self.invoked_aoe(caster, &data.area_of_effect);
        let meteor = Front {
            owner: caster,
            kind: FrontKind::ChaosMeteor,
            pos: to,
            dir,
            speed_per_tick: Self::invoker_step(self.invoked_int(caster, &data.travel_speed)),
            distance_left: rules::units(distance),
            total_distance: rules::units(distance),
            start_radius: radius,
            end_radius: radius,
            wait: self.invoked_ticks(caster, &data.land_time),
            next_pulse: 0,
            damage: self.invoked_int(caster, &data.main_damage),
            effect_ticks: self.invoked_ticks(caster, &data.burn_duration),
            secondary: self.invoked_int(caster, &data.burn_dps),
            hit: Vec::new(),
            cast_group: None,
        };
        let count = self.invoked_int(caster, &data.meteor_count).max(1);
        let side = Vec2 {
            x: Fixed { raw: -dir.y.raw },
            y: dir.x,
        };
        for at in 0..count {
            let offset = [0, 1, -1][usize::try_from(at).unwrap_or(0).min(2)] * radius * 2;
            let pos = Self::invoker_ahead(to, side, offset);
            self.push_invoker_front(Front {
                pos,
                ..meteor.clone()
            });
        }
        true
    }

    fn push_invoker_front(&mut self, front: Front) {
        if self.invoker.fronts.len() >= MAX_INVOKER_FRONTS {
            self.invoker.fronts.remove(0);
        }
        self.invoker.fronts.push(front);
    }

    fn push_invoker_blast(&mut self, blast: DelayedBlast) {
        if self.invoker.blasts.len() >= MAX_INVOKER_BLASTS {
            self.invoker.blasts.remove(0);
        }
        self.invoker.blasts.push(blast);
    }
}

impl World {
    /// EEE Sun Strike: a delayed pure blast anywhere on the map, split among the heroes it
    /// catches. Cast on the caster with Aghanim's Scepter it is Cataclysm: two strikes beside
    /// every enemy hero, for a share of the damage and a longer cooldown.
    pub(crate) fn cast_sun_strike(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        let data = &d::INVOKER_SUN_STRIKE_V;
        let cataclysm = self.invoked_int(caster, &data.cataclysm_count);
        if matches!(target, Target::Unit(id) if self.of_wire(id) == Some(caster)) && cataclysm > 0 {
            self.cast_cataclysm(caster, cataclysm);
            let cooldown = self.invoked_ticks(caster, &data.cataclysm_cooldown);
            let cooldown = self.cooldown_after_rate(caster, cooldown);
            return Some(crate::game::CooldownAdjust::Set(cooldown));
        }
        let (_, at, _) = self.validate_point_cast(caster, Ab::SUN_STRIKE, target, None)?;
        let damage = self.invoked_int(caster, &data.damage);
        self.push_sun_strike(caster, at, damage);
        Some(crate::game::CooldownAdjust::None)
    }

    fn push_sun_strike(&mut self, caster: Entity, at: Vec2, damage: i32) {
        let data = &d::INVOKER_SUN_STRIKE_V;
        let blast = DelayedBlast {
            owner: caster,
            kind: BlastKind::SunStrike,
            at,
            land_in: self.invoked_ticks(caster, &data.delay),
            radius: self.invoked_aoe(caster, &data.area_of_effect),
            amount: damage,
            damage_pct: 100,
            drag_per_tick: Fixed::ZERO,
        };
        self.push_invoker_blast(blast);
    }

    /// Two strikes beside each living enemy hero, on either side of it at the middle of
    /// Cataclysm's range band.
    fn cast_cataclysm(&mut self, caster: Entity, count: i32) {
        let data = &d::INVOKER_SUN_STRIKE_V;
        let near = self.invoked_int(caster, &data.cataclysm_min_range);
        let far = self.invoked_int(caster, &data.cataclysm_max_range);
        let pct = self.invoked_int(caster, &data.cataclysm_damage_pct);
        let damage = self.invoked_int(caster, &data.damage) * pct / 100;
        let Some(&side) = self.team.get(caster) else {
            return;
        };
        let mut heroes = self.entity_scratch.take();
        heroes.extend(self.entities.iter().filter(|&unit| {
            self.is_non_illusion_hero(unit)
                && self.alive(unit)
                && self.team.get(unit).is_some_and(|&team| team != side)
        }));
        for &hero in heroes.iter() {
            let Some(at) = self.pos(hero) else {
                continue;
            };
            let facing = self
                .transform
                .get(hero)
                .map(|t| t.facing)
                .unwrap_or_default();
            let heading = Self::facing_dir(facing);
            for strike in 0..count {
                let away = if strike % 2 == 0 {
                    (near + far) / 2
                } else {
                    -(near + far) / 2
                };
                self.push_sun_strike(caster, Self::invoker_ahead(at, heading, away), damage);
            }
        }
        self.recycle_entity_snapshot(heroes);
    }

    /// EEQ Forge Spirit: replaces the caster's Forged Spirits with fresh ones.
    pub(crate) fn cast_forge_spirit(&mut self, caster: Entity) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let data = &d::INVOKER_FORGE_SPIRIT_V;
        let count = self
            .invoked_int(caster, &data.extra_spirit_count_quas)
            .min(self.invoked_int(caster, &data.extra_spirit_count_exort))
            .clamp(1, MAX_FORGED_SPIRITS as i32);
        let mut old = self.entity_scratch.take();
        old.extend(self.timed_summons.iter().filter_map(|summon| {
            (summon.owner == caster && summon.ability == Ab::FORGE_SPIRIT).then_some(summon.entity)
        }));
        for &spirit in old.iter() {
            if self.entities.contains(spirit) {
                self.despawn(spirit);
            }
        }
        self.recycle_entity_snapshot(old);
        for _ in 0..count {
            self.spawn_forged_spirit(caster, from);
        }
        true
    }

    /// One Forged Spirit at `at`, made at the caster's Quas and Exort levels.
    pub(crate) fn spawn_forged_spirit(&mut self, caster: Entity, at: Vec2) -> Option<Entity> {
        let quas = usize::from(self.orb_level(caster, Ab::QUAS).max(1) - 1);
        let exort = usize::from(self.orb_level(caster, Ab::EXORT).max(1) - 1);
        let def = FORGED_SPIRIT_UNITS.get(quas)?.get(exort)?;
        let duration = self.invoked_ticks(caster, &d::INVOKER_FORGE_SPIRIT_V.spirit_duration);
        let spirit = self.spawn_timed_summon(
            caster,
            Ab::FORGE_SPIRIT,
            def,
            at,
            duration,
            None,
            MAX_FORGED_SPIRITS,
        );
        self.give_summon_spell(spirit, Ab::FORGED_SPIRIT_MELTING_STRIKE, 0);
        if let Some(book) = self.abilities.get_mut(spirit)
            && let Some(melting) = book.slots.first_mut()
        {
            melting.level = u8::try_from(exort + 1).unwrap_or(1);
        }
        Some(spirit)
    }

    /// QQE Ice Wall: a wall across the caster's facing, slowing and burning enemies on it.
    /// With Aghanim's Scepter Quas option 1 (Ice Floe), accepts vector targeting within 600 range.
    pub(crate) fn cast_ice_wall(&mut self, caster: Entity, target: Target) -> bool {
        let data = &d::INVOKER_ICE_WALL_V;
        let total_length = self.invoked_aoe(caster, &data.wall_total_length);
        let (start, end) = match target {
            Target::Vector { start, end } => {
                if !self.has_scepter(caster)
                    || self
                        .upgrade_options(caster)
                        .0
                        .map(core::num::NonZeroU8::get)
                        != Some(1)
                {
                    return false;
                }
                let Some((_, origin, _)) =
                    self.validate_point_cast(caster, Ab::ICE_WALL, Target::Pos(start), None)
                else {
                    return false;
                };
                let along = self.invoker_heading(caster, origin, end);
                (origin, Self::invoker_ahead(origin, along, total_length))
            }
            Target::None => {
                let (Some(from), Some(facing)) = (
                    self.pos(caster),
                    self.transform.get(caster).map(|t| t.facing),
                ) else {
                    return false;
                };
                let ahead = Self::facing_dir(facing);
                let center = Self::invoker_ahead(
                    from,
                    ahead,
                    self.invoked_int(caster, &data.wall_place_distance),
                );
                let across = Vec2 {
                    x: Fixed { raw: -ahead.y.raw },
                    y: ahead.x,
                };
                let half = total_length / 2;
                (
                    Self::invoker_ahead(center, across, half),
                    Self::invoker_ahead(center, across, -half),
                )
            }
            _ => return false,
        };
        let interval = self.invoked_ticks(caster, &data.tick_interval).max(1);
        let per_second = self.invoked_int(caster, &data.damage_per_second);
        let pulse = per_second * i32::try_from(interval).unwrap_or(1)
            / i32::try_from(rules::TICKS_PER_SECOND).unwrap_or(30);
        let wall = IceWall {
            owner: caster,
            start,
            end,
            half_width: self.invoked_aoe(caster, &data.wall_width),
            remaining: self.invoked_ticks(caster, &data.duration),
            next_pulse: 0,
            damage: pulse,
            slow_pct: self.invoked_int(caster, &data.slow),
            slow_ticks: self.invoked_ticks(caster, &data.slow_duration),
            root_delay: self.invoked_ticks(caster, &data.root_delay),
            root_ticks: self.invoked_ticks(caster, &data.root_duration),
            root_damage: self.invoked_int(caster, &data.root_damage),
            inside: Vec::new(),
        };
        if self.invoker.walls.len() >= MAX_ICE_WALLS {
            self.invoker.walls.remove(0);
        }
        self.invoker.walls.push(wall);
        true
    }

    /// QWE Deafening Blast: a widening wave that damages, knocks back and disarms. The L25
    /// talent sends it all around the caster.
    pub(crate) fn cast_deafening_blast(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::DEAFENING_BLAST, target, None)
        else {
            return false;
        };
        let data = &d::INVOKER_DEAFENING_BLAST_V;
        let distance = self.invoked_aoe(caster, &data.travel_distance);
        let wave = Front {
            owner: caster,
            kind: FrontKind::DeafeningBlast,
            pos: from,
            dir: self.invoker_heading(caster, from, to),
            speed_per_tick: Self::invoker_step(self.invoked_int(caster, &data.travel_speed)),
            distance_left: rules::units(distance),
            total_distance: rules::units(distance),
            start_radius: self.invoked_aoe(caster, &data.radius_start),
            end_radius: self.invoked_aoe(caster, &data.radius_end),
            wait: 0,
            next_pulse: 0,
            damage: self.invoked_int(caster, &data.damage),
            effect_ticks: self.invoked_ticks(caster, &data.knockback_duration),
            secondary: i32::try_from(self.invoked_ticks(caster, &data.disarm_duration))
                .unwrap_or(0),
            hit: Vec::new(),
            cast_group: None,
        };
        let count = self.invoked_int(caster, &data.radial_count).max(1);
        let cast_group = (count > 1).then(|| {
            self.invoker
                .fronts
                .iter()
                .filter_map(|front| front.cast_group)
                .max()
                .unwrap_or_default()
                .saturating_add(1)
        });
        let heading = bota_core::facing_towards(Vec2::ZERO, wave.dir);
        for at in 0..count {
            let turn = u16::try_from(i64::from(at) * 65_536 / i64::from(count)).unwrap_or(0);
            let facing = bota_proto::Angle {
                brads: heading.brads.wrapping_add(turn),
            };
            let dir = if at == 0 {
                wave.dir
            } else {
                Self::facing_dir(facing)
            };
            self.push_invoker_front(Front {
                dir,
                cast_group,
                ..wave.clone()
            });
        }
        true
    }
}
