//! Earthshaker's abilities: Fissure, Enchant Totem, Aftershock, Echo Slam, and innate Slugger.

use bota_core::{
    Buff, Control, ModifierKind, facing_towards, kind_def, rules, segment_distance_squared,
    slugger_body_damage,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Inflictor, Target, Team, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    AreaQuery, Fissure, Hit, MAX_ACTIVE_FISSURES, Pierce, Radius, TrackingPayload,
    TrackingProjectile, World,
};

use super::ground_wave::{offset_by_milli, unit_dir_milli};

const FISSURE_START_OFFSET: i32 = 64;
const MAX_ECHO_PROJECTILES: usize = 256;

impl World {
    fn es_caster(&self, caster: Entity) -> Option<(Vec2, Team)> {
        self.alive(caster)
            .then(|| self.pos(caster).zip(self.team.get(caster).copied()))
            .flatten()
    }

    fn es_hit(&mut self, by: Entity, id: AbilityId, on: Entity, dmg: i32, amp: i32) {
        self.hits.push_back(Hit::spell(
            Some(by),
            Some(Inflictor::Ability(id)),
            on,
            dmg,
            DamageKind::Magical,
            amp,
        ));
    }

    fn es_stun(&mut self, by: Entity, id: AbilityId, eff: EffectId, on: Entity, ticks: u32) {
        let kind = ModifierKind::Control {
            control: Control::Stun,
            effect: eff,
        };
        self.apply_ability_mod(on, kind, Some(by), id, Some(ticks));
    }

    fn es_dir(&self, caster: Entity, from: Vec2, to: Vec2) -> (i32, i32, bota_proto::Angle) {
        let fb = self
            .transform
            .get(caster)
            .map_or_else(Default::default, |t| t.facing);
        unit_dir_milli(from, to, fb)
    }

    /// Casts Fissure: spawns an impassable wall, triggers Aftershock, pushes blocking units aside,
    /// and damages + stuns enemies along the line.
    pub(crate) fn cast_fissure(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        assert!(level <= rules::FISSURE_DURATION_TICKS.len());
        let (Target::Pos(spot), Some((origin, side))) = (target, self.es_caster(caster)) else {
            return false;
        };
        let (dx, dy, _) = self.es_dir(caster, origin, spot);
        let base_range = self
            .talented(caster, rules::FISSURE_RANGE_VALUE, level)
            .trunc();
        let range = self.reach_of(caster, base_range);
        let start = bota_core::clamp_to_map(offset_by_milli(origin, dx, dy, FISSURE_START_OFFSET));
        let end = bota_core::clamp_to_map(offset_by_milli(origin, dx, dy, range));
        let shard = self.has_shard(caster);
        let wall = Fissure {
            caster,
            team: side,
            start,
            end,
            wall_radius: rules::FISSURE_WALL_RADIUS,
            expires_at: self.tick.saturating_add(bota_core::ability_rank_value(
                &rules::FISSURE_DURATION_TICKS,
                level,
            )),
            shard,
        };
        if self.fissures.len() >= MAX_ACTIVE_FISSURES {
            self.fissures.remove(0);
        }
        self.fissures.push(wall);
        if shard {
            self.grant_fissure_shard_pathing(caster);
        }

        // Replay-verified 7.42 order: Aftershock fires on the same tick right before Fissure.
        self.trigger_aftershock(caster);

        let dmg = self
            .talented(caster, rules::FISSURE_DAMAGE_VALUE, level)
            .trunc();
        let stun = bota_core::ability_rank_value(&rules::FISSURE_STUN_TICKS, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let hit_r = rules::units(rules::FISSURE_RADIUS);

        let entities = self.take_entity_snapshot();
        for unit in entities.iter().copied() {
            if unit == caster
                || !self.alive(unit)
                || !self
                    .kind
                    .get(unit)
                    .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                || self.stats.get(unit).is_some_and(|s| s.invulnerable)
            {
                continue;
            }
            let Some(u_pos) = self.pos(unit) else {
                continue;
            };
            let r = self.hull.get(unit).map_or(24, |h| h.collision.to_int());
            if let Some((pref, opp)) = wall.push_candidates(u_pos, (dx, dy), r)
                && let Some(pushed) = self.safe_fissure_push(unit, u_pos, pref, opp, r)
            {
                if let Some(t) = self.transform.get_mut(unit) {
                    t.pos = pushed;
                }
                self.forget_walk(unit);
            }
            let hull = self
                .hull
                .get(unit)
                .map_or(bota_proto::Fixed::ZERO, |h| h.bound);
            if segment_distance_squared(u_pos, start, end) <= (hit_r + hull).squared_raw()
                && self.team.get(unit).is_some_and(|&t| t != side)
                && !self.is_spell_blocked(unit, false)
            {
                self.es_hit(caster, AbilityId::FISSURE, unit, dmg, amp);
                self.es_stun(
                    caster,
                    AbilityId::FISSURE,
                    EffectId::FISSURE_STUN,
                    unit,
                    stun,
                );
            }
        }
        self.recycle_entity_snapshot(entities);
        true
    }

    /// Casts Enchant Totem: empowers next melee attack with bonus base damage, +100 range,
    /// True Strike, and (with Scepter) 50% Cleave plus optional 950-range leap.
    pub(crate) fn cast_enchant_totem(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((origin, side)) = self.es_caster(caster) else {
            return false;
        };
        let scepter = self.has_scepter(caster);
        let damage_pct = self
            .talented(caster, rules::ENCHANT_TOTEM_DAMAGE_PCT_VALUE, level)
            .trunc();
        let cleave_pct = if scepter {
            rules::ENCHANT_TOTEM_SCEPTER_CLEAVE_PCT as u8
        } else {
            0
        };
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::EnchantTotem {
                damage_pct,
                cleave_pct,
            },
            Some(caster),
            AbilityId::ENCHANT_TOTEM,
            Some(rules::ENCHANT_TOTEM_DURATION_TICKS),
        );

        if let Target::Pos(spot) = target
            && scepter
            && spot != origin
        {
            let max_d = self.reach_of(caster, rules::ENCHANT_TOTEM_SCEPTER_DISTANCE);
            let aim = if origin.within(spot, rules::units(max_d)) {
                bota_core::clamp_to_map(spot)
            } else {
                let (dx, dy, _) = self.es_dir(caster, origin, spot);
                bota_core::clamp_to_map(offset_by_milli(origin, dx, dy, max_d))
            };
            if let Some(t) = self.transform.get_mut(caster) {
                t.facing = facing_towards(origin, aim);
            }
            let leap = Fissure::totem_leap(caster, side, origin, aim, self.tick, (level + 1) as u8);
            let _ = self.start_forced_motion(caster, leap);
        } else {
            self.trigger_aftershock(caster);
        }
        true
    }

    /// Called when Aghanim's Scepter Enchant Totem leap lands: triggers Aftershock.
    pub(crate) fn land_enchant_totem(&mut self, caster: Entity) {
        if self.alive(caster) {
            self.trigger_aftershock(caster);
        }
    }

    /// Passive Aftershock: Magical damage and stun in widened `350` radius; with Shard,
    /// also triggers along Earthshaker's active Fissures for `50%` stun duration.
    pub(crate) fn trigger_aftershock(&mut self, caster: Entity) {
        let lvl = self.carried_level(caster, AbilityId::AFTERSHOCK);
        if lvl == 0 || self.broken(caster) || self.wears_illusion(caster) {
            return;
        }
        let Some((at, side)) = self.es_caster(caster) else {
            return;
        };
        let idx = usize::from(lvl - 1);
        let radius = self.widened_of(caster, rules::AFTERSHOCK_RANGE);
        let dmg = self
            .talented(caster, rules::AFTERSHOCK_DAMAGE_VALUE, idx)
            .trunc();
        let stun = bota_core::ability_rank_value(&rules::AFTERSHOCK_STUN_TICKS, idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let direct = self.area_targets(AreaQuery::enemies(side, at, radius, Pierce::NoBkb));
        for v in direct.iter().copied() {
            self.es_hit(caster, AbilityId::AFTERSHOCK, v, dmg, amp);
            self.es_stun(
                caster,
                AbilityId::AFTERSHOCK,
                EffectId::AFTERSHOCK_STUN,
                v,
                stun,
            );
        }
        if !self.has_shard(caster) {
            return;
        }
        let own: Vec<(Vec2, Vec2)> = self
            .fissures
            .iter()
            .filter(|f| f.caster == caster)
            .map(|f| (f.start, f.end))
            .collect();
        if own.is_empty() {
            return;
        }
        let shard_stun = (stun * rules::FISSURE_SHARD_AFTERSHOCK_STUN_PCT as u32 / 100).max(1);
        let entities = self.take_entity_snapshot();
        for v in entities.iter().copied() {
            if direct.contains(&v)
                || !self.alive(v)
                || self.team.get(v).is_none_or(|&t| t == side)
                || !self
                    .kind
                    .get(v)
                    .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                || self.is_spell_blocked(v, false)
            {
                continue;
            }
            let hull = self
                .hull
                .get(v)
                .map_or(bota_proto::Fixed::ZERO, |h| h.bound);
            let r2 = (radius + hull).squared_raw();
            if let Some(vp) = self.pos(v)
                && own
                    .iter()
                    .any(|&(s, e)| segment_distance_squared(vp, s, e) <= r2)
            {
                self.es_hit(caster, AbilityId::AFTERSHOCK, v, dmg, amp);
                self.es_stun(
                    caster,
                    AbilityId::AFTERSHOCK,
                    EffectId::AFTERSHOCK_STUN,
                    v,
                    shard_stun,
                );
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Casts Echo Slam: triggers Aftershock, deals initial Magical damage, and spawns echo
    /// `TrackingProjectile`s (2 per enemy hero, 1 per non-hero enemy).
    pub(crate) fn cast_echo_slam(&mut self, caster: Entity, level: usize) -> bool {
        assert!(level < rules::ECHO_SLAM_INITIAL_DAMAGE.len());
        let Some((at, side)) = self.es_caster(caster) else {
            return false;
        };
        self.trigger_aftershock(caster);

        let initial = rules::ECHO_SLAM_INITIAL_DAMAGE[level];
        let echo_dmg = self
            .talented(caster, rules::ECHO_SLAM_ECHO_DAMAGE_VALUE, level)
            .int();
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        for victim in self.enemy_area_targets(
            caster,
            at,
            Radius::aoe(rules::ECHO_SLAM_DAMAGE_RANGE),
            false,
        ) {
            self.es_hit(caster, AbilityId::ECHO_SLAM, victim, initial, amp);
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
            let echoes = if self.kind.get(emitter) == Some(&UnitKind::Hero) {
                2
            } else {
                1
            };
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
                        return true;
                    }
                    let proj = Fissure::echo_projectile(caster, target, tpos, echo_dmg, amp);
                    self.spawn_tracking_projectile(epos, side, proj);
                    spawned += 1;
                }
            }
        }
        true
    }

    /// Resolves an Echo Slam tracking projectile impact on its target.
    pub(crate) fn echo_slam_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::EchoSlam {
            damage,
            damage_amp_bp,
        } = proj.payload
        else {
            return;
        };
        if !self.alive(proj.target) || self.is_spell_blocked(proj.target, false) {
            return;
        }
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(AbilityId::ECHO_SLAM),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        self.es_hit(
            proj.owner,
            AbilityId::ECHO_SLAM,
            proj.target,
            damage,
            damage_amp_bp,
        );
    }

    /// Innate Slugger: launches slain enemy unit's body away from Earthshaker as a linear
    /// `GroundWave` dealing `(27+3*lvl)` / `(135+15*lvl)` + `7%` slain max HP Magical damage.
    pub(crate) fn on_kill_slugger(&mut self, killer: Entity, victim: Entity) {
        let has_slugger = self
            .modifiers
            .get(killer)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == EffectId::SLUGGER));
        let Some((kpos, kside)) = self.es_caster(killer) else {
            return;
        };
        if !has_slugger || self.broken(killer) || self.wears_illusion(killer) {
            return;
        }
        let (Some(vpos), Some(vside), Some(&vkind)) = (
            self.pos(victim),
            self.team.get(victim).copied(),
            self.kind.get(victim),
        ) else {
            return;
        };
        if kside == vside || !kind_def(vkind).struck_by_area_spells {
            return;
        }
        let lvl = self.level.get(killer).map_or(1, |l| l.0);
        let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
        let damage = slugger_body_damage(lvl, vkind == UnitKind::Hero, max_hp);
        let amp = self.outgoing_spell_amp_bp(Some(killer), DamageKind::Magical);
        let (dx, dy, facing) = self.es_dir(killer, kpos, vpos);
        let geom = (
            self.widened_units_of(killer, rules::SLUGGER_WIDTH),
            self.widened_units_of(killer, rules::SLUGGER_VISION),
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
                self.es_hit(killer, AbilityId::SLUGGER, other, damage, amp);
            }
        }
        let wave = Fissure::slugger_wave(killer, vpos, (dx, dy), damage, amp, geom, struck);
        self.spawn_ground_wave(facing, kside, wave);
    }

    pub(crate) fn apply_slugger_body_hit(&mut self, on: Entity, by: Entity, dmg: i32, amp: i32) {
        self.es_hit(by, AbilityId::SLUGGER, on, dmg, amp);
    }

    /// Expires finished Fissures and refreshes Shard free-pathing linger near own Shard Fissure.
    pub(crate) fn tick_earthshaker(&mut self) {
        let now = self.tick;
        self.fissures.retain(|f| now < f.expires_at);
        let r2 = rules::units(rules::FISSURE_RADIUS).squared_raw();
        let refresh: Vec<Entity> = self
            .fissures
            .iter()
            .filter(|f| f.shard && self.alive(f.caster))
            .filter(|f| {
                self.pos(f.caster)
                    .is_some_and(|at| segment_distance_squared(at, f.start, f.end) <= r2)
            })
            .map(|f| f.caster)
            .collect();
        for caster in refresh {
            self.grant_fissure_shard_pathing(caster);
        }
    }

    fn grant_fissure_shard_pathing(&mut self, caster: Entity) {
        let kind = ModifierKind::StatBuff {
            effect: EffectId::FISSURE_SHARD_PATHING,
            buff: Buff::EMPTY,
            undispellable: true,
        };
        self.apply_ability_mod(
            caster,
            kind,
            Some(caster),
            AbilityId::FISSURE,
            Some(rules::FISSURE_SHARD_LINGER_TICKS),
        );
    }

    fn safe_fissure_push(
        &self,
        unit: Entity,
        from: Vec2,
        pref: Vec2,
        opp: Vec2,
        radius: i32,
    ) -> Option<Vec2> {
        let max_push = rules::units(rules::FISSURE_MAX_PUSH);
        let r = bota_proto::Fixed::from_int(radius);
        let ok = |at: Vec2| {
            self.landing_clear(unit, at) && self.walking_obstacles(unit, &[]).fissure_fits(at, r)
        };
        if ok(pref) {
            return Some(pref);
        }
        if ok(opp) {
            return Some(opp);
        }
        for aim in [pref, opp] {
            let res = self.resolve_landing_for(unit, aim);
            if res.cleared && res.at.within(from, max_push) {
                return Some(res.at);
            }
        }
        None
    }

    pub(crate) fn has_fissure_free_pathing(&self, entity: Entity) -> bool {
        self.has_shard(entity)
            || self.modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::FISSURE_SHARD_PATHING)
            })
    }
}
