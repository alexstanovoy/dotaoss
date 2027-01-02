use dotaoss_core::{
    Buff, ItemPotency, ModifierKind as Mk, kind_def, move_towards, per_tick, point_along,
    rules as r,
};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Inflictor, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::gyrocopter::{MAX_AFTERBURNER, MISSILE_VIS_RAD, dist_sq};
use dotaoss_sim::game::{
    AreaQuery, CallDownStrike, CastCx, CastResult, HomingMissile, Landed, Pierce, Stats, WENT_OFF,
    World,
};

#[dotaoss_derive::kit(GyrocopterKit)]
impl World {
    fn ghit(&mut self, src: Entity, ab: Ab, on: Entity, dmg: i32) {
        self.magic_hit(src, ab, on, dmg);
    }

    /// Casts Rocket Barrage (immediate, 3.0s duration, 10 rockets/s = 30 rockets on dt=3..=90).
    pub fn cast_rocket_barrage(&mut self, cast: CastCx) -> CastResult {
        let (src, lvl) = (cast.caster, cast.level);
        if !self.alive(src) {
            return None;
        }
        let damage = self
            .talented(src, r::ROCKET_BARRAGE_DAMAGE_VALUE, lvl)
            .trunc();
        let mk = Mk::RocketBarrage {
            level: lvl as u8,
            since: self.tick,
            damage,
        };
        let dur = Some(r::ROCKET_BARRAGE_DURATION_TICKS);
        self.gmod(src, mk, src, Ab::ROCKET_BARRAGE, dur);
        WENT_OFF
    }

    /// Ticks an active Rocket Barrage modifier every `0.1s` (`3` ticks) on `dt = 3, 6, ..., 90`.
    pub fn tick_rocket_barrage(&mut self, src: Entity, since: u32, dmg: i32) {
        let dt = self.tick.saturating_sub(since);
        if dt > 0
            && dt <= r::ROCKET_BARRAGE_DURATION_TICKS
            && beats(dt, period_of(r::ROCKET_BARRAGE_INTERVAL_TICKS))
            && self.alive(src)
            && !self.is_out_of_world(src)
            && let Some(pos) = self.pos(src)
        {
            self.fire_rocket(src, pos, r::ROCKET_BARRAGE_RADIUS, dmg, None);
        }
    }

    /// Fires one Rocket Barrage rocket, which hits at once; `pref` is `Some(target)` for Aghanim's
    /// Shard missile.
    fn fire_rocket(&mut self, src: Entity, at: Vec2, rad: i32, dmg: i32, pref: Option<Entity>) {
        let Some(side) = (dmg > 0).then(|| self.team.get(src).copied()).flatten() else {
            return;
        };
        let vis = self
            .area_targets(AreaQuery::enemies(side, at, r::units(rad), Pierce::NoBkb).seen_by(side));
        if vis.is_empty() {
            return;
        }
        let chosen = pref.filter(|p| vis.contains(p)).unwrap_or_else(|| {
            let mut choice = self.spell_choice(src, u16::from(pref.is_some()));
            vis[choice.below(vis.len() as u32) as usize]
        });
        self.ghit(src, Ab::ROCKET_BARRAGE, chosen, dmg);
    }

    /// Casts Homing Missile: spawns a destroyable tracking missile unit (`3` hero hits).
    pub fn cast_homing_missile(&mut self, cast: CastCx) -> CastResult {
        let (src, lvl, target) = (cast.caster, cast.level, cast.target);
        let ab = Ab::HOMING_MISSILE;
        let max_r = Some(r::HOMING_MISSILE_RANGE);
        let Some((on, false)) = self.resolve_ability_unit_target(src, ab, target, max_r, false)
        else {
            return None;
        };
        let (Some(from), Some(side)) = (self.pos(src), self.team.get(src).copied()) else {
            return None;
        };
        let dmg = self
            .talented(src, r::HOMING_MISSILE_DAMAGE_VALUE, lvl)
            .trunc();
        let stun = self
            .talented(src, r::HOMING_MISSILE_STUN_VALUE, lvl)
            .secs()
            .ticks();
        let shard = self.has_shard(src);
        let mut srad = 0;
        if shard {
            srad =
                self.ability_reach_units(src, Ab::HOMING_MISSILE, r::HOMING_MISSILE_SHARD_RADIUS);
        }
        let at = self.pos(on).map_or(from, |to| {
            point_along(from, to, r::units(r::HOMING_MISSILE_START))
        });
        let entity = self.spawn_body(&dotaoss_core::HOMING_MISSILE_UNIT, side, at);
        self.give_hull(entity, &dotaoss_core::HOMING_MISSILE_UNIT);
        if let Some(slot) = self.owner.get(src).copied() {
            self.owner.insert(entity, slot);
        }
        self.ensure_stats(entity);
        let mark = dotaoss_sim::game::StatBuff {
            effect: Ef::HOMING_MISSILE,
            buff: Buff::EMPTY,
            undispellable: true,
        };
        self.gmod(on, mark, src, ab, None);
        let stun_ticks = stun.min(u32::from(u16::MAX)) as u16;
        if self.gyrocopter.missiles.len() >= dotaoss_sim::game::MAX_HOMING_MISSILES {
            let evicted = self.gyrocopter.missiles.remove(0);
            self.clear_homing_marker(evicted.target, evicted.owner);
            if self.entities.contains(evicted.entity) {
                self.despawn(evicted.entity);
            }
        }
        let reflected = self.running_reflected_cast();
        let cast_level = (lvl + 1) as u8;
        self.gyrocopter.missiles.push(HomingMissile::new(
            entity, src, side, on, cast_level, reflected, dmg, stun_ticks, shard, srad, self.tick,
        ));
        self.tell_unit_spawned(entity, Some(src), Some(Inflictor::Ability(ab)));
        WENT_OFF
    }

    /// Casts Flak Cannon: grants `4/5/6/7` (+`3` L20R) split-attack charges for `12s` (undispellable).
    pub fn cast_flak_cannon(&mut self, cast: CastCx) -> CastResult {
        let (src, lvl) = (cast.caster, cast.level);
        if !self.alive(src) {
            return None;
        }
        let n = self
            .talented(src, r::FLAK_CANNON_MAX_ATTACKS_VALUE, lvl)
            .trunc();
        let mk = Mk::FlakCannon {
            attacks_left: n.clamp(1, 255) as u8,
        };
        self.gmod(
            src,
            mk,
            src,
            Ab::FLAK_CANNON,
            Some(r::FLAK_CANNON_DURATION_TICKS),
        );
        WENT_OFF
    }

    /// Consumes one Flak Cannon charge on a ranged attack and launches split projectiles.
    pub fn trigger_flak_cannon(&mut self, atk: Entity, pri: Entity, dmg: i32, _st: &Stats) {
        if self.wears_illusion(atk) {
            return;
        }
        let mut fired = false;
        if let Some(mods) = self.modifiers.get_mut(atk) {
            for h in mods.iter_mut() {
                if let Mk::FlakCannon { attacks_left: n } = &mut h.kind
                    && *n > 0
                {
                    *n -= 1;
                    fired = true;
                    break;
                }
            }
        }
        if fired {
            self.remove_modifiers_where(atk, dotaoss_sim::game::RemovalReason::Consumed, |h| {
                matches!(h.kind, Mk::FlakCannon { attacks_left: 0 })
            });
        }
        let (true, Some(at), Some(side)) = (fired, self.pos(atk), self.team.get(atk).copied())
        else {
            return;
        };
        let rad = self.ability_reach(atk, Ab::FLAK_CANNON, r::FLAK_CANNON_RADIUS);
        let mut targets =
            self.area_targets(AreaQuery::enemies(side, at, rad, Pierce::Bkb).seen_by(side));
        targets.retain(|&e| e != pri && !self.attack_immune(e));
        let spd = Fixed::from_int(r::FLAK_CANNON_PROJECTILE_SPEED);
        for extra in targets {
            self.perform_instant_attack(dotaoss_sim::game::systems::strike::InstantAttackSpec {
                damage_override: Some(dmg),
                projectile_speed: Some(spd),
                no_lifesteal: true,
                no_crit: true,
                item_potency: Some(ItemPotency::from_percent(
                    r::FLAK_CANNON_EFFECTIVENESS_PCT as u8,
                )),
                ..dotaoss_sim::game::systems::strike::InstantAttackSpec::with_procs(
                    atk,
                    extra,
                    dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::FLAK_CANNON),
                )
            });
        }
    }

    /// Casts Call Down: schedules `3` delayed aerial strikes (`2.0s`, `3.0s`, `4.0s`) spaced `500` apart.
    pub fn cast_call_down(&mut self, cast: CastCx) -> CastResult {
        let (src, lvl) = (cast.caster, cast.level.min(2));
        let (from, c, side) = self.point_aimed(cast)?;
        let radius = self.ability_reach_units(src, Ab::CALL_DOWN, r::CALL_DOWN_RADIUS);
        let damage = r::CALL_DOWN_DAMAGE[lvl.min(r::CALL_DOWN_DAMAGE.len() - 1)];
        for index in 0..r::CALL_DOWN_TOTAL_STRIKES {
            self.register_owned_record(CallDownStrike {
                owner: src,
                team: side,
                pos: dotaoss_core::call_down_strike_pos(
                    from,
                    c,
                    index,
                    r::CALL_DOWN_STRIKE_SEPARATION,
                ),
                radius,
                damage,
                wait_ticks: r::CALL_DOWN_FIRST_DELAY_TICKS
                    + u16::from(index) * r::CALL_DOWN_STRIKE_DELAY_TICKS,
            });
        }
        WENT_OFF
    }

    /// Advances all active Gyrocopter world state each tick.
    #[inline(never)]
    pub fn tick_gyrocopter(&mut self) {
        self.tick_homing_missiles();
        self.tick_call_downs();
        if !self.gyrocopter.afterburner.is_empty() {
            for owner in self.gyrocopter.tick_afterburner() {
                self.sync_afterburner(owner);
            }
        }
        self.tick_side_gunners();
    }

    fn retarget_homing_missile(&mut self, m: &mut HomingMissile, pos: Vec2) -> Option<Vec2> {
        self.clear_homing_marker(m.target, m.owner);
        let radius = r::units(r::HOMING_MISSILE_RANGE);
        let candidates = self
            .area_targets(AreaQuery::enemies(m.team, pos, radius, Pierce::NoBkb).seen_by(m.team));
        let next_target = candidates.into_iter().min_by_key(|&e| {
            let far = self.pos(e).map_or(i64::MAX, |p| dist_sq(p, pos));
            (!self.is_hero(e), far, e.index())
        })?;
        let next_pos = self.pos(next_target)?;
        m.target = next_target;
        let mark = dotaoss_sim::game::StatBuff {
            effect: Ef::HOMING_MISSILE,
            buff: Buff::EMPTY,
            undispellable: true,
        };
        self.gmod(next_target, mark, m.owner, Ab::HOMING_MISSILE, None);
        Some(next_pos)
    }

    fn tick_homing_missiles(&mut self) {
        let mut missiles = std::mem::take(&mut self.gyrocopter.missiles);
        let mut kept = Vec::with_capacity(missiles.len());
        let accel = r::HOMING_MISSILE_ACCELERATION * 1000 / r::TICKS_PER_SECOND as i32;
        for mut m in missiles.drain(..) {
            let alive_m = self.alive(m.entity);
            let pos = self.pos(m.entity);
            let (true, Some(pos)) = (alive_m, pos) else {
                self.clear_homing_marker(m.target, m.owner);
                continue;
            };
            let tpos = if self.alive(m.target) {
                self.pos(m.target)
            } else {
                self.retarget_homing_missile(&mut m, pos)
            };
            let Some(tpos) = tpos else {
                self.despawn(m.entity);
                continue;
            };
            if m.shard && m.shard_delay_ticks > 0 {
                m.shard_delay_ticks -= 1;
            } else if m.shard {
                let lvl = self.carried_level(m.owner, Ab::ROCKET_BARRAGE);
                let dt = self.tick.saturating_sub(m.since);
                if lvl > 0 && beats(dt, period_of(r::ROCKET_BARRAGE_INTERVAL_TICKS)) {
                    let dmg = self
                        .talented(
                            m.owner,
                            r::ROCKET_BARRAGE_DAMAGE_VALUE,
                            usize::from(lvl - 1),
                        )
                        .trunc();
                    self.fire_rocket(m.owner, pos, m.shard_radius, dmg, Some(m.target));
                }
            }
            if m.pre_flight_ticks > 0 {
                m.pre_flight_ticks -= 1;
                kept.push(m);
                continue;
            }
            m.speed_milli = m.speed_milli.saturating_add(accel);
            let next = move_towards(pos, tpos, per_tick(Fixed::from_int(m.speed_milli / 1000)));
            if let Some(tr) = self.transform.get_mut(m.entity) {
                tr.step_to(next);
                tr.facing = dotaoss_core::facing_towards(pos, tpos);
            }
            // Detonate on reaching the target's center (removing the unverified legacy 32u + hull
            // padding, which detonates 4 ticks too early and expires the 2.5s stun before t=6.1s in
            // live-verified `homing_missile_retargets_nearest_enemy_when_target_dies_mid_flight`).
            if next != tpos {
                kept.push(m);
                continue;
            }
            self.clear_homing_marker(m.target, m.owner);
            self.despawn(m.entity);
            self.add_fow_viewer(
                m.team,
                tpos,
                MISSILE_VIS_RAD,
                u32::from(r::HOMING_MISSILE_VISION_TICKS),
            );
            let ab = Ab::HOMING_MISSILE;
            let excluded = self
                .stats
                .get(m.target)
                .is_some_and(|s| s.invulnerable || s.out_of_world);
            let blocked = self.alive(m.target)
                && !excluded
                && self.check_ability_spell_shield(
                    m.owner,
                    m.target,
                    ab,
                    m.level,
                    m.team,
                    m.reflected,
                );
            if !blocked && !self.is_spell_blocked(m.target, false) {
                self.on_unit_spell_impact(m.owner, m.target, ab);
                self.ghit(m.owner, ab, m.target, m.damage);
                self.gmod(
                    m.target,
                    Mk::Stunned,
                    m.owner,
                    ab,
                    Some(u32::from(m.stun_ticks)),
                );
            }
        }
        kept.append(&mut self.gyrocopter.missiles);
        self.gyrocopter.missiles = kept;
    }

    #[inline(never)]
    pub fn clear_homing_marker(&mut self, target: Entity, owner: Entity) {
        self.remove_modifiers_where(target, dotaoss_sim::game::RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::HOMING_MISSILE && h.source == Some(owner)
        });
    }

    fn tick_call_downs(&mut self) {
        let slow = dotaoss_sim::game::StatBuff {
            effect: Ef::CALL_DOWN_SLOW,
            buff: dotaoss_core::heroes::gyrocopter::stats::call_down_slow_buff(
                &dotaoss_core::Laying::unbonused(0),
            ),
            undispellable: false,
        };
        self.advance_owned_records(|world, s: &mut CallDownStrike| {
            if s.wait_ticks > 1 {
                s.wait_ticks -= 1;
                return true;
            }
            let dur = Some(r::CALL_DOWN_SLOW_TICKS);
            for v in world.area_targets(AreaQuery::enemies(
                s.team,
                s.pos,
                r::units(s.radius),
                Pierce::NoBkb,
            )) {
                world.ghit(s.owner, Ab::CALL_DOWN, v, s.damage);
                world.gmod(v, slow, s.owner, Ab::CALL_DOWN, dur);
            }
            false
        });
    }

    /// Grants Afterburner stacks when Gyrocopter deals attack or ability damage to an enemy.
    #[inline(never)]
    pub fn on_damage_gyrocopter(&mut self, felt: &[Landed]) {
        let mut touched = Vec::new();
        for b in felt {
            let ok = b.amount > 0 && !b.removal && (b.attack || b.spell);
            let Some(src) = ok.then_some(b.source).flatten() else {
                continue;
            };
            // An illusion of his gains it as well (measured on build 7029).
            let carries = self.has_ability_or_innate(src, Ab::AFTERBURNER)
                || self.hero_innate(src) == Some(Ab::AFTERBURNER);
            if !carries
                || !self.alive(src)
                || self.team.get(src) == Some(&b.side)
                || !self.passive_active(src, Ab::AFTERBURNER)
            {
                continue;
            }
            let val = if self.is_hero(b.target) {
                r::AFTERBURNER_HERO_MS_VALUE
            } else {
                r::AFTERBURNER_CREEP_MS_VALUE
            };
            let half_ms = (self.talented(src, val, 0).0 / 500).clamp(1, i32::from(u16::MAX)) as u16;
            let lvl = self.level.get(src).map_or(1, |l| l.0);
            let dur = dotaoss_core::afterburner_duration_ticks(lvl);
            if self
                .gyrocopter
                .push_afterburner(src, half_ms, dur, MAX_AFTERBURNER)
                && !touched.contains(&src)
            {
                touched.push(src);
            }
        }
        for owner in touched {
            self.sync_afterburner(owner);
        }
    }

    fn sync_afterburner(&mut self, owner: Entity) {
        let (half_ms, stacks) = self.gyrocopter.afterburner_totals(owner);
        if half_ms == 0 || !self.alive(owner) {
            self.remove_modifiers_where(owner, dotaoss_sim::game::RemovalReason::Replaced, |h| {
                matches!(h.kind, Mk::Afterburner { .. })
            });
            return;
        }
        let mk = Mk::Afterburner { half_ms, stacks };
        self.gmod(owner, mk, owner, Ab::AFTERBURNER, None);
    }

    /// Ticks Scepter Side Gunner: attacks the furthest visible enemy within `700` every `1.3s`.
    fn tick_side_gunners(&mut self) {
        let gyros: Vec<_> = self
            .kit_carrying_heroes()
            .into_iter()
            .filter(|&u| {
                (self.carried_level(u, Ab::SIDE_GUNNER) > 0
                    || self.has_ability_slot(u, Ab::FLAK_CANNON))
                    && self.alive(u)
                    && self.has_scepter(u)
            })
            .collect();
        self.gyrocopter
            .side_gunners
            .retain(|c| gyros.contains(&c.owner));
        for owner in gyros {
            let Some(idx) = self.gyrocopter.side_gunner_ready(owner) else {
                continue;
            };
            let Some(at) = self.pos(owner) else { continue };
            let Some(side) = self.team.get(owner).copied() else {
                continue;
            };
            let Some(st) = self.stats.get(owner).copied() else {
                continue;
            };
            if !self.passive_active(owner, Ab::SIDE_GUNNER) || st.hides || st.invulnerable {
                continue;
            }
            let reach = r::units(r::SIDE_GUNNER_RANGE);
            let target = self
                .entities
                .iter()
                .filter(|&e| {
                    self.alive(e)
                        && self.team.get(e).is_some_and(|&t| t != side)
                        && self.shows(side, e)
                        && !self.attack_immune(e)
                        && !self.stats.get(e).is_some_and(|s| s.invulnerable || s.hides)
                        && self.kind.get(e).is_some_and(|&k| {
                            kind_def(k).struck_by_area_spells || kind_def(k).structure
                        })
                        && self.pos(e).is_some_and(|p| p.within(at, reach))
                })
                .max_by_key(|&e| self.pos(e).map_or(0, |p| dist_sq(p, at)));
            if let Some(victim) = target {
                self.gyrocopter.side_gunners[idx].cooldown_ticks = r::SIDE_GUNNER_INTERVAL_TICKS;
                let spd = st.projectile_speed.unwrap_or(Fixed::from_int(3000));
                let pot = ItemPotency::from_percent(r::SIDE_GUNNER_EFFECTIVENESS_PCT as u8);
                self.perform_instant_attack(
                    dotaoss_sim::game::systems::strike::InstantAttackSpec {
                        roll_damage: true,
                        item_potency: Some(pot),
                        projectile_speed: Some(spd),
                        ..dotaoss_sim::game::systems::strike::InstantAttackSpec::with_procs(
                            owner,
                            victim,
                            dotaoss_core::Credit::Attack,
                        )
                    },
                );
            }
        }
    }
}
