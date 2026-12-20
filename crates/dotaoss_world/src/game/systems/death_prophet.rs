//! Death Prophet's abilities: Crypt Swarm, Silence, Spirit Siphon, Exorcism, and Witchcraft.

use dotaoss_core::{
    AbilityValue, Buff, Control, Damage, ModifierKind as Mk, Stat, kind_def, rules as r,
    witchcraft_attack_damage_pct,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};

use super::ground_wave::unit_dir_milli;
use crate::engine::Entity;
use crate::game::{
    AreaQuery, CooldownAdjust, DpSpirit, GroundWave, Hit, Landed, Pierce, Purpose, WavePayload,
    World, crypt_swarm_wave,
};

const HIT_DIST: Fixed = r::units(48);
const RETURN_DIST: Fixed = r::units(32);

fn is_spirit_kind(k: UnitKind) -> bool {
    let d = kind_def(k);
    (d.struck_by_area_spells || (d.structure && k != UnitKind::Fountain)) && k != UnitKind::Courier
}

impl World {
    /// Casts Crypt Swarm towards a point or unit target (`GroundWave` expanding cone).
    pub(crate) fn cast_crypt_swarm(
        &mut self,
        c: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let ab = Ab::CRYPT_SWARM;
        if lvl > r::CRYPT_SWARM_MANA.len() {
            return None;
        }
        let (from, spot, side) = self.validate_point_cast(c, ab, target, None)?;
        let cd = self.consume_ability_charge(c, ab)?;
        let fb = self.transform.get(c).map_or(Angle::default(), |t| t.facing);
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
        let amp = self.outgoing_spell_amp_bp(Some(c), Dk::Magical);
        let radii = (
            self.widened_units_of(c, r::CRYPT_SWARM_START_RADIUS),
            self.widened_units_of(c, r::CRYPT_SWARM_END_RADIUS),
        );
        let wave = crypt_swarm_wave(c, from, (dx, dy), radii, dmg, amp, sp, st);
        self.spawn_ground_wave(facing, side, wave);
        Some(cd)
    }

    /// Applies Crypt Swarm Magical damage and optional Shard 100% slow to `victim`.
    pub(crate) fn apply_crypt_swarm_hit(&mut self, v: Entity, wave: &GroundWave) {
        let WavePayload::CryptSwarm {
            damage,
            damage_amp_bp,
            slow_pct,
            slow_ticks,
        } = wave.payload
        else {
            return;
        };
        let (o, ab) = (wave.owner, Ab::CRYPT_SWARM);
        self.push_spell_hit(Some(o), ab, v, damage, Dk::Magical, damage_amp_bp);
        if slow_pct > 0 && slow_ticks > 0 {
            let buff = Buff::flat(&[(Stat::MovePct, -i32::from(slow_pct))]);
            let k = crate::game::StatBuff {
                effect: EffectId::CRYPT_SWARM_SLOW,
                buff,
                undispellable: false,
            };
            self.apply_ability_stat_mod(v, k, Some(o), ab, Some(u32::from(slow_ticks)));
        }
    }

    /// Casts Silence: launches a point-targeted projectile (`1750` u/s) that silences in AoE.
    pub(crate) fn cast_silence(&mut self, c: Entity, lvl: usize, target: Target) -> bool {
        let Some((pos, spot, team)) = self.validate_point_cast(c, Ab::SILENCE, target, None) else {
            return false;
        };
        let rad = self.widened_units_of(c, self.dp_int(c, r::DP_SILENCE_RADIUS_VALUE, lvl));
        let dur = dotaoss_core::ability_rank_value(&r::DP_SILENCE_DURATION_TICKS, lvl);
        self.spawn_point_tracking(
            c,
            team,
            (pos, spot),
            r::DP_SILENCE_PROJECTILE_SPEED,
            crate::game::PointSpell::Silence {
                radius: rad,
                duration: dur,
            },
        );
        true
    }

    /// Casts Spirit Siphon on an enemy hero or basic unit (charge-based, pierces immunity).
    pub(crate) fn cast_spirit_siphon(
        &mut self,
        c: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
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
        self.apply_ability_stat_mod(on, k, Some(c), ab, Some(dur));
        self.sync_siphon_buff(c);
        Some(adjust)
    }

    /// Credits post-mitigation Exorcism and Witchcraft damage dealt toward Death Prophet's heals.
    pub(crate) fn record_exorcism_damage(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(own) = blow.source else {
                continue;
            };
            if blow.amount > 0 && blow.inflictor == Some(Inflictor::Ability(Ab::EXORCISM)) {
                self.death_prophet
                    .add_exorcism_damage(own, blow.health_lost);
            } else if blow.health_lost > Fixed::ZERO
                && blow.inflictor == Some(Inflictor::Ability(Ab::WITCHCRAFT))
                && let Some(sp) = self.death_prophet.spirits.iter_mut().find(|s| {
                    !s.exorcism && s.owner == own && s.returning && s.pending_heal == Fixed::ZERO
                })
            {
                sp.pending_heal = blow.health_lost;
            }
        }
    }

    /// Clears Death Prophet's Exorcism, spirits, and Spirit Siphon links immediately on death.
    #[inline(never)]
    pub(crate) fn on_death_death_prophet(&mut self, fallen: Entity) {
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
    pub(crate) fn cast_exorcism(&mut self, c: Entity, lvl: usize) -> bool {
        if lvl >= r::EXORCISM_MIN_DAMAGE.len() || !self.alive(c) {
            return false;
        }
        if let Some(heal) = self.death_prophet.take_exorcism(c) {
            self.dp_clear(c, |k| matches!(k, Mk::Exorcism { .. }));
            self.heal_dp_flat(c, heal);
        }
        let dur = r::EXORCISM_DURATION_TICKS;
        let spirits = self.dp_int(c, r::EXORCISM_SPIRITS_VALUE, lvl).clamp(1, 255) as u8;
        let unslowable = self.dp_int(c, r::EXORCISM_UNSLOWABLE_VALUE, lvl) > 0;
        self.death_prophet
            .push_exorcism(c, lvl as u8, spirits, dur as u16);
        let k = Mk::Exorcism { unslowable };
        self.apply_ability_stat_mod(c, k, Some(c), Ab::EXORCISM, None);
        true
    }

    /// Launches Witchcraft ghost(s) when Death Prophet lands an attack on an enemy.
    pub(crate) fn on_attack_landed_witchcraft(&mut self, blow: &Landed) {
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
        let (team, dmg_base) = (*team, st.damage);
        let lvl = self.level.get(atk).map_or(1, |l| l.0.max(1));
        let cnt = self.dp_int(atk, r::WITCHCRAFT_SPIRITS_VALUE, 0).clamp(1, 4);
        let pct = i64::from(witchcraft_attack_damage_pct(lvl));
        let dmg = (i64::from(dmg_base) * pct / 100).max(1) as i32;
        self.death_prophet
            .push_witchcraft_spirits(atk, team, pos, target, dmg, cnt);
    }

    pub(super) fn land_death_prophet_silence(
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
            self.apply_ability_mod(unit, silence, Some(owner), Ab::SILENCE, Some(duration));
        }
    }

    /// Advances all Death Prophet state each tick.
    #[inline(never)]
    pub(crate) fn tick_death_prophet(&mut self) {
        self.tick_dp_siphons();
        self.tick_dp_exorcisms();
        self.tick_dp_spirits();
    }

    fn dp_int(&self, e: Entity, val: &AbilityValue, lvl: usize) -> i32 {
        self.talented(e, val, lvl).trunc().max(0)
    }

    fn dp_clear(&mut self, e: Entity, pred: impl Fn(&Mk) -> bool) {
        self.remove_modifiers_where(e, crate::game::RemovalReason::Replaced, |h| pred(&h.kind));
    }

    fn dp_strip_siphon(&mut self, v: Entity, c: Entity) {
        self.remove_stat_modifiers_where(v, crate::game::RemovalReason::Replaced, |h| {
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
            if beats > 0
                && [c, v].into_iter().all(|unit| {
                    self.stats
                        .get(unit)
                        .is_some_and(|stats| !stats.invulnerable)
                })
            {
                let max_hp = self.stats.get(v).map_or(Fixed::ZERO, |s| s.max_hp);
                let amp = self.outgoing_spell_amp_bp(Some(c), Dk::Magical);
                let damage = Damage::whole(lk.dps)
                    .saturating_add(Damage::fixed(max_hp).percent(i32::from(lk.max_hp_pct)))
                    .ratio(1, i64::from(r::SPIRIT_SIPHON_BEATS_PER_SECOND));
                for _ in 0..beats {
                    self.push_spell_damage(Some(c), Ab::SPIRIT_SIPHON, v, damage, Dk::Magical, amp);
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
        let stolen = if self.alive(c) {
            self.death_prophet.stolen_attack_speed(c)
        } else {
            0
        };
        self.dp_clear(c, |k| k.effect_id() == EffectId::SPIRIT_SIPHON);
        if stolen > 0 {
            let buff = Buff::flat(&[(Stat::AttackSpeed, stolen)]);
            let k = crate::game::StatBuff {
                effect: EffectId::SPIRIT_SIPHON,
                buff,
                undispellable: true,
            };
            self.apply_ability_mod(c, k, Some(c), Ab::SPIRIT_SIPHON, None);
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
                for _ in 0..n {
                    self.death_prophet
                        .push_exorcism_spirit(own, team, pos, usize::from(exo.level));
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
        for mut sp in std::mem::take(&mut self.death_prophet.spirits) {
            let own = sp.owner;
            let Some(opos) = self.alive(own).then(|| self.pos(own)).flatten() else {
                continue;
            };
            if !sp.keep_alive(opos) {
                continue;
            }
            if sp.returning {
                if sp.step_to(opos, RETURN_DIST) {
                    if !sp.exorcism {
                        let heal = sp.pending_heal.mul_ratio(r::WITCHCRAFT_HEAL_PCT, 100);
                        if heal > Fixed::ZERO {
                            self.heal_from_ability(own, own, Ab::WITCHCRAFT, heal);
                        }
                        continue;
                    }
                    if sp.finishing {
                        self.heal_dp_flat(own, sp.pending_heal);
                        finished.push(own);
                        continue;
                    }
                    sp.returning = false;
                    sp.target = self.pick_exorcism_target(own, sp.team, opos);
                }
            } else if let Some(t) = self.resolve_spirit_target(&sp, opos) {
                sp.target = Some(t);
                if let Some(tpos) = self.pos(t)
                    && sp.step_to(tpos, HIT_DIST)
                {
                    let st = self.kind.get(t).is_some_and(|k| kind_def(*k).structure);
                    let dmg = sp.on_hit(st, |n| self.rng.global(Purpose::DamageRoll).below(n));
                    if !sp.exorcism {
                        // Scale Witchcraft return heal strictly from post-mitigation damage dealt.
                        sp.pending_heal = Fixed::ZERO;
                    }
                    if dmg > 0 {
                        let inf = Some(Inflictor::Ability(sp.ability()));
                        let hit = Hit::spell(Some(own), inf, t, dmg, Dk::Physical, r::NOMINAL_BP);
                        self.hits.push_back(hit);
                    }
                }
            } else if sp.exorcism {
                sp.step_to(opos, RETURN_DIST);
            } else {
                continue;
            }
            next.push(sp);
        }
        self.death_prophet.spirits = next;
        for own in finished {
            if !self.death_prophet.has_exorcism_activity(own) {
                self.dp_clear(own, |k| matches!(k, Mk::Exorcism { .. }));
                self.ensure_stats(own);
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
        let rad = self.widened_units_of(own, r::EXORCISM_RADIUS);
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
            super::restoration::heal_from(Some(e), e, amt, None, s, h, m);
        }
    }
}
