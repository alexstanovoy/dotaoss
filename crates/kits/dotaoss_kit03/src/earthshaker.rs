use dotaoss_core::{
    ModifierKind, facing_towards, kind_def, move_towards, point_along, rules,
    segment_distance_squared, slugger_body_damage,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::earthshaker::{FISSURE_START_OFFSET, MAX_ECHO_PROJECTILES};
use dotaoss_sim::game::systems::elder_titan::closest_point_on_segment;
use dotaoss_sim::game::systems::ground_wave::{offset_by_milli, unit_dir_milli};
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastOrigin, CastResult, Fissure, Landing, Leaping, MAX_ACTIVE_FISSURES,
    Pierce, Radius, TrackingPayload, TrackingProjectile, WENT_OFF, World, push_bounded,
};

#[dotaoss_derive::kit(EarthshakerKit)]
impl World {
    fn es_caster(&self, caster: Entity) -> Option<(Vec2, Team)> {
        self.alive(caster)
            .then(|| self.pos(caster).zip(self.team.get(caster).copied()))
            .flatten()
    }

    fn es_hit(&mut self, by: Entity, id: AbilityId, on: Entity, dmg: i32) {
        self.magic_hit(by, id, on, dmg);
    }

    fn es_stun(&mut self, by: Entity, id: AbilityId, effect: EffectId, on: Entity, ticks: u32) {
        self.lay_mod(on, ModifierKind::Marker { effect }, by, id, ticks);
    }

    /// Casts Fissure: spawns an impassable wall, triggers Aftershock, pushes blocking units aside,
    /// and damages + stuns enemies along the line.
    pub fn cast_fissure(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        assert!(level <= rules::FISSURE_DURATION_TICKS.len());
        let (Target::Pos(spot), Some((origin, side))) = (target, self.es_caster(caster)) else {
            return None;
        };
        let (dx, dy, _) = unit_dir_milli(origin, spot, self.facing_of(caster));
        let base_range = self
            .talented(caster, rules::FISSURE_RANGE_VALUE, level)
            .trunc();
        let range = self.reach_of(caster, base_range);
        let start =
            dotaoss_core::clamp_to_map(offset_by_milli(origin, dx, dy, FISSURE_START_OFFSET));
        let end = dotaoss_core::clamp_to_map(offset_by_milli(origin, dx, dy, range));
        let wall = Fissure {
            caster,
            team: side,
            source: AbilityId::FISSURE,
            start,
            end,
            wall_radius: rules::FISSURE_WALL_RADIUS,
            expires_at: self.tick.saturating_add(dotaoss_core::ability_rank_value(
                &rules::FISSURE_DURATION_TICKS,
                level,
            )),
            shard: self.has_shard(caster),
        };
        // Replay-verified 7.42 order: Aftershock fires on the same tick right before Fissure,
        // and Shard Fissure does not release Aftershock along its own newly created wall.
        self.trigger_aftershock(caster);
        push_bounded(&mut self.fissures, MAX_ACTIVE_FISSURES, wall);

        let dmg = self
            .talented(caster, rules::FISSURE_DAMAGE_VALUE, level)
            .trunc();
        let stun = dotaoss_core::ability_rank_value(&rules::FISSURE_STUN_TICKS, level);
        let hit_r = rules::units(rules::FISSURE_RADIUS);

        let query = AreaQuery::both(side, start, hit_r, Pierce::NoBkb);
        for unit in self.area_targets_along(query, end) {
            if unit == caster {
                continue;
            }
            let Some(u_pos) = self.pos(unit) else {
                continue;
            };
            self.push_unit_off_fissure(unit, u_pos, start, end, (dx, dy), wall.wall_radius);
            if self.foes(caster, unit) {
                self.es_hit(caster, AbilityId::FISSURE, unit, dmg);
                self.es_stun(
                    caster,
                    AbilityId::FISSURE,
                    EffectId::FISSURE_STUN,
                    unit,
                    stun,
                );
            }
        }
        WENT_OFF
    }

    fn push_unit_off_fissure(
        &mut self,
        unit: Entity,
        u_pos: Vec2,
        start: Vec2,
        end: Vec2,
        (dx, dy): (i32, i32),
        wall_radius: i32,
    ) {
        let body = self.landing_body(unit);
        let clearance = rules::units(wall_radius) + body.radius;
        let distance = segment_distance_squared(u_pos, start, end);
        if distance >= clearance.squared_raw() {
            return;
        }
        // Raw fixed-point slack (4 / 65536 u) absorbs projection/division truncation so off-axis
        // push goals never land 1..2 raw units inside `fissure_fits`.
        let fixed_slack = Fixed { raw: 4 };
        let goal = dotaoss_core::clamp_to_map(fissure_push_goal(
            u_pos,
            start,
            end,
            (dx, dy),
            clearance + fixed_slack,
        ));
        let obstacles = self.walking_obstacles(unit, &[]);
        let limit = rules::units(rules::FISSURE_MAX_PUSH);
        if goal.within(u_pos, limit) && obstacles.fissure_fits(goal, body.radius) {
            self.relocate_unit(unit, goal, Default::default());
        } else if let Some(at) = self.find_clear_space(body, goal, |at| {
            at.within(u_pos, limit) && obstacles.fissure_fits(at, body.radius)
        }) {
            self.relocate_unit(unit, at, Default::default());
        }
    }

    fn apply_enchant_totem_buff(&mut self, caster: Entity, level: usize) {
        let scepter = self.has_scepter(caster);
        let damage_pct = self
            .talented(caster, rules::ENCHANT_TOTEM_DAMAGE_PCT_VALUE, level)
            .trunc();
        let cleave_pct = if scepter {
            rules::ENCHANT_TOTEM_SCEPTER_CLEAVE_PCT as u8
        } else {
            0
        };
        self.lay_stat_mod(
            caster,
            ModifierKind::EnchantTotem {
                damage_pct,
                cleave_pct,
            },
            caster,
            AbilityId::ENCHANT_TOTEM,
            rules::ENCHANT_TOTEM_DURATION_TICKS,
        );
    }

    /// Casts Enchant Totem: empowers next melee attack with bonus base damage, +100 range,
    /// True Strike, and (with Scepter) 50% Cleave plus optional 950-range leap.
    pub fn cast_enchant_totem(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let origin = self.pos(caster).filter(|_| self.alive(caster))?;
        let scepter = self.has_scepter(caster);

        if let Target::Pos(spot) = target
            && scepter
            && spot != origin
        {
            let max_d = self.reach_of(caster, rules::ENCHANT_TOTEM_SCEPTER_DISTANCE);
            let aim = dotaoss_core::clamp_to_map(move_towards(origin, spot, rules::units(max_d)));
            if let Some(t) = self.transform.get_mut(caster) {
                t.facing = facing_towards(origin, aim);
            }
            let ability = AbilityId::ENCHANT_TOTEM;
            let level = (level + 1) as u8;
            let mut leap = self
                .push_from(
                    caster,
                    Inflictor::Ability(ability),
                    [origin, aim],
                    Fixed::ZERO,
                )
                .in_arc(
                    self.tick,
                    rules::ENCHANT_TOTEM_SCEPTER_LEAP_TICKS
                        + dotaoss_data::measured::ENCHANT_TOTEM_LEAP_EXTRA_TICKS,
                    dotaoss_data::measured::ENCHANT_TOTEM_FLIGHT_PEAK.to_int(),
                    0,
                    Some(Landing {
                        damage: 0,
                        health_growth: None,
                        level,
                        kind: DamageKind::Magical,
                        stun: 0,
                        origin: CastOrigin::Primary,
                        leap: Some(Leaping {
                            ability,
                            level,
                            leaps_left: 0,
                        }),
                        area_radius: 0,
                    }),
                );
            leap.effect = Some(EffectId::ENCHANT_TOTEM_LEAP);
            let _ = self.start_forced_motion(caster, leap);
        } else {
            self.apply_enchant_totem_buff(caster, level);
            self.trigger_aftershock(caster);
        }
        WENT_OFF
    }

    /// Called when Aghanim's Scepter Enchant Totem leap lands: grants Enchant Totem and triggers Aftershock.
    pub fn land_enchant_totem(&mut self, caster: Entity) {
        if self.alive(caster) {
            let level = usize::from(
                self.carried_level(caster, AbilityId::ENCHANT_TOTEM)
                    .saturating_sub(1),
            )
            .min(3);
            self.apply_enchant_totem_buff(caster, level);
            self.trigger_aftershock(caster);
        }
    }

    /// Passive Aftershock: Magical damage and stun in widened `350` radius; with Shard,
    /// also triggers along Earthshaker's active Fissures for `50%` stun duration.
    pub fn trigger_aftershock(&mut self, caster: Entity) {
        let lvl = self.carried_level(caster, AbilityId::AFTERSHOCK);
        if lvl == 0
            || !self.passive_active(caster, AbilityId::AFTERSHOCK)
            || self.wears_illusion(caster)
        {
            return;
        }
        let Some((at, side)) = self.es_caster(caster) else {
            return;
        };
        let idx = usize::from(lvl - 1);
        let radius = self.ability_reach(caster, AbilityId::AFTERSHOCK, rules::AFTERSHOCK_RANGE);
        let dmg = self
            .talented(caster, rules::AFTERSHOCK_DAMAGE_VALUE, idx)
            .trunc();
        let stun = dotaoss_core::ability_rank_value(&rules::AFTERSHOCK_STUN_TICKS, idx);

        let mut targets = self.area_targets(AreaQuery::enemies(side, at, radius, Pierce::NoBkb));
        let direct = targets.len();
        if self.has_shard(caster) {
            // A unit covered by several Fissures or by the direct shock is hit only once.
            let mut pulse_spots = Vec::new();
            for wall in self
                .fissures
                .iter()
                .filter(|wall| wall.caster == caster && wall.source == AbilityId::FISSURE)
            {
                let query = AreaQuery::enemies(side, wall.start, radius, Pierce::NoBkb);
                for unit in self.area_targets_along(query, wall.end) {
                    targets.push_unique(unit);
                }
                pulse_spots.push(Vec2 {
                    x: Fixed {
                        raw: ((i64::from(wall.start.x.raw) + i64::from(wall.end.x.raw)) / 2) as i32,
                    },
                    y: Fixed {
                        raw: ((i64::from(wall.start.y.raw) + i64::from(wall.end.y.raw)) / 2) as i32,
                    },
                });
            }
            for spot in pulse_spots {
                self.emit_spot_landed(Inflictor::Ability(AbilityId::AFTERSHOCK), caster, spot);
            }
            targets[direct..].sort_unstable();
        }
        let shard_stun = (stun * rules::FISSURE_SHARD_AFTERSHOCK_STUN_PCT as u32 / 100).max(1);
        for (index, unit) in targets.into_iter().enumerate() {
            self.es_hit(caster, AbilityId::AFTERSHOCK, unit, dmg);
            self.es_stun(
                caster,
                AbilityId::AFTERSHOCK,
                EffectId::AFTERSHOCK_STUN,
                unit,
                if index < direct { stun } else { shard_stun },
            );
        }
    }

    /// Casts Echo Slam: triggers Aftershock, deals initial Magical damage, and spawns echo
    /// `TrackingProjectile`s (2 per enemy hero, 1 per non-hero enemy).
    pub fn cast_echo_slam(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        assert!(level < rules::ECHO_SLAM_INITIAL_DAMAGE.len());
        let (at, side) = self.es_caster(caster)?;
        self.trigger_aftershock(caster);

        let initial = rules::ECHO_SLAM_INITIAL_DAMAGE[level];
        let echo_dmg = self
            .talented(caster, rules::ECHO_SLAM_ECHO_DAMAGE_VALUE, level)
            .trunc();

        for victim in self.enemy_area_targets(
            caster,
            at,
            Radius::aoe(rules::ECHO_SLAM_DAMAGE_RANGE),
            false,
        ) {
            self.es_hit(caster, AbilityId::ECHO_SLAM, victim, initial);
        }

        let mut spawned = 0usize;
        for emitter in self.enemy_area_targets(
            caster,
            at,
            Radius::aoe(rules::ECHO_SLAM_SEARCH_RANGE),
            false,
        ) {
            let Some(epos) = self.pos(emitter) else {
                continue;
            };
            let echoes = 1 + usize::from(self.is_real_hero(emitter));
            for target in self.enemy_area_targets(
                caster,
                epos,
                Radius::aoe(rules::ECHO_SLAM_ECHO_RANGE),
                false,
            ) {
                if target == emitter {
                    continue;
                }
                let Some(tpos) = self.pos(target) else {
                    continue;
                };
                for _ in 0..echoes {
                    if spawned >= MAX_ECHO_PROJECTILES {
                        return WENT_OFF;
                    }
                    let proj = Fissure::echo_projectile(caster, target, tpos, echo_dmg);
                    self.spawn_tracking_projectile(epos, side, proj);
                    spawned += 1;
                }
            }
        }
        WENT_OFF
    }

    /// Resolves an Echo Slam tracking projectile impact on its target.
    pub fn echo_slam_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::EchoSlam { damage } = proj.payload else {
            return;
        };
        if !self.alive(proj.target) || self.is_spell_blocked(proj.target, false) {
            return;
        }
        self.emit_projectile_landed(missile, &proj, proj.last_pos);
        self.es_hit(proj.owner, AbilityId::ECHO_SLAM, proj.target, damage);
    }

    /// Innate Slugger: launches slain enemy unit's body away from Earthshaker as a linear
    /// `GroundWave` dealing `(27+3*lvl)` / `(135+15*lvl)` + `7%` slain max HP Magical damage.
    #[inline(never)]
    pub fn on_kill_slugger(&mut self, killer: Entity, victim: Entity) {
        let has_slugger = self
            .modifiers
            .get(killer)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == EffectId::SLUGGER));
        let Some((kpos, kside)) = self.es_caster(killer) else {
            return;
        };
        if !has_slugger
            || !self.passive_active(killer, AbilityId::SLUGGER)
            || self.wears_illusion(killer)
        {
            return;
        }
        let (Some(vpos), Some(vside), Some(&vkind)) = (
            self.pos(victim),
            self.team.get(victim).copied(),
            self.kind.get(victim),
        ) else {
            return;
        };
        if kside == vside || !kind_def(vkind).struck_by_area_spells || self.wears_illusion(victim) {
            return;
        }
        let lvl = self.level.get(killer).map_or(1, |l| l.0);
        let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
        let damage = slugger_body_damage(lvl, vkind == UnitKind::Hero, max_hp);
        let (dx, dy, facing) = unit_dir_milli(kpos, vpos, self.facing_of(killer));
        let geom = (
            self.ability_reach_units(killer, AbilityId::SLUGGER, rules::SLUGGER_WIDTH),
            self.ability_reach_units(killer, AbilityId::SLUGGER, rules::SLUGGER_VISION),
        );

        let mut struck = Vec::new();
        for other in self.area_targets(AreaQuery::enemies(
            kside,
            vpos,
            rules::units(rules::SLUGGER_INITIAL_RADIUS),
            Pierce::NoBkb,
        )) {
            if other != victim {
                struck.push(other);
                self.es_hit(killer, AbilityId::SLUGGER, other, damage);
            }
        }
        let wave = Fissure::slugger_wave(killer, vpos, (dx, dy), damage, geom, struck);
        self.spawn_ground_wave(facing, kside, wave);
    }

    pub fn apply_slugger_body_hit(&mut self, on: Entity, by: Entity, dmg: i32) {
        self.es_hit(by, AbilityId::SLUGGER, on, dmg);
    }

    /// Expires finished Fissures.
    #[inline(never)]
    pub fn tick_earthshaker(&mut self) {
        let now = self.tick;
        self.fissures.retain(|f| now < f.expires_at);
    }
}

fn fissure_push_goal(
    u_pos: Vec2,
    start: Vec2,
    end: Vec2,
    (dx, dy): (i32, i32),
    push_dist: Fixed,
) -> Vec2 {
    let abx = i128::from(end.x.raw) - i128::from(start.x.raw);
    let aby = i128::from(end.y.raw) - i128::from(start.y.raw);
    let len2 = abx * abx + aby * aby;
    let apx = i128::from(u_pos.x.raw) - i128::from(start.x.raw);
    let apy = i128::from(u_pos.y.raw) - i128::from(start.y.raw);
    let dot = apx * abx + apy * aby;
    if dot <= 0 && u_pos != start {
        return point_along(start, u_pos, push_dist);
    }
    if len2 > 0 && dot >= len2 && u_pos != end {
        return point_along(end, u_pos, push_dist);
    }
    let foot = closest_point_on_segment(u_pos, start, end);
    let (nx, ny, span) = if len2 > 0 {
        let cross = apx * aby - apy * abx;
        let (nx, ny) = if cross > 0 { (aby, -abx) } else { (-aby, abx) };
        (nx, ny, len2.isqrt().max(1))
    } else {
        let nx = -i128::from(dy);
        let ny = i128::from(dx);
        (nx, ny, (nx * nx + ny * ny).isqrt().max(1))
    };
    let dist = i128::from(push_dist.raw);
    let shift = |origin: Fixed, delta: i128| Fixed {
        raw: (i128::from(origin.raw) + delta * dist / span)
            .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32,
    };
    Vec2 {
        x: shift(foot.x, nx),
        y: shift(foot.y, ny),
    }
}
