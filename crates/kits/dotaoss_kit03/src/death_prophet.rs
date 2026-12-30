use dotaoss_core::{
    AbilityValue, Control, Damage, ModFlags, ModifierKind as Mk, kind_def, rules as r,
    witchcraft_attack_damage_pct,
};
use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, EffectId, Fixed, Inflictor, Team, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::death_prophet::{HIT_DIST, RETURN_DIST, is_spirit_kind};
use dotaoss_sim::game::systems::ground_wave::unit_dir_milli;
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, DpSpirit, GroundWave, Hit, Landed, Pierce, Purpose, WENT_OFF,
    WavePayload, World, crypt_swarm_wave,
};

#[dotaoss_derive::kit(DeathProphetKit)]
impl World {
    /// Casts Crypt Swarm towards a point or unit target (`GroundWave` expanding cone).
    pub fn cast_crypt_swarm(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl, target) = (cast.caster, cast.level, cast.target);
        let ab = Ab::CRYPT_SWARM;
        if lvl > r::CRYPT_SWARM_MANA.len() {
            return None;
        }
        let (from, spot, side) = self.validate_point_cast(c, ab, target, None)?;
        let cd = self.consume_ability_charge(c, ab)?;
        let fb = self.facing_of(c);
        let (dx, dy, facing) = unit_dir_milli(from, spot, fb);
        let (sp, st) = if self.dp_int(c, r::CRYPT_SWARM_SHARD_DEBUFF_VALUE, lvl) > 0 {
            let pv = r::CRYPT_SWARM_SHARD_SLOW_PCT_VALUE;
            let p = self.dp_int(c, pv, lvl).min(100) as u8;
            let s = self.talented(c, r::CRYPT_SWARM_SHARD_SLOW_DURATION_VALUE, lvl);
            (p, s.secs().ticks() as u16)
        } else {
            (0, 0)
        };
        let dmg = self.dp_int(c, r::CRYPT_SWARM_DAMAGE_VALUE, lvl);
        let radii = (
            self.ability_reach_units(c, Ab::CRYPT_SWARM, r::CRYPT_SWARM_START_RADIUS),
            self.ability_reach_units(c, Ab::CRYPT_SWARM, r::CRYPT_SWARM_END_RADIUS),
        );
        let wave = crypt_swarm_wave(c, from, (dx, dy), radii, dmg, sp, st);
        self.spawn_ground_wave(facing, side, wave);
        Some(cd)
    }

    /// Applies Crypt Swarm Magical damage and optional Shard 100% slow to `victim`.
    pub fn apply_crypt_swarm_hit(&mut self, v: Entity, wave: &GroundWave) {
        let WavePayload::CryptSwarm {
            damage,
            slow_pct,
            slow_ticks,
        } = wave.payload
        else {
            return;
        };
        let (o, ab) = (wave.owner, Ab::CRYPT_SWARM);
        self.magic_hit(o, ab, v, damage);
        if slow_pct > 0 && slow_ticks > 0 {
            let kept = [i32::from(slow_pct)];
            let laying = dotaoss_core::Laying::unbonused(0).with_kept(&kept);
            let buff = dotaoss_core::heroes::death_prophet::stats::crypt_swarm_slow_buff(&laying);
            let k = dotaoss_sim::game::StatBuff {
                effect: EffectId::CRYPT_SWARM_SLOW,
                buff,
                undispellable: false,
            };
            self.lay_stat_mod(v, k, o, ab, u32::from(slow_ticks));
        }
    }

    /// Casts Silence: launches a point-targeted projectile (`1750` u/s) that silences in AoE.
    pub fn cast_silence(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        let (pos, spot, team) = self.point_aimed(cast)?;
        let rad = self.ability_reach_units(
            c,
            Ab::SILENCE,
            self.dp_int(c, r::DP_SILENCE_RADIUS_VALUE, lvl),
        );
        let dur = dotaoss_core::ability_rank_value(&r::DP_SILENCE_DURATION_TICKS, lvl);
        self.spawn_point_tracking(
            c,
            team,
            (pos, spot),
            r::DP_SILENCE_PROJECTILE_SPEED,
            dotaoss_sim::game::PointSpell::Silence {
                radius: rad,
                duration: dur,
            },
        );
        WENT_OFF
    }

    /// Casts Spirit Siphon on an enemy hero or basic unit (charge-based, pierces immunity).
    pub fn cast_spirit_siphon(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl, target) = (cast.caster, cast.level, cast.target);
        let ab = Ab::SPIRIT_SIPHON;
        if lvl > r::SPIRIT_SIPHON_DPS.len() || !self.alive(c) {
            return None;
        }
        let range = Some(r::SPIRIT_SIPHON_RANGE);
        let (on, false) = self.resolve_ability_unit_target(c, ab, target, range, true)? else {
            return None;
        };
        if self.death_prophet.has_siphon(c, on) {
            return None;
        }
        let adjust = self.consume_ability_charge(c, ab)?;
        let slow = self.dp_int(c, r::SPIRIT_SIPHON_ATTACK_SLOW_VALUE, lvl) as i16;
        // The Scepter debuff slows every valid victim, but only heroes grant stolen speed.
        let stolen = if self.is_non_illusion_hero(on) {
            slow
        } else {
            0
        };
        let pv = r::SPIRIT_SIPHON_MAX_HP_PCT_VALUE;
        let pct = self.dp_int(c, pv, lvl).min(100) as u8;
        let br = self.reach_of(c, r::SPIRIT_SIPHON_RANGE) + r::SPIRIT_SIPHON_BUFFER;
        let (dur, dps) = (
            r::SPIRIT_SIPHON_DURATION_TICKS,
            dotaoss_core::ability_rank_value(&r::SPIRIT_SIPHON_DPS, lvl),
        );
        self.death_prophet
            .push_siphon(c, on, dps, pct, stolen, br, self.tick, dur as u16);
        let k = Mk::SpiritSiphon { attack_slow: slow };
        self.lay_stat_mod(on, k, c, ab, dur);
        self.sync_siphon_buff(c);
        Some(adjust)
    }

    /// Credits post-mitigation Exorcism damage dealt toward Death Prophet's heal.
    pub fn record_exorcism_damage(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(own) = blow.source else {
                continue;
            };
            if blow.amount > 0 && blow.inflictor == Some(Inflictor::Ability(Ab::EXORCISM)) {
                self.death_prophet
                    .add_exorcism_damage(own, blow.health_lost);
            }
        }
    }

    /// Clears Death Prophet's Exorcism, spirits, and Spirit Siphon links immediately on death.
    #[inline(never)]
    pub fn on_death_death_prophet(&mut self, fallen: Entity) {
        let (victims, casters) = self.death_prophet.clear_on_death(fallen);
        self.dp_clear(fallen, |k| {
            matches!(k, Mk::Exorcism { .. }) || k.effect_id() == EffectId::SPIRIT_SIPHON
        });
        for v in victims {
            self.dp_strip_siphon(v, fallen);
        }
        for c in casters {
            self.sync_siphon_buff(c);
        }
    }

    /// Casts Exorcism: starts a 40s spirit swarm around Death Prophet.
    pub fn cast_exorcism(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level.min(2));
        if lvl >= r::EXORCISM_MIN_DAMAGE.len() || !self.alive(c) {
            return None;
        }
        if let Some(heal) = self.death_prophet.recall_exorcism(c) {
            self.heal_dp_flat(c, heal);
        }
        let dur = r::EXORCISM_DURATION_TICKS;
        let spirits = self.dp_int(c, r::EXORCISM_SPIRITS_VALUE, lvl).clamp(1, 255) as u8;
        let unslowable = self.dp_int(c, r::EXORCISM_UNSLOWABLE_VALUE, lvl) > 0;
        self.death_prophet
            .push_exorcism(c, lvl as u8, spirits, dur as u16);
        let k = Mk::Exorcism { unslowable };
        self.apply_ability_stat_mod(c, k, Some(c), Ab::EXORCISM, None);
        WENT_OFF
    }

    /// Launches Witchcraft ghost(s) when Death Prophet lands an attack on an enemy.
    pub fn on_attack_landed_witchcraft(&mut self, blow: &Landed) {
        let Some(atk) = blow.source else {
            return;
        };
        let target = blow.target;
        if !self.wears(atk, Mk::Witchcraft)
            || !self.kind.get(target).is_some_and(|&k| is_spirit_kind(k))
        {
            return;
        }
        let (Some(pos), Some(team), Some(st)) =
            (self.pos(atk), self.team.get(atk), self.stats.get(atk))
        else {
            return;
        };
        // Twice the average attack, which is a whole number. An illusion's spirit counts all that
        // its attack damage shows and deals the share of it that the illusion does.
        let (twice_average, share) = match self.illusion.get(atk) {
            Some(image) => (2 * st.shown_attack_damage, image.dealt_bp),
            None => (2 * st.damage + st.damage_spread, r::NOMINAL_BP),
        };
        let team = *team;
        let lvl = self.level.get(atk).map_or(1, |l| l.0.max(1));
        let cnt = self.dp_int(atk, r::WITCHCRAFT_SPIRITS_VALUE, 0).clamp(1, 4);
        let pct = i64::from(witchcraft_attack_damage_pct(lvl));
        let dmg = Damage::whole(twice_average)
            .ratio(pct, 200)
            .basis_points(share);
        self.death_prophet
            .push_witchcraft_spirits(atk, team, pos, target, dmg, cnt);
    }

    pub fn land_death_prophet_silence(
        &mut self,
        owner: Entity,
        team: Team,
        at: Vec2,
        radius: i32,
        duration: u32,
    ) {
        let silence = Mk::Control {
            control: Control::Silence,
            effect: EffectId::DEATH_PROPHET_SILENCE,
        };
        for unit in self.area_targets(AreaQuery::enemies(
            team,
            at,
            r::units(radius),
            Pierce::NoBkb,
        )) {
            self.lay_mod(unit, silence, owner, Ab::SILENCE, duration);
        }
    }

    /// Advances all Death Prophet state each tick.
    #[inline(never)]
    pub fn tick_death_prophet(&mut self) {
        self.tick_dp_siphons();
        self.tick_dp_exorcisms();
        self.tick_dp_spirits();
    }

    fn dp_int(&self, e: Entity, val: &AbilityValue, lvl: usize) -> i32 {
        self.talented(e, val, lvl).trunc().max(0)
    }

    fn dp_strip_siphon(&mut self, v: Entity, c: Entity) {
        self.remove_stat_modifiers_where(v, dotaoss_sim::game::RemovalReason::Replaced, |h| {
            h.source == Some(c) && matches!(h.kind, Mk::SpiritSiphon { .. })
        });
    }

    fn tick_dp_siphons(&mut self) {
        if self.death_prophet.siphons.is_empty() {
            return;
        }
        let mut next = Vec::with_capacity(self.death_prophet.siphons.len());
        let mut dirty = Vec::new();
        for mut lk in std::mem::take(&mut self.death_prophet.siphons) {
            let (c, v) = (lk.caster, lk.victim);
            let in_range = self
                .pos(c)
                .zip(self.pos(v))
                .is_some_and(|(a, b)| a.within(b, r::units(lk.break_range)));
            if !self.alive(c) || !self.alive(v) || !in_range {
                self.dp_strip_siphon(v, c);
                dirty.push(c);
                continue;
            }
            let (beats, alive) = lk.step(self.tick);
            if beats > 0 && self.stats.get(v).is_some_and(|stats| !stats.invulnerable) {
                let max_hp = self.stats.get(v).map_or(Fixed::ZERO, |s| s.max_hp);
                let damage = Damage::whole(lk.dps)
                    .saturating_add(Damage::fixed(max_hp).percent(i32::from(lk.max_hp_pct)))
                    .ratio(1, i64::from(r::SPIRIT_SIPHON_BEATS_PER_SECOND));
                for _ in 0..beats {
                    self.push_spell_damage(Some(c), Ab::SPIRIT_SIPHON, v, damage, Dk::Magical);
                    self.heal_dp_flat(c, damage.health());
                }
            }
            if alive { next.push(lk) } else { dirty.push(c) }
        }
        self.death_prophet.siphons = next;
        for c in dirty {
            self.sync_siphon_buff(c);
        }
    }

    fn sync_siphon_buff(&mut self, c: Entity) {
        let max_left = self
            .alive(c)
            .then(|| {
                self.death_prophet
                    .siphons
                    .iter()
                    .filter(|s| s.caster == c && s.ticks_left > 0)
                    .map(|s| u32::from(s.ticks_left))
                    .max()
            })
            .flatten();
        self.dp_clear(c, |k| k.effect_id() == EffectId::SPIRIT_SIPHON);
        if let Some(left) = max_left {
            let kept = [self.death_prophet.stolen_attack_speed(c)];
            let delta = Self::effect_stat(
                EffectId::SPIRIT_SIPHON,
                &dotaoss_core::Laying::unbonused(0).with_kept(&kept),
            )
            .delta;
            let k = Mk::stat_mod(EffectId::SPIRIT_SIPHON, delta, ModFlags::NONE);
            let mut m = dotaoss_sim::game::Modifier::from_delta(
                k,
                Some(c),
                Some(Inflictor::Ability(Ab::SPIRIT_SIPHON)),
                Some(r::SPIRIT_SIPHON_DURATION_TICKS),
            );
            m.modifier.ticks_left = dotaoss_sim::game::OptTicks::some(left);
            self.put_stat_modifier(c, m);
        }
        self.ensure_stats(c);
    }

    fn tick_dp_exorcisms(&mut self) {
        if self.death_prophet.exorcisms.is_empty() {
            return;
        }
        let mut next = Vec::with_capacity(self.death_prophet.exorcisms.len());
        for mut exo in std::mem::take(&mut self.death_prophet.exorcisms) {
            let own = exo.owner;
            let Some(n) = self.alive(own).then(|| exo.step()).flatten() else {
                if !self.alive(own) {
                    self.death_prophet
                        .spirits
                        .retain(|s| !(s.owner == own && s.exorcism));
                    self.dp_clear(own, |k| matches!(k, Mk::Exorcism { .. }));
                    self.ensure_stats(own);
                } else if let Some(heal) = self
                    .death_prophet
                    .begin_exorcism_return(own, exo.damage_dealt)
                {
                    self.heal_dp_flat(own, heal);
                    self.dp_clear(own, |k| matches!(k, Mk::Exorcism { .. }));
                    self.ensure_stats(own);
                }
                continue;
            };
            if n > 0
                && let (Some(pos), Some(team)) = (self.pos(own), self.team.get(own).copied())
            {
                for offset in 0..n {
                    let slot = exo.spirits_left.wrapping_add(offset);
                    self.death_prophet.push_exorcism_spirit(
                        own,
                        team,
                        pos,
                        usize::from(exo.level),
                        slot,
                    );
                }
            }
            next.push(exo);
        }
        self.death_prophet.exorcisms = next;
    }

    fn tick_dp_spirits(&mut self) {
        if self.death_prophet.spirits.is_empty() {
            return;
        }
        let (mut next, mut finished) = (
            Vec::with_capacity(self.death_prophet.spirits.len()),
            Vec::new(),
        );
        let turn_rate = dotaoss_data::measured::EXORCISM_SPIRIT_TURN_RATE_BRADS;
        // Heuristic idle orbit radius at half of Exorcism's search radius.
        let idle_orbit_radius_divisor = 2;
        let orbit_radius = r::units(r::EXORCISM_RADIUS / idle_orbit_radius_divisor);
        for mut sp in std::mem::take(&mut self.death_prophet.spirits) {
            let Some(opos) = self.alive(sp.owner).then(|| self.pos(sp.owner)).flatten() else {
                continue;
            };
            if sp.keep_alive(opos)
                && self.step_dp_spirit(&mut sp, opos, orbit_radius, turn_rate, &mut finished)
            {
                next.push(sp);
            }
        }
        self.death_prophet.spirits = next;
        for own in finished {
            if !self.death_prophet.has_exorcism_activity(own) {
                self.dp_clear(own, |k| matches!(k, Mk::Exorcism { .. }));
                self.ensure_stats(own);
            }
        }
    }

    fn step_dp_spirit(
        &mut self,
        sp: &mut DpSpirit,
        opos: Vec2,
        orbit_radius: Fixed,
        turn_rate: u16,
        finished: &mut Vec<Entity>,
    ) -> bool {
        let own = sp.owner;
        if let Some(past) = sp.flies_on_to {
            if sp.step_to(past, Fixed::ZERO) {
                sp.flies_on_to = None;
            }
            return true;
        }
        if sp.returning {
            let arrived = if sp.exorcism {
                sp.steer_toward(opos, RETURN_DIST, turn_rate)
            } else {
                sp.step_to(opos, RETURN_DIST)
            };
            if arrived {
                if !sp.exorcism {
                    let heal = sp.pending_heal.mul_ratio(r::WITCHCRAFT_HEAL_PCT, 100);
                    if heal > Fixed::ZERO {
                        self.heal_from_ability(own, own, Ab::WITCHCRAFT, heal);
                    }
                    return false;
                }
                if sp.finishing {
                    self.heal_dp_flat(own, sp.pending_heal);
                    finished.push(own);
                    return false;
                }
                sp.returning = false;
                sp.target = self.pick_exorcism_target(own, sp.team, opos);
            }
            return true;
        }
        if let Some(t) = self.resolve_spirit_target(sp, opos) {
            self.advance_spirit_attack(sp, t, turn_rate);
            return true;
        }
        if sp.exorcism {
            sp.orbit_owner(opos, orbit_radius, turn_rate);
            return true;
        }
        false
    }

    fn advance_spirit_attack(&mut self, sp: &mut DpSpirit, target: Entity, turn_rate: u16) {
        sp.target = Some(target);
        let Some(tpos) = self.pos(target) else {
            return;
        };
        let reached = if sp.exorcism {
            sp.steer_toward(tpos, HIT_DIST, turn_rate)
        } else {
            sp.step_to(tpos, HIT_DIST)
        };
        if reached {
            let st = self
                .kind
                .get(target)
                .is_some_and(|k| kind_def(*k).structure);
            let roll = |n| self.rng.global(Purpose::DamageRoll).below(n);
            let dmg = sp.on_hit(st, tpos, roll);
            if dmg > Damage::ZERO {
                let hit = Hit::spell_damage(
                    Some(sp.owner),
                    dotaoss_core::Credit::Ability(sp.ability()),
                    target,
                    dmg,
                    Dk::Physical,
                );
                self.hits.push_back(hit);
            }
        }
    }

    fn resolve_spirit_target(&self, sp: &DpSpirit, opos: Vec2) -> Option<Entity> {
        let range = sp.limits().1;
        sp.target
            .filter(|&t| self.valid_spirit_target(t, sp.team, opos, range))
            .or_else(|| {
                sp.exorcism
                    .then(|| self.pick_exorcism_target(sp.owner, sp.team, opos))?
            })
    }

    fn valid_spirit_target(&self, t: Entity, team: Team, opos: Vec2, range: i32) -> bool {
        self.kind.get(t).is_some_and(|&k| is_spirit_kind(k))
            && self.alive(t)
            && self.team.get(t).is_some_and(|&s| s != team)
            && self
                .stats
                .get(t)
                .is_some_and(|s| !s.invulnerable && !s.ethereal)
            && self.shows(team, t)
            && self.pos(t).is_some_and(|p| opos.within(p, r::units(range)))
    }

    fn pick_exorcism_target(&self, own: Entity, team: Team, opos: Vec2) -> Option<Entity> {
        let rad = self.ability_reach_units(own, Ab::EXORCISM, r::EXORCISM_RADIUS);
        if let Some(f) = self.target_of(own)
            && self.valid_spirit_target(f, team, opos, rad)
        {
            return Some(f);
        }
        self.entities
            .iter()
            .filter(|&c| self.valid_spirit_target(c, team, opos, rad))
            .filter_map(|c| Some((c, DpSpirit::dist_sq(self.pos(c)?, opos))))
            .min_by_key(|&(_, d2)| d2)
            .map(|(c, _)| c)
    }

    fn heal_dp_flat(&mut self, e: Entity, amt: Fixed) {
        if amt > Fixed::ZERO && self.alive(e) {
            let (s, h, m) = (&self.stats, &mut self.health, &mut self.modifiers);
            dotaoss_sim::game::systems::restoration::heal_from(Some(e), e, amt, None, s, h, m);
        }
    }
}
