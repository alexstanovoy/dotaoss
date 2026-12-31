use dotaoss_core::heroes::mirana::CELESTIAL_QUIVER;
use dotaoss_core::heroes::mirana::data::{
    MIRANA_ARROW_V, MIRANA_CELESTIAL_QUIVER_V, MIRANA_INVIS_V, MIRANA_LEAP_V, MIRANA_STARFALL_V,
};
use dotaoss_core::heroes::mirana::stats::MoonlightForm;
use dotaoss_core::{
    Laying, Lv, ModFlags, ModifierKind as Mk, StatDelta, facing_towards, per_tick, percent_to_bp,
    point_ahead, rules, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Team, UnitKind,
    Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::ground_wave::unit_dir_milli;
use dotaoss_sim::game::systems::mirana::{
    MAX_MIRANA_LEAPS, MAX_MOONLIGHT_BUFFS, MAX_SACRED_ARROWS, MAX_SCEPTER_HITS_PER_ARROW,
    MiranaChargeSlot, MiranaLeap, MoonlightBuff, SacredArrow,
};
use dotaoss_sim::game::systems::modifiers::ApplyCtx;
use dotaoss_sim::game::{
    CastCx, CastResult, HitEffect, Modifier, Prefer, RemovalReason, WENT_OFF, World, push_bounded,
    retain_state,
};

#[dotaoss_derive::kit(MiranaKit)]
impl World {
    /// Q — Starstorm: calls down Magical meteors on all visible enemies in `starfall_radius`
    /// (hitting BKB'd enemies per 7.42), plus a secondary meteor for `secondary_starfall_damage_percent`%
    /// damage on the closest visible enemy within `starfall_secondary_radius`.
    pub fn cast_starfall(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let damage = self.lv_int(caster, &MIRANA_STARFALL_V.damage, lvl);
        let primary_r = self.lv_int(caster, &MIRANA_STARFALL_V.starfall_radius, lvl);
        let secondary_r = self.lv_int(caster, &MIRANA_STARFALL_V.starfall_secondary_radius, lvl);
        let sec_pct = self.lv_int(
            caster,
            &MIRANA_STARFALL_V.secondary_starfall_damage_percent,
            lvl,
        );

        let &team = self.team.get(caster)?;
        // Starstorm's first strike retains the targets acquired at cast.
        for target in self.enemy_area_targets(
            caster,
            origin,
            dotaoss_sim::game::Radius::aoe(primary_r),
            true,
        ) {
            if self.can_see_of(caster, target) {
                self.spawn_starfall_meteor(
                    caster,
                    team,
                    origin,
                    primary_r,
                    dotaoss_core::Damage::whole(damage),
                    16,
                    Some(target),
                    false,
                );
            }
        }
        // Secondary strike picks the closest visible enemy at cast and retargets on impact only
        // if that enemy is no longer a valid target.
        let secondary_target = self
            .enemy_area_query(
                caster,
                origin,
                dotaoss_sim::game::Radius::aoe(secondary_r),
                true,
            )
            .and_then(|query| self.acquire(caster, query.seen_by(team), Prefer::Nearest));
        self.spawn_starfall_meteor(
            caster,
            team,
            origin,
            secondary_r,
            dotaoss_core::Damage::whole(damage).percent(sec_pct),
            40,
            secondary_target,
            true,
        );
        WENT_OFF
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Starstorm meteor spawn bundles zone geometry, damage, delay, and targeting"
    )]
    fn spawn_starfall_meteor(
        &mut self,
        caster: Entity,
        team: Team,
        origin: Vec2,
        radius: i32,
        damage: dotaoss_core::Damage,
        delay_ticks: u32,
        target: Option<Entity>,
        secondary: bool,
    ) {
        let (damage, damage_fraction) = damage.parts();
        self.spawn_ground_zone(dotaoss_sim::game::GroundZone {
            damage,
            damage_fraction,
            ..dotaoss_sim::game::GroundZone::new(
                caster,
                team,
                Ab::STARFALL,
                origin,
                radius,
                delay_ticks,
            )
            .with_impact(
                self.tick,
                dotaoss_sim::game::GroundImpactPayload::Starfall { target, secondary },
            )
        });
    }

    pub fn land_starfall(
        &mut self,
        zone: &dotaoss_sim::game::GroundZone,
        target: Option<Entity>,
        secondary: bool,
    ) {
        let chosen = target
            .filter(|&target| self.valid_spell_hit_enemy(zone.team, target, true))
            .or_else(|| {
                secondary
                    .then(|| {
                        let center = self.pos(zone.owner).unwrap_or(zone.center);
                        self.enemy_area_query(
                            zone.owner,
                            center,
                            dotaoss_sim::game::Radius::aoe(zone.radius),
                            true,
                        )
                        .and_then(|query| {
                            self.acquire(zone.owner, query.seen_by(zone.team), Prefer::Nearest)
                        })
                    })
                    .flatten()
            });
        if let Some(target) =
            chosen.filter(|&target| self.valid_spell_hit_enemy(zone.team, target, true))
        {
            if let Some(at) = self.pos(target) {
                self.emit_spot_landed(Inflictor::Ability(Ab::STARFALL), zone.owner, at);
            }
            self.push_spell_damage(
                Some(zone.owner),
                Ab::STARFALL,
                target,
                dotaoss_core::Damage::from_parts(zone.damage, zone.damage_fraction),
                Dk::Magical,
            );
        }
    }

    /// W — Sacred Arrow: directional linear skillshot scaling stun and bonus Magical damage with
    /// travel distance; instantly kills non-ancient creeps; L25R fires 2 extra arrows at ±25°;
    /// Scepter triggers Starstorm along flight path and on impact.
    pub fn cast_sacred_arrow(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let (from, to, side) =
            self.validate_point_cast(caster, Ab::SACRED_ARROW, target, Some(0))?;
        let fallback = self.facing_of(caster);
        let base_angle = if to == from {
            fallback
        } else {
            facing_towards(from, to)
        };
        let extra_arrows = self.lv_int(caster, &MIRANA_ARROW_V.extra_arrows, lvl);
        let extra_deg = self.lv_int(caster, &MIRANA_ARROW_V.extra_arrows_angle, lvl);
        let delta_brads = ((i64::from(extra_deg) * 65_536) / 360) as u16;
        let angles = [
            base_angle,
            Angle {
                brads: base_angle.brads.wrapping_add(delta_brads),
            },
            Angle {
                brads: base_angle.brads.wrapping_sub(delta_brads),
            },
        ];
        let count = if extra_arrows >= 2 && delta_brads > 0 {
            3
        } else {
            1
        };
        let template = self.sacred_arrow_template(caster, lvl, side, from);
        for (index, angle) in angles.into_iter().take(count).enumerate() {
            let ahead = point_ahead(from, angle, rules::units(1000));
            let (dx, dy, _) = unit_dir_milli(from, ahead, angle);
            if self.mirana.arrows.len() >= MAX_SACRED_ARROWS {
                let evicted = self.mirana.arrows.remove(0);
                self.finish_sacred_arrow(&evicted, None);
            }
            let speed = self.lv_int(caster, &MIRANA_ARROW_V.arrow_speed, lvl).max(1);
            let body = self.launch_linear_flight(
                caster,
                Ab::SACRED_ARROW,
                from,
                angle,
                side,
                rules::units(speed),
            );
            self.mirana.arrows.push(SacredArrow {
                body: Some(body),
                dir_x_milli: dx as i16,
                dir_y_milli: dy as i16,
                is_primary: index == 0,
                scepter_hit: Vec::new(),
                ..template
            });
        }
        WENT_OFF
    }

    fn sacred_arrow_template(
        &self,
        caster: Entity,
        lvl: usize,
        team: Team,
        pos: Vec2,
    ) -> SacredArrow {
        let arrow = &MIRANA_ARROW_V;
        let value = |value: &Lv| self.lv_int(caster, value, lvl);
        let ticks = |value: &Lv| self.lv_ticks(caster, value, lvl);
        let min_stun_ticks = ticks(&arrow.arrow_min_stun).clamp(1, u32::from(u16::MAX)) as u16;
        SacredArrow {
            caster,
            body: None,
            team,
            origin: pos,
            pos,
            dir_x_milli: 0,
            dir_y_milli: 0,
            speed_per_tick: per_tick(rules::units(value(&arrow.arrow_speed).max(1))),
            width: value(&arrow.arrow_width).max(1),
            max_range: rules::units(value(&arrow.arrow_range).max(1)),
            traveled: Fixed::ZERO,
            max_stun_range: value(&arrow.arrow_max_stunrange).max(1),
            min_stun_ticks,
            max_stun_ticks: ticks(&arrow.arrow_max_stun)
                .clamp(u32::from(min_stun_ticks), u32::from(u16::MAX))
                as u16,
            base_damage: value(&arrow.ability_damage),
            bonus_damage: value(&arrow.arrow_bonus_damage),
            vision_radius: self
                .ability_reach(caster, Ab::SACRED_ARROW, value(&arrow.arrow_vision))
                .to_int(),
            impact_vision_ticks: ticks(&arrow.ability_duration),
            level: u8::try_from(lvl).unwrap_or(0),
            is_primary: true,
            scepter_hit: Vec::new(),
        }
    }

    /// E — Leap: charge-based forward jump granting Attack Speed and Movement Speed;
    /// Shard grants +1 Leap charge and restores Celestial Quiver charges on Leap.
    pub fn cast_leap(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let facing = self.transform.get(caster)?.facing;

        let adjust = self.consume_ability_charge(caster, Ab::LEAP)?;
        self.begin_leap_flight(caster, lvl, origin, facing);
        self.apply_leap_buff(caster, lvl);
        Some(adjust)
    }

    fn begin_leap_flight(&mut self, caster: Entity, lvl: usize, origin: Vec2, facing: Angle) {
        let distance = rules::units(
            self.lv_int(caster, &MIRANA_LEAP_V.leap_distance, lvl)
                .max(1),
        );
        let speed = self.lv_int(caster, &MIRANA_LEAP_V.leap_speed, lvl).max(1);
        let ahead = point_ahead(origin, facing, rules::units(1000));
        let (dx, dy, _) = unit_dir_milli(origin, ahead, facing);
        let step_per_tick = per_tick(rules::units(speed)).max(Fixed::EPSILON);
        let flight_ticks = (distance.raw / step_per_tick.raw.max(1)).max(1) as u32 + 2;

        self.mirana.leaps.retain(|leap| leap.unit != caster);
        push_bounded(
            &mut self.mirana.leaps,
            MAX_MIRANA_LEAPS,
            MiranaLeap {
                unit: caster,
                dir_x_milli: dx as i16,
                dir_y_milli: dy as i16,
                step_per_tick,
                distance_left: distance,
            },
        );
        self.lay_mod(
            caster,
            Mk::state(Ef::MIRANA_LEAP, ModFlags::FREE_PATHING),
            caster,
            Ab::LEAP,
            flight_ticks,
        );
    }

    fn apply_leap_buff(&mut self, caster: Entity, lvl: usize) {
        let already_buffed = self.has_leap_buff(caster);
        let duration = self
            .lv_ticks(caster, &MIRANA_LEAP_V.leap_bonus_duration, lvl)
            .max(1);
        self.lay_mod(
            caster,
            self.laid_mod(Ef::MIRANA_LEAP_BUFF, caster, lvl),
            caster,
            Ab::LEAP,
            duration,
        );
        self.forget_walk(caster);
        self.ensure_stats(caster);

        // Shard charges last as long as Leap's buff and are spent first.
        if self.carried_level(caster, Ab::CELESTIAL_QUIVER) > 0 {
            let charges = self.lv_int(caster, &MIRANA_CELESTIAL_QUIVER_V.quiver_restore, 0);
            if charges > 0 {
                let entry = self.quiver_charge_slot(caster);
                if !already_buffed {
                    entry.temporary_charges = 0;
                }
                entry.temporary_charges = entry.temporary_charges.saturating_add(charges as u8);
            }
        }
    }

    fn has_leap_buff(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|modifier| modifier.kind.effect_id() == Ef::MIRANA_LEAP_BUFF)
        })
    }

    pub fn consume_temporary_quiver_charge(&mut self, unit: Entity) -> bool {
        if self.temporary_quiver_charges(unit) == 0 {
            return false;
        }
        self.quiver_charge_slot(unit).temporary_charges -= 1;
        true
    }

    fn quiver_charge_slot(&mut self, unit: Entity) -> &mut MiranaChargeSlot {
        let capacity = self.quiver_capacity(unit);
        MiranaChargeSlot::get_or_insert(&mut self.mirana.quiver_charges, unit, capacity)
    }

    pub fn quiver_capacity(&self, unit: Entity) -> u8 {
        self.lv_int(unit, &MIRANA_CELESTIAL_QUIVER_V.ability_charges, 0)
            .clamp(1, i32::from(u8::MAX)) as u8
    }

    pub fn cast_celestial_quiver(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let range = self
            .stats
            .get(caster)
            .map_or(0, |stats| stats.attack_range.to_int());
        let aimed =
            self.validate_unit_cast(caster, Ab::CELESTIAL_QUIVER, target, Some(range), false)?;
        if self.disarmed(caster)
            || self.attack_immune(aimed.target)
            || !self.open_to_attack_from(caster, aimed.target)
        {
            return None;
        }
        let effect = self.prepare_quiver_attack(caster, aimed.target)?;
        self.launch_orb_attack(caster, aimed.target, effect);
        WENT_OFF
    }

    pub fn autocast_quiver(&mut self, attacker: Entity, target: Entity) -> HitEffect {
        if self.ability_auto_cast(attacker, Ab::CELESTIAL_QUIVER) {
            self.prepare_quiver_attack(attacker, target)
                .unwrap_or(HitEffect::None)
        } else {
            HitEffect::None
        }
    }

    fn prepare_quiver_attack(&mut self, attacker: Entity, target: Entity) -> Option<HitEffect> {
        let kind = *self.kind.get(target)?;
        let own_side = self.team.get(attacker)? == self.team.get(target)?;
        if self.carried_level(attacker, Ab::CELESTIAL_QUIVER) == 0
            || !self.alive(attacker)
            || !self.passive_active(attacker, Ab::CELESTIAL_QUIVER)
            || self.wears_illusion(attacker)
            || kind == UnitKind::Courier
            || !CELESTIAL_QUIVER.targets.takes(kind, own_side)
        {
            return None;
        }
        self.consume_ability_charge(attacker, Ab::CELESTIAL_QUIVER)?;

        Some(HitEffect::CelestialQuiver {
            damage: self.lv_int(attacker, &MIRANA_CELESTIAL_QUIVER_V.bonus_damage, 0),
        })
    }

    pub fn on_quiver_landed(&mut self, attacker: Entity, target: Entity, effect: HitEffect) {
        if let HitEffect::CelestialQuiver { damage } = effect {
            self.magic_hit(attacker, Ab::CELESTIAL_QUIVER, target, damage);
        }
    }

    /// R — Moonlight Shadow: grants all living allied heroes globally invisibility (with fade and
    /// re-fade delay), bonus movement speed and L15R evasion. The caster also gains outgoing damage.
    pub fn cast_moonlight_shadow(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let side = self.team.get(caster).copied()?;
        if !self.alive(caster) {
            return None;
        }
        let fade_delay = self
            .lv_ticks(caster, &MIRANA_INVIS_V.fade_delay, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let duration = self.lv_ticks(caster, &MIRANA_INVIS_V.duration, lvl);
        let [ally_bonus, own_bonus] = [MoonlightForm::Ally, MoonlightForm::Own].map(|form| {
            let values = self.caster_values(caster);
            let laying = Laying::new(lvl, &values).with_form(form);
            Self::effect_stat(Ef::MOONLIGHT_SHADOW, &laying).delta
        });

        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.team.get(e) == Some(&side)
                    && self.kind.get(e) == Some(&UnitKind::Hero)
                    && !self.wears_illusion(e)
            })
            .collect();

        for ally in allies {
            let lasts = self
                .lengthened_buff_ticks(ally, Some(caster), duration)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let buff = MoonlightBuff {
                unit: ally,
                caster,
                fade_delay,
                fade_left: fade_delay,
                remaining: lasts,
                total: lasts,
                move_pct: ally_bonus.move_speed_pct(),
                evasion_pct: ally_bonus.evasion_pct,
                outgoing_dmg_pct: if ally == caster {
                    own_bonus.outgoing_damage_pct
                } else {
                    ally_bonus.outgoing_damage_pct
                },
            };
            if let Some(existing) = self.mirana.moonlight.iter_mut().find(|m| m.unit == ally) {
                *existing = buff;
            } else {
                push_bounded(&mut self.mirana.moonlight, MAX_MOONLIGHT_BUFFS, buff);
            }
            self.sync_moonlight_modifier(buff, false);
        }
        WENT_OFF
    }

    /// Lays the modifier of `buff` anew, with the clock the buff has run: its length was settled
    /// when it was cast, so nothing lengthens what is left of it again.
    fn sync_moonlight_modifier(&mut self, buff: MoonlightBuff, invisible: bool) {
        let flags = if invisible {
            ModFlags::INVISIBLE
        } else {
            ModFlags::NONE
        };
        let mut worn = Modifier::from_delta(
            Mk::stat_mod(
                Ef::MOONLIGHT_SHADOW,
                StatDelta {
                    move_speed_bp: percent_to_bp(if invisible { buff.move_pct } else { 0 }),
                    evasion_pct: buff.evasion_pct,
                    outgoing_damage_pct: buff.outgoing_dmg_pct,
                    ..StatDelta::ZERO
                },
                flags,
            ),
            Some(buff.caster),
            Some(Inflictor::Ability(Ab::MOONLIGHT_SHADOW)),
            Some(u32::from(buff.remaining).max(1)),
        );
        worn.modifier.set_ticks_total(u32::from(buff.total));
        self.apply_modifier(ApplyCtx::fixed(buff.unit), worn);
        self.ensure_stats(buff.unit);
    }

    /// Resets Moonlight Shadow fade delay when an affected hero attacks or casts, allowing
    /// re-fade while the buff's remaining duration holds.
    pub fn break_moonlight_shadow_invis(&mut self, unit: Entity) {
        let Some(entry) = self.mirana.moonlight.iter_mut().find(|m| m.unit == unit) else {
            return;
        };
        let was_invis = entry.fade_left == 0;
        entry.fade_left = entry.fade_delay;
        let snapshot = *entry;
        if was_invis {
            self.sync_moonlight_modifier(snapshot, false);
        }
    }

    /// Per-tick Mirana update: advances Sacred Arrows, Leap flights, Moonlight Shadow fade/re-fade,
    /// and Leap/Celestial Quiver charge restoration.
    #[inline(never)]
    pub fn tick_mirana(&mut self) {
        self.tick_mirana_arrows();
        self.tick_mirana_leaps();
        self.tick_mirana_moonlight();
        let mut buffs = std::mem::take(&mut self.mirana.quiver_charges);
        for slot in &mut buffs {
            if !self.has_leap_buff(slot.unit) {
                slot.temporary_charges = 0;
            }
        }
        self.mirana.quiver_charges = buffs;
    }

    fn tick_mirana_arrows(&mut self) {
        retain_state!(self.mirana.arrows, |arrow| self.advance_sacred_arrow(arrow));
    }

    fn advance_sacred_arrow(&mut self, arrow: &mut SacredArrow) -> bool {
        let remaining = arrow.max_range - arrow.traveled;
        if remaining <= Fixed::ZERO {
            self.finish_sacred_arrow(arrow, None);
            return false;
        }
        let prev = arrow.pos;
        let step = arrow.speed_per_tick.min(remaining);
        let next = Vec2 {
            x: Fixed {
                raw: prev.x.raw
                    + ((i64::from(arrow.dir_x_milli) * i64::from(step.raw)) / 1000) as i32,
            },
            y: Fixed {
                raw: prev.y.raw
                    + ((i64::from(arrow.dir_y_milli) * i64::from(step.raw)) / 1000) as i32,
            },
        };
        arrow.pos = next;
        if let Some(body) = arrow.body {
            self.move_linear_flight(body, next);
        }
        arrow.traveled += step;

        if arrow.vision_radius > 0 {
            self.add_fow_viewer(arrow.team, next, arrow.vision_radius, 2);
        }
        self.storm_sacred_arrow_path(arrow);

        let width = rules::units(arrow.width);
        let victim = self
            .entities
            .iter()
            .filter(|&unit| self.valid_area_enemy(arrow.team, unit, true))
            .filter_map(|unit| {
                let pos = self.pos(unit)?;
                let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
                let within =
                    segment_distance_squared(pos, prev, next) <= (width + hull).squared_raw();
                within.then(|| (pos.distance_squared(prev), unit.index().0, unit))
            })
            .min_by_key(|&(distance, index, _)| (distance, index))
            .map(|(_, _, unit)| unit);

        if let Some(victim) = victim {
            self.finish_sacred_arrow(arrow, Some(victim));
            self.resolve_sacred_arrow_hit(arrow, victim);
            false
        } else {
            let flying = arrow.traveled < arrow.max_range;
            if !flying {
                self.finish_sacred_arrow(arrow, None);
            }
            flying
        }
    }

    fn finish_sacred_arrow(&mut self, arrow: &SacredArrow, victim: Option<Entity>) {
        if let Some(body) = arrow.body {
            let reason = if victim.is_some() {
                dotaoss_proto::FlightEnd::Impact
            } else {
                dotaoss_proto::FlightEnd::Expired
            };
            self.finish_linear_flight(body, arrow.pos, victim, reason);
        }
    }

    fn storm_sacred_arrow_path(&mut self, arrow: &mut SacredArrow) {
        if !arrow.is_primary {
            return;
        }
        let scepter_radius = self.lv_int(
            arrow.caster,
            &MIRANA_ARROW_V.scepter_radius,
            usize::from(arrow.level),
        );
        if scepter_radius <= 0 {
            return;
        }
        let Some(starstorm_rank) =
            dotaoss_core::Rank::learned(self.carried_level(arrow.caster, Ab::STARFALL))
        else {
            return;
        };
        let damage = self.lv_int(
            arrow.caster,
            &MIRANA_STARFALL_V.damage,
            starstorm_rank.index(),
        );
        if damage <= 0 {
            return;
        }
        let nearby = self.enemy_area_targets(
            arrow.caster,
            arrow.pos,
            dotaoss_sim::game::Radius::aoe(scepter_radius),
            true,
        );
        for enemy in nearby {
            if arrow.scepter_hit.len() >= MAX_SCEPTER_HITS_PER_ARROW {
                break;
            }
            if self.can_see_of(arrow.caster, enemy) && !arrow.scepter_hit.contains(&enemy) {
                arrow.scepter_hit.push(enemy);
                self.spawn_starfall_meteor(
                    arrow.caster,
                    arrow.team,
                    arrow.pos,
                    scepter_radius,
                    dotaoss_core::Damage::whole(damage),
                    16,
                    Some(enemy),
                    false,
                );
            }
        }
    }

    fn resolve_sacred_arrow_hit(&mut self, arrow: &SacredArrow, victim: Entity) {
        if arrow.vision_radius > 0 && arrow.impact_vision_ticks > 0 {
            self.add_fow_viewer(
                arrow.team,
                self.pos(victim).unwrap_or(arrow.pos),
                arrow.vision_radius,
                arrow.impact_vision_ticks,
            );
        }
        let dist_raw = self.pos(victim).map_or(arrow.traveled.raw, |vpos| {
            dotaoss_core::isqrt64((vpos - arrow.origin).length_squared()) as i32
        });
        let max_d_raw = rules::units(arrow.max_stun_range.max(1)).raw;
        let clamped_raw = dist_raw.clamp(0, max_d_raw);
        let stun_span = i64::from(arrow.max_stun_ticks.saturating_sub(arrow.min_stun_ticks));
        let stun_ticks = (i64::from(arrow.min_stun_ticks)
            + stun_span * i64::from(clamped_raw) / i64::from(max_d_raw))
        .clamp(1, i64::from(u16::MAX)) as u32;
        let total_dmg = dotaoss_core::Damage::whole(arrow.base_damage).saturating_add(
            dotaoss_core::Damage::whole(arrow.bonus_damage)
                .ratio(i64::from(clamped_raw), i64::from(max_d_raw)),
        );

        let is_hero = self.is_hero(victim);
        let is_creep_hero = self.is_creep_hero(victim);
        let is_ancient = self.def.get(victim).is_some_and(|d| d.0.ancient);
        let is_roshan = self.kind.get(victim) == Some(&UnitKind::Roshan);
        let immune = self.blocks_instant_effect(victim, false);

        if !is_hero && !is_creep_hero && !is_ancient && !is_roshan && !immune {
            // Instantly kills non-ancient creeps via HP removal so overkill damage does not
            // propagate through Fatal Bonds or other damage-reaction hooks.
            self.kill_by_hp_removal_from(
                Some(arrow.caster),
                victim,
                Some(Inflictor::Ability(Ab::SACRED_ARROW)),
            );
        } else {
            self.push_spell_damage(
                Some(arrow.caster),
                Ab::SACRED_ARROW,
                victim,
                total_dmg,
                Dk::Magical,
            );
            self.lay_stat_mod(
                victim,
                Mk::Stunned,
                arrow.caster,
                Ab::SACRED_ARROW,
                stun_ticks,
            );
        }

        self.storm_sacred_arrow_impact(arrow, victim);
    }

    fn storm_sacred_arrow_impact(&mut self, arrow: &SacredArrow, victim: Entity) {
        if !arrow.is_primary {
            return;
        }
        let pct = self.lv_int(
            arrow.caster,
            &MIRANA_ARROW_V.scepter_starstorm_target_pct,
            usize::from(arrow.level),
        );
        if pct <= 0 {
            return;
        }
        let Some(starstorm_rank) =
            dotaoss_core::Rank::learned(self.carried_level(arrow.caster, Ab::STARFALL))
        else {
            return;
        };
        let base_damage = self.lv_int(
            arrow.caster,
            &MIRANA_STARFALL_V.damage,
            starstorm_rank.index(),
        );
        let damage = dotaoss_core::Damage::whole(base_damage).percent(pct);
        if damage.parts() == (0, 0) {
            return;
        }
        let at = self.pos(victim).unwrap_or(arrow.pos);
        self.spawn_starfall_meteor(
            arrow.caster,
            arrow.team,
            at,
            0,
            damage,
            16,
            Some(victim),
            false,
        );
    }

    fn tick_mirana_leaps(&mut self) {
        if self.mirana.leaps.is_empty() {
            return;
        }
        let leaps = std::mem::take(&mut self.mirana.leaps);
        let mut kept = Vec::with_capacity(leaps.len());
        for mut leap in leaps {
            if !self.alive(leap.unit) {
                continue;
            }
            let Some(cur) = self.pos(leap.unit) else {
                continue;
            };
            if self.motion_interrupted_by_cyclone(leap.unit) {
                self.remove_stat_effect(leap.unit, RemovalReason::Removed, Ef::MIRANA_LEAP);
                continue;
            }
            let step = leap.step_per_tick.min(leap.distance_left);
            let raw_next = Vec2 {
                x: Fixed {
                    raw: cur.x.raw
                        + ((i64::from(leap.dir_x_milli) * i64::from(step.raw)) / 1000) as i32,
                },
                y: Fixed {
                    raw: cur.y.raw
                        + ((i64::from(leap.dir_y_milli) * i64::from(step.raw)) / 1000) as i32,
                },
            };
            let clamped = dotaoss_core::clamp_to_map(raw_next);
            leap.distance_left = (leap.distance_left - step).max(Fixed::ZERO);

            if leap.distance_left <= Fixed::ZERO {
                self.remove_stat_effect(leap.unit, RemovalReason::Expired, Ef::MIRANA_LEAP);
                let landing = self.settle_landing_for(leap.unit, clamped);
                if let Some(t) = self.transform.get_mut(leap.unit) {
                    t.step_to(landing.at);
                }
            } else {
                if let Some(t) = self.transform.get_mut(leap.unit) {
                    t.step_to(clamped);
                }
                kept.push(leap);
            }
        }
        self.mirana.leaps = kept;
    }

    fn tick_mirana_moonlight(&mut self) {
        retain_state!(self.mirana.moonlight, |buff| {
            if !self.alive(buff.unit) || buff.remaining <= 1 {
                self.remove_stat_effect(buff.unit, RemovalReason::Expired, Ef::MOONLIGHT_SHADOW);
                return false;
            }
            buff.remaining -= 1;
            if buff.fade_left > 0 {
                buff.fade_left -= 1;
                if buff.fade_left == 0 {
                    self.sync_moonlight_modifier(*buff, true);
                }
            }
            true
        });
    }

    /// Cleans all Mirana runtime state owned by or targeting `entity`.
    #[inline(never)]
    pub fn teardown_mirana(&mut self, entity: Entity, full: bool) {
        self.mirana.leaps.retain(|l| l.unit != entity);
        self.mirana.moonlight.retain(|m| m.unit != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |m| {
            matches!(m.kind.effect_id(), Ef::MIRANA_LEAP | Ef::MOONLIGHT_SHADOW)
        });
        if full {
            let dropped: Vec<_> = self
                .mirana
                .arrows
                .extract_if(.., |arrow| arrow.caster == entity)
                .collect();
            for arrow in dropped {
                self.finish_sacred_arrow(&arrow, None);
            }
            self.mirana.quiver_charges.retain(|c| c.unit != entity);
        }
    }
}
