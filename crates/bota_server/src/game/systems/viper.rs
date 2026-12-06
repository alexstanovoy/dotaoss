//! Viper's abilities: Poison Attack, Nethertoxin, Corrosive Skin,
//! Viper Strike, Scepter Nose Dive, and innate Predator.

use bota_core::{
    ModifierKind as Mk, Talent, clamp_to_map, facing_towards, kind_def, move_towards, per_tick,
    predator_damage, rules as r,
};
use bota_proto::{AbilityId, DamageKind, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::Entity;
use crate::game::{
    AreaQuery, HitEffect, Landed, Modifier, NethertoxinPool, NethertoxinShot, NoseDiveFlight,
    Pierce, TrackingPayload, TrackingProjectile, ViperState, World,
};

impl World {
    fn is_enemy(&self, a: Entity, b: Entity) -> bool {
        self.team
            .get(a)
            .is_some_and(|x| self.team.get(b) != Some(x))
    }

    fn valid_orb(&self, on: Entity, shard: bool) -> bool {
        self.kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells || (shard && kind_def(k).structure))
    }

    fn pos_team(&self, e: Entity) -> Option<(Vec2, Team)> {
        Some((self.pos(e)?, self.team.get(e).copied()?))
    }

    fn put_viper_mod(&mut self, on: Entity, kind: Mk, by: Entity, ab: AbilityId, dur: Option<u32>) {
        self.apply_ability_stat_mod(on, kind, Some(by), ab, dur);
    }

    fn clamp_cast(&self, caster: Entity, from: Vec2, pos: Vec2, range: i32) -> Vec2 {
        let max_r = r::units(self.reach_of(caster, range));
        clamp_to_map(if from.within(pos, max_r) {
            pos
        } else {
            move_towards(from, pos, max_r)
        })
    }

    /// Manual cast of Poison Attack (`Q`): orb-empowered attack at `+25` bonus range.
    pub(crate) fn cast_poison_attack(&mut self, c: Entity, lvl: usize, tgt: Target) -> bool {
        let Target::Unit(id) = tgt else { return false };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let shard = self.has_shard(c);
        let reach = self.stats.get(c).map_or(Fixed::ZERO, |s| s.attack_range)
            + r::units(r::POISON_ATTACK_BONUS_RANGE + r::CAST_RANGE_MOTION_BUFFER);
        let ok = self.attack_ready(c)
            && self.alive(c)
            && !self.disarmed(c)
            && self.is_enemy(c, on)
            && self.can_see_of(c, on)
            && self.valid_orb(on, shard)
            && self.within_reach(c, on, reach);
        if ok {
            let fx = HitEffect::PoisonAttack {
                level: lvl as u8,
                shard,
            };
            self.set_orb_attack_cooldown(c);
            self.launch_orb_attack(c, on, fx);
        }
        ok
    }

    /// Consumes autocast Poison Attack mana on a normal swing if enabled, ready, and legal.
    pub(crate) fn maybe_consume_poison_attack(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = AbilityId::POISON_ATTACK;
        let lvl = self.carried_level(by, ab);
        let shard = self.has_shard(by);
        let ok = lvl > 0
            && !self.wears_illusion(by)
            && !self.silenced(by)
            && self.is_enemy(by, on)
            && self.ability_auto_cast(by, ab)
            && self.valid_orb(on, shard);
        if !ok || !self.pay_attack_modifier_cost(by, ab, lvl) {
            return HitEffect::None;
        }
        HitEffect::PoisonAttack {
            level: lvl - 1,
            shard,
        }
    }

    /// Hooks into `land_strikes`: applies Poison Attack orb stacks and Predator innate damage.
    pub(crate) fn on_attack_landed_viper(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::PoisonAttack { level, shard } = fx {
            self.apply_poison_attack(by, on, usize::from(level), shard);
        }
        let is_illu = self.wears_illusion(by);
        let has_pred = self.has_ability_or_innate(by, AbilityId::PREDATOR)
            || (is_illu && self.hero_innate(by) == Some(AbilityId::PREDATOR));
        let pred = has_pred
            && !self.broken(by)
            && !self.is_spell_blocked(on, true)
            && self.is_hero_or_creep_hero(on);
        if !pred {
            return;
        }
        let Some(hp) = self.health.get(on).map(|h| h.hp) else {
            return;
        };
        let Some(max_hp) = self.stats.get(on).map(|s| s.max_hp) else {
            return;
        };
        let bonus = if self.has_talent(by, Talent::PredatorDamage) {
            self.talented(by, r::PREDATOR_DAMAGE_VALUE, 0).0 - r::PREDATOR_BASE_DAMAGE_MILLI
        } else {
            0
        };
        let mut dmg = predator_damage(self.level.get(by).map_or(1, |l| l.0), bonus, hp, max_hp);
        if let Some(illu) = self.illusion.get(by) {
            dmg = (i64::from(dmg) * i64::from(illu.dealt_bp) / i64::from(r::NOMINAL_BP)) as i32;
        }
        if dmg > 0 {
            let amp = self.outgoing_damage_amp_bp(Some(by), DamageKind::Physical);
            self.push_spell_hit(
                Some(by),
                AbilityId::PREDATOR,
                on,
                dmg,
                DamageKind::Physical,
                amp,
            );
        }
    }

    fn apply_poison_attack(&mut self, c: Entity, on: Entity, lvl: usize, shard: bool) {
        let bldg = self.structure(on);
        if !self.alive(on) || (bldg && !shard) || (!bldg && self.is_spell_blocked(on, false)) {
            return;
        }
        let t = |v| self.talented(c, v, lvl);
        let (prev, since) =
            ViperState::poison_state(self.modifiers.get(on)).unwrap_or((0, self.tick));
        let cap = t(r::POISON_ATTACK_MAX_STACKS_VALUE).trunc().max(1) as u8;
        let kind = Mk::ViperPoisonAttack {
            stacks: prev.saturating_add(1).min(cap),
            dps_milli: t(r::POISON_ATTACK_DAMAGE_VALUE).0,
            slow_milli: t(r::POISON_ATTACK_SLOW_VALUE).0,
            magic_resist_pct: bota_core::ability_rank_value(&r::POISON_ATTACK_MAGIC_RESIST, lvl)
                as u8,
            armor_shred: t(r::POISON_ATTACK_SHARD_ARMOR_VALUE).trunc() as u8,
            building_dmg_pct: t(r::POISON_ATTACK_SHARD_BUILDING_PCT_VALUE).trunc() as u8,
            since,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), DamageKind::Magical),
        };
        let dur = Some(r::POISON_ATTACK_DURATION_TICKS);
        self.put_viper_mod(on, kind, c, AbilityId::POISON_ATTACK, dur);
    }

    /// Casts Nethertoxin (`W`): launches a projectile to `target` that creates a toxin pool.
    pub(crate) fn cast_nethertoxin(&mut self, c: Entity, lvl: usize, tgt: Target) -> bool {
        let Target::Pos(pos) = tgt else { return false };
        let Some((from, side)) = self.pos_team(c) else {
            return false;
        };
        let aim = self.clamp_cast(c, from, pos, r::NETHERTOXIN_RANGE);
        let pool = self.build_nethertoxin_pool(c, side, aim, lvl);
        let facing = if aim == from {
            self.facing_of(c)
        } else {
            facing_towards(from, aim)
        };
        let body = Some(self.launch_linear_flight(
            c,
            AbilityId::NETHERTOXIN,
            from,
            facing,
            side,
            Fixed::from_int(r::NETHERTOXIN_PROJECTILE_SPEED),
        ));
        if let Some(oldest) =
            self.owned_effects
                .records
                .nethertoxin_shots
                .register(NethertoxinShot {
                    pos: from,
                    pool,
                    body,
                })
        {
            self.end_nethertoxin_flight(&oldest, bota_proto::FlightEnd::Expired);
        }
        true
    }

    pub(in crate::game) fn end_nethertoxin_flight(
        &mut self,
        shot: &NethertoxinShot,
        reason: bota_proto::FlightEnd,
    ) {
        if let Some(body) = shot.body {
            self.finish_linear_flight(body, shot.pos, None, reason);
        }
    }

    fn build_nethertoxin_pool(
        &self,
        c: Entity,
        team: Team,
        pos: Vec2,
        lvl: usize,
    ) -> NethertoxinPool {
        let t = |v| self.talented(c, v, lvl);
        NethertoxinPool {
            owner: c,
            team,
            pos,
            radius: self.widened_units_of(c, r::NETHERTOXIN_RADIUS),
            expand_step: t(r::NETHERTOXIN_RADIUS_INCREASE_VALUE).trunc(),
            expand_interval: t(r::NETHERTOXIN_EXPAND_INTERVAL_VALUE).secs().ticks() as u16,
            expand_elapsed: 0,
            ticks_left: bota_core::ability_rank_value(&r::NETHERTOXIN_DURATION_TICKS, lvl) as u16,
            min_dps: t(r::NETHERTOXIN_MIN_DAMAGE_VALUE).trunc(),
            max_dps: t(r::NETHERTOXIN_MAX_DAMAGE_VALUE).trunc(),
            attack_slow: bota_core::ability_rank_value(&r::NETHERTOXIN_ATTACK_SLOW, lvl) as u8,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), DamageKind::Magical),
        }
    }

    /// Casts Viper Strike (`R`): launches a tracking projectile piercing debuff immunity.
    pub(crate) fn cast_viper_strike(&mut self, c: Entity, lvl: usize, tgt: Target) -> bool {
        let ab = AbilityId::VIPER_STRIKE;
        let rng = Some(r::VIPER_STRIKE_RANGE);
        let Some((on, false)) = self.resolve_ability_unit_target(c, ab, tgt, rng, true) else {
            return false;
        };
        let (Some((from, side)), Some(last_pos)) = (self.pos_team(c), self.pos(on)) else {
            return false;
        };
        let idx = lvl.min(r::VIPER_STRIKE_MOVE_SLOW_PCT.len() - 1);
        let t = |v| self.talented(c, v, idx);
        let payload = TrackingPayload::ViperStrike {
            dps: t(r::VIPER_STRIKE_DAMAGE_VALUE).int(),
            move_slow_pct: r::VIPER_STRIKE_MOVE_SLOW_PCT[idx] as u8,
            attack_slow: r::VIPER_STRIKE_ATTACK_SLOW[idx] as u16,
            duration_ticks: t(r::VIPER_STRIKE_DURATION_VALUE).secs().ticks(),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), DamageKind::Magical),
            source_team: side,
        };
        let proj = TrackingProjectile {
            owner: c,
            target: on,
            last_pos,
            speed: r::VIPER_STRIKE_PROJECTILE_SPEED,
            disjointable: true,
            payload,
        };
        self.spawn_tracking_projectile(from, side, proj);
        true
    }

    /// Resolves a Viper Strike projectile landing on its target.
    pub(crate) fn viper_strike_impact(&mut self, missile: Entity, p: TrackingProjectile) {
        let TrackingPayload::ViperStrike {
            dps,
            move_slow_pct,
            attack_slow,
            duration_ticks,
            damage_amp_bp,
            source_team,
        } = p.payload
        else {
            return;
        };
        let ab = AbilityId::VIPER_STRIKE;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            p.owner,
            p.target,
            p.last_pos,
        );
        if !self.alive(p.target)
            || self.is_spell_blocked(p.target, true)
            || self.resolve_projectile_spell_shield(
                missile,
                p.owner,
                p.target,
                ab,
                source_team,
                false,
            )
        {
            return;
        }
        let kind = Mk::ViperStrike {
            dps,
            move_slow_pct,
            attack_slow,
            since: self.tick,
            damage_amp_bp,
        };
        self.put_viper_mod(p.target, kind, p.owner, ab, Some(duration_ticks));
        // TickSchedule::ImmediateNoFinal: immediate beat at t=0, followed by beats at 1..N-1s.
        if dps > 0 {
            self.push_spell_hit(
                Some(p.owner),
                ab,
                p.target,
                dps,
                DamageKind::Magical,
                damage_amp_bp,
            );
        }
    }

    /// Casts Scepter Nose Dive (`D`): dives to point, releasing Nethertoxin & Corrosive Skin.
    pub(crate) fn cast_nose_dive(&mut self, c: Entity, tgt: Target) -> bool {
        let Target::Pos(pos) = tgt else { return false };
        if !self.alive(c) || self.rooted(c) || !self.has_scepter(c) {
            return false;
        }
        let Some((from, team)) = self.pos_team(c) else {
            return false;
        };
        let target = self.clamp_cast(c, from, pos, r::NOSE_DIVE_RANGE);
        let radius = self.widened_units_of(c, r::NOSE_DIVE_CORROSIVE_RADIUS);
        self.viper.dives.retain(|d| d.owner != c);
        self.viper.dives.push(NoseDiveFlight {
            owner: c,
            team,
            target,
            radius,
        });
        self.apply_ability_mod(c, Mk::ViperNoseDive, Some(c), AbilityId::NOSE_DIVE, None);
        true
    }

    /// Hooks into `step_damage`: retaliates with Corrosive Skin against enemies damaging Viper.
    pub(crate) fn on_damage_corrosive_skin(&mut self, felt: &[Landed]) {
        let ab = AbilityId::CORROSIVE_SKIN;
        for blow in felt.iter().filter(|b| !b.removal && b.amount > 0) {
            let v = blow.target;
            let Some(by) = blow.source.filter(|&a| a != v && self.alive(a)) else {
                continue;
            };
            let lvl = self.carried_level(v, ab);
            let unit_ok = self
                .kind
                .get(by)
                .is_some_and(|&k| kind_def(k).struck_by_area_spells);
            let ok = lvl > 0
                && blow.inflictor != Some(Inflictor::Ability(ab))
                && self.is_enemy(v, by)
                && !self.wears_illusion(v)
                && !self.broken(v)
                && unit_ok;
            let max_r = self.widened_of(v, r::CORROSIVE_SKIN_MAX_RANGE);
            if ok
                && let (Some(vp), Some(ap)) = (self.pos(v), self.pos(by))
                && vp.within(ap, max_r)
            {
                let dur = r::CORROSIVE_SKIN_DURATION_TICKS;
                self.apply_corrosive_skin(v, by, usize::from(lvl - 1), dur);
            }
        }
    }

    fn apply_corrosive_skin(&mut self, viper: Entity, on: Entity, lvl: usize, dur: u32) {
        if !self.alive(on) || self.is_spell_blocked(on, false) {
            return;
        }
        let t = |v| self.talented(viper, v, lvl);
        let boost = if self.has_scepter(viper) {
            let max_p = t(r::CORROSIVE_SKIN_NETHERTOXIN_BONUS_VALUE).trunc();
            let ramp = t(r::CORROSIVE_SKIN_NETHERTOXIN_RAMP_VALUE).secs().ticks();
            self.viper.boost_pct(viper, max_p, ramp)
        } else {
            0
        };
        let dps = t(r::CORROSIVE_SKIN_DAMAGE_VALUE).trunc() * (100 + boost) / 100;
        let mut slow = bota_core::ability_rank_value(&r::CORROSIVE_SKIN_ATTACK_SLOW, lvl);
        let sr = t(r::CORROSIVE_SKIN_SCEPTER_RADIUS_VALUE).trunc();
        if sr > 0
            && let (Some(vp), Some(ap)) = (self.pos(viper), self.pos(on))
            && vp.within(ap, self.widened_of(viper, sr))
        {
            slow *= t(r::CORROSIVE_SKIN_SCEPTER_MULT_VALUE).trunc().max(1);
        }
        let since = ViperState::corrosive_since(self.modifiers.get(on)).unwrap_or(self.tick);
        let kind = Mk::CorrosiveSkinSlow {
            dps,
            attack_slow: slow.min(i32::from(i16::MAX)) as i16,
            since,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(viper), DamageKind::Magical),
        };
        self.put_viper_mod(on, kind, viper, AbilityId::CORROSIVE_SKIN, Some(dur));
    }

    /// Periodic 1.0s DoT tick for Poison Attack, Corrosive Skin, and Viper Strike.
    pub(crate) fn tick_viper_dot(&mut self, entity: Entity, m: Modifier) {
        if !self.alive(entity) {
            return;
        }
        let Some((ab, since, dmg, amp, pierces)) =
            ViperState::dot_beat(m.kind, self.structure(entity))
        else {
            return;
        };
        let elapsed = self.tick.saturating_sub(since);
        let due = elapsed > 0 && elapsed.is_multiple_of(r::TICKS_PER_SECOND) && dmg > 0;
        if due && !self.is_spell_blocked(entity, pierces) {
            if ab == AbilityId::CORROSIVE_SKIN {
                self.hits.push_back(
                    crate::game::Hit::spell(
                        m.source,
                        Some(Inflictor::Ability(ab)),
                        entity,
                        dmg,
                        DamageKind::Magical,
                        amp,
                    )
                    .with_flags(bota_core::DamageFlags::REFLECTION),
                );
            } else {
                self.push_spell_hit(m.source, ab, entity, dmg, DamageKind::Magical, amp);
            }
        }
    }

    /// Advances Viper's Nethertoxin shots, ground pools, Scepter ramp, and Nose Dive flights.
    pub(crate) fn tick_viper(&mut self) {
        let step = per_tick(r::units(r::NETHERTOXIN_PROJECTILE_SPEED));
        self.advance_owned_records(|world, shot: &mut NethertoxinShot| {
            shot.pos = bota_core::move_towards(shot.pos, shot.pool.pos, step);
            if let Some(body) = shot.body {
                world.move_linear_flight(body, shot.pos);
            }
            if shot.pos != shot.pool.pos {
                return true;
            }
            world.end_nethertoxin_flight(shot, bota_proto::FlightEnd::Impact);
            world.register_owned_record(shot.pool);
            false
        });
        self.tick_nethertoxin_pools();
        self.tick_nose_dives();
    }

    fn tick_nethertoxin_pools(&mut self) {
        if self.owned_effects.records.nethertoxin_pools.is_empty() {
            self.viper.corrosive_boosts.clear();
            return;
        }
        let (mut affected, mut vipers_in) = (Vec::new(), Vec::new());
        self.advance_owned_records(|world, pool: &mut NethertoxinPool| {
            pool.step_expand();
            let rad = r::units(pool.radius);
            let owner_in = world.alive(pool.owner)
                && world.has_scepter(pool.owner)
                && world
                    .pos(pool.owner)
                    .is_some_and(|p| p.within(pool.pos, rad));
            if owner_in && !vipers_in.contains(&pool.owner) {
                vipers_in.push(pool.owner);
            }
            for on in
                world.area_targets(AreaQuery::enemies(pool.team, pool.pos, rad, Pierce::NoBkb))
            {
                if affected.contains(&on) {
                    continue;
                }
                affected.push(on);
                let prev = ViperState::nethertoxin_state(world.modifiers.get(on));
                let (kind, dmg) = pool.step_victim(prev);
                let ab = AbilityId::NETHERTOXIN;
                if dmg > 0 {
                    let amp = pool.damage_amp_bp;
                    world.push_spell_hit(Some(pool.owner), ab, on, dmg, DamageKind::Magical, amp);
                }
                world.apply_ability_mod(on, kind, Some(pool.owner), ab, Some(2));
            }
            pool.ticks_left = pool.ticks_left.saturating_sub(1);
            pool.ticks_left > 0
        });
        self.viper
            .sync_boosts(&vipers_in, r::NETHERTOXIN_MAX_DURATION_TICKS);
    }

    fn tick_nose_dives(&mut self) {
        if self.viper.dives.is_empty() {
            return;
        }
        let step = per_tick(r::units(r::NOSE_DIVE_SPEED));
        for d in std::mem::take(&mut self.viper.dives) {
            let Some(cur) = self.pos(d.owner).filter(|_| self.alive(d.owner)) else {
                continue;
            };
            if self.motion_interrupted_by_cyclone(d.owner) {
                self.take_modifier(d.owner, Mk::ViperNoseDive, Some(d.owner));
                continue;
            }
            let next = move_towards(cur, d.target, step);
            if let Some(t) = self.transform.get_mut(d.owner) {
                t.step_to(next);
                if cur != next {
                    t.facing = facing_towards(cur, next);
                }
            }
            if next != d.target {
                self.viper.dives.push(d);
                continue;
            }
            if let Some(open) = self.open_ground_back(d.owner, cur, d.target)
                && let Some(t) = self.transform.get_mut(d.owner)
            {
                t.step_to(open);
            }
            self.take_modifier(d.owner, Mk::ViperNoseDive, Some(d.owner));
            let nt = self.carried_level(d.owner, AbilityId::NETHERTOXIN);
            if nt > 0 {
                let p = self.build_nethertoxin_pool(d.owner, d.team, d.target, usize::from(nt - 1));
                self.register_owned_record(p);
            }
            let cs = self.carried_level(d.owner, AbilityId::CORROSIVE_SKIN);
            if cs > 0 {
                let dur = r::NOSE_DIVE_EFFECT_DURATION_TICKS;
                for enemy in self.area_targets(AreaQuery::enemies(
                    d.team,
                    d.target,
                    r::units(d.radius),
                    Pierce::NoBkb,
                )) {
                    self.apply_corrosive_skin(d.owner, enemy, usize::from(cs - 1), dur);
                }
            }
        }
    }
}
