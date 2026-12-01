//! Sniper's abilities: Shrapnel, Headshot, Take Aim, Concussive Grenade (Shard),
//! Keen Scope (innate), and Assassinate.

use bota_core::{
    AbilityValue, Buff, Control, Dec, ItemPotency, ModifierKind as MK, Odds, Stat as S, Striker,
    clamp_to_map, facing_towards, headshot_knockback_distance, keen_scope_damage, point_ahead,
    rules as r, widened,
};
use bota_proto::{
    AbilityId as A, Angle, DamageKind as D, EffectId as E, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    ActionPhase, ActionState, AreaQuery, CooldownAdjust, Hit, Pierce, PseudoRandom, Purpose,
    ShrapnelZone, TrackingPayload as TP, TrackingProjectile, World, sniper_push, wire_id,
};

/// Headshot's chance stream, kept from when its PRD source sat at a fixed far place.
const HEADSHOT_PRD_STREAM: u8 = 250;
const ASSASSINATE_MARK_MAX_TICKS: u32 = 12 * r::TICKS_PER_SECOND;

fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (((a.distance_squared(b) as u64).isqrt() as i64) >> Fixed::FRAC_BITS) as i32
}

impl World {
    fn tv(&self, c: Entity, v: &AbilityValue, i: usize) -> Dec {
        self.talented(c, v, i)
    }

    fn hit(&mut self, src: (Entity, A), to: Entity, dmg: i32, kind: D, amp: i32) {
        self.push_spell_hit(Some(src.0), src.1, to, dmg, kind, amp);
    }

    fn hit_attack(&mut self, src: (Entity, A), to: Entity, dmg: i32, amp: i32) {
        let base = Hit::spell(
            Some(src.0),
            Some(Inflictor::Ability(src.1)),
            to,
            dmg,
            D::Physical,
            amp,
        );
        self.hits.push_back(Hit {
            attack: true,
            spell: false,
            pierces: true,
            category: crate::game::Category::DamageBonus,
            striker: Some(Striker::of(UnitKind::Hero, true)),
            ..base
        });
    }

    fn put_sb(
        &mut self,
        to: Entity,
        src: (Entity, A),
        effect: E,
        st: &[(S, i32)],
        dur: Option<u32>,
    ) {
        let undispellable = effect == E::SHRAPNEL_SLOW || effect == E::ASSASSINATE_TARGET;
        let k = MK::StatBuff {
            effect,
            buff: Buff::flat(st),
            undispellable,
        };
        self.apply_ability_mod(to, k, Some(src.0), src.1, dur);
    }

    fn sniper_kb(&mut self, src: (Entity, A), u: Entity, orig: Vec2, dist: i32, arc: bool) {
        if dist <= 0 {
            return;
        }
        let Some(pos) = self.pos(u) else { return };
        let dir = if pos == orig {
            let b = self
                .transform
                .get(if arc { u } else { src.0 })
                .map_or(0, |t| t.facing.brads);
            Angle {
                brads: if arc { b.wrapping_add(32_768) } else { b },
            }
        } else {
            facing_towards(orig, pos)
        };
        let aim = clamp_to_map(point_ahead(pos, dir, r::units(dist)));
        let team = self.team.get(src.0).copied().unwrap_or(Team::Neutral);
        let arc_spec = arc.then_some((
            r::CONCUSSIVE_GRENADE_KNOCKBACK_TICKS,
            r::CONCUSSIVE_GRENADE_KNOCKBACK_HEIGHT,
        ));
        let _ = self.start_forced_motion(
            u,
            sniper_push(src.0, src.1, team, pos, aim, dist, self.tick, arc_spec),
        );
    }

    /// Q — Shrapnel: spends one charge and schedules a 1.2s-delayed 10s vision/slow/DoT zone.
    pub(crate) fn cast_shrapnel(
        &mut self,
        c: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (_, center, team) = self.validate_point_cast(c, A::SHRAPNEL, target, None)?;
        let adjust = self.consume_ability_charge(c, A::SHRAPNEL)?;
        let at = self.tick.saturating_add(r::SHRAPNEL_DELAY_TICKS);
        let zone = ShrapnelZone::new(
            c,
            team,
            center,
            widened(
                bota_core::ability_rank_value(&r::SHRAPNEL_RADIUS, lvl),
                self.aoe_bonus_of(c),
            ),
            self.tv(c, r::SHRAPNEL_DAMAGE_VALUE, lvl).0 / 1000,
            (-bota_core::ability_rank_value(&r::SHRAPNEL_SLOW_PCT, lvl)).max(0),
            self.outgoing_spell_amp_bp(Some(c), D::Magical),
            at,
            r::SHRAPNEL_DURATION_TICKS,
        );
        self.register_owned_record(zone);
        Some(adjust)
    }

    /// W — Headshot: 40% PRD (100% during Take Aim) bonus Physical damage, slow, and knockback.
    pub(crate) fn on_attack_landed_headshot(&mut self, atk: Entity, def: Entity) {
        if !self.alive(atk)
            || !self.alive(def)
            || self.broken(atk)
            || self.wears_illusion(atk)
            || !self.proc_target(atk, def)
            || self.is_spell_blocked(def, false)
        {
            return;
        }
        let lvl = self.carried_level(atk, A::HEADSHOT);
        if lvl == 0 {
            return;
        }
        let sure = self
            .modifiers
            .get(atk)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == E::TAKE_AIM_BONUS));
        if !sure {
            let odds =
                self.fortune_proc_odds(atk, def, Odds::percent(r::HEADSHOT_PROC_CHANCE_PCT as u8));
            // Like every ability's chance, Headshot's sits at its slot in the book.
            let Some(place) = self
                .abilities
                .get(atk)
                .and_then(|book| book.slots.iter().position(|held| held.id == A::HEADSHOT))
            else {
                return;
            };
            let rng = &self.rng;
            let bank = self.prd.get_or_insert_with(atk, Default::default);
            let prd = bank.crit.at(place, || {
                PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(atk), HEADSHOT_PRD_STREAM))
            });
            if !prd.roll(odds) {
                return;
            }
        }
        let i = usize::from(lvl - 1);
        let dmg = self.tv(atk, r::HEADSHOT_DAMAGE_VALUE, i).trunc();
        let amp = self.outgoing_damage_amp_bp(Some(atk), D::Physical);
        self.hit_attack((atk, A::HEADSHOT), def, dmg, amp);
        let s = -r::HEADSHOT_SLOW_PCT;
        self.put_sb(
            def,
            (atk, A::HEADSHOT),
            E::HEADSHOT_SLOW,
            &[(S::MovePct, s), (S::AttackSpeed, s)],
            Some(bota_core::ability_rank_value(&r::HEADSHOT_SLOW_TICKS, i)),
        );
        if let (Some(from), Some(to)) = (self.pos(atk), self.pos(def)) {
            let range = self
                .stats
                .get(atk)
                .map_or(550, |st| st.attack_range.to_int());
            let max_kb = self.tv(atk, r::HEADSHOT_KNOCKBACK_VALUE, 0).int();
            let kb = headshot_knockback_distance(dist_units(from, to), range, max_kb);
            self.sniper_kb((atk, A::HEADSHOT), def, from, kb, false);
        }
        self.ensure_stats(def);
    }

    /// E — Take Aim: active 100% Headshot, bonus range/vision, L15 AS, -65% self slow.
    pub(crate) fn cast_take_aim(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let dur = self.tv(c, r::TAKE_AIM_DURATION_VALUE, lvl).secs().ticks();
        let st = [
            (
                S::AttackRange,
                bota_core::ability_rank_value(&r::TAKE_AIM_ACTIVE_RANGE, lvl),
            ),
            (
                S::Vision,
                bota_core::ability_rank_value(&r::TAKE_AIM_BONUS_VISION, lvl),
            ),
            (S::MovePct, -r::TAKE_AIM_SLOW_PCT),
            (
                S::AttackSpeed,
                self.tv(c, r::TAKE_AIM_ATTACK_SPEED_VALUE, lvl).trunc(),
            ),
        ];
        self.put_sb(c, (c, A::TAKE_AIM), E::TAKE_AIM_BONUS, &st, Some(dur));
        self.ensure_stats(c);
        true
    }

    /// D (Shard) — Concussive Grenade: point AoE projectile with damage, slow, disarm, self-push.
    pub(crate) fn cast_concussive_grenade(&mut self, c: Entity, target: Target) -> bool {
        let Some((from, last_pos, side)) =
            self.validate_point_cast(c, A::CONCUSSIVE_GRENADE, target, None)
        else {
            return false;
        };
        let aoe = self.aoe_bonus_of(c);
        let p = TrackingProjectile {
            owner: c,
            target: c,
            last_pos,
            speed: r::CONCUSSIVE_GRENADE_SPEED,
            disjointable: false,
            payload: TP::ConcussiveGrenade {
                damage: r::CONCUSSIVE_GRENADE_DAMAGE,
                radius: widened(r::CONCUSSIVE_GRENADE_RADIUS, aoe),
                kb_dist: widened(r::CONCUSSIVE_GRENADE_KNOCKBACK_DISTANCE, aoe),
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), D::Magical),
                source_team: side,
            },
        };
        self.spawn_tracking_projectile(from, side, p);
        true
    }

    pub(crate) fn concussive_grenade_impact(&mut self, _m: Entity, p: TrackingProjectile) {
        let TP::ConcussiveGrenade {
            damage,
            radius,
            kb_dist,
            damage_amp_bp: amp,
            source_team,
        } = p.payload
        else {
            return;
        };
        let (at, dur, src) = (
            p.last_pos,
            Some(r::CONCUSSIVE_GRENADE_DEBUFF_TICKS),
            (p.owner, A::CONCUSSIVE_GRENADE),
        );
        let slow = [(S::MovePct, -r::CONCUSSIVE_GRENADE_SLOW_PCT)];
        let disarm = MK::Control {
            control: Control::Disarm,
            effect: E::DISARMED,
        };
        for v in self.area_targets(AreaQuery::enemies(
            source_team,
            at,
            r::units(radius),
            Pierce::NoBkb,
        )) {
            self.hit(src, v, damage, D::Magical, amp);
            self.put_sb(v, src, E::CONCUSSIVE_GRENADE_SLOW, &slow, dur);
            self.apply_ability_mod(v, disarm, Some(src.0), src.1, dur);
            self.sniper_kb(src, v, at, kb_dist, true);
            self.ensure_stats(v);
        }
        if self.alive(src.0)
            && self
                .pos(src.0)
                .is_some_and(|pos| dist_units(pos, at) <= radius)
        {
            self.sniper_kb(src, src.0, at, kb_dist, true);
        }
    }

    /// Innate — Keen Scope: distance-scaled bonus Physical attack damage.
    pub(crate) fn keen_scope_bonus(&self, atk: Entity, target: Entity) -> i32 {
        if !self.has_ability_or_innate(atk, A::KEEN_SCOPE)
            || self.broken(atk)
            || self.wears_illusion(atk)
        {
            return 0;
        }
        let (Some(from), Some(to)) = (self.pos(atk), self.pos(target)) else {
            return 0;
        };
        keen_scope_damage(
            dist_units(from, to),
            self.level.get(atk).map_or(1, |l| l.0.max(1)),
        )
    }

    /// R — Assassinate: crosshair reveal during windup, tracking shot, Scepter stun, kill refresh.
    pub(crate) fn begin_assassinate_windup(&mut self, c: Entity, target: Target) {
        if let Some(on) = self.unit_aimed_at(target)
            && self.alive(on)
            && self.foes(c, on)
        {
            let dur = Some(ASSASSINATE_MARK_MAX_TICKS);
            self.put_sb(on, (c, A::ASSASSINATE), E::ASSASSINATE_TARGET, &[], dur);
            self.ensure_stats(on);
        }
    }

    fn assassinate_active(&self, caster: Entity, target: Entity) -> bool {
        let winding = self.alive(caster)
            && self.action.get(caster).is_some_and(|a| match a.state {
                ActionState::CastAbility {
                    slot,
                    target: t,
                    phase: ActionPhase::Before { .. },
                } => {
                    self.ability_in(caster, slot) == A::ASSASSINATE
                        && self.unit_aimed_at(t) == Some(target)
                }
                _ => false,
            });
        winding
            || self.entities.iter().any(|e| {
                self.tracking.get(e).is_some_and(|p| {
                    p.owner == caster
                        && p.target == target
                        && matches!(p.payload, TP::Assassinate { .. })
                })
            })
    }

    pub(crate) fn clear_assassinate_mark(&mut self, c: Entity, target: Entity) {
        if self.remove_modifiers_where(target, crate::game::RemovalReason::Replaced, |m| {
            m.source == Some(c) && m.kind.effect_id() == E::ASSASSINATE_TARGET
        }) > 0
        {
            self.ensure_stats(target);
        }
    }

    pub(crate) fn cast_assassinate(&mut self, c: Entity, lvl: usize, target: Target) -> bool {
        let range = Some(r::ASSASSINATE_RANGE);
        let Some((on, false)) =
            self.resolve_ability_unit_target(c, A::ASSASSINATE, target, range, false)
        else {
            if let Some(on) = self.unit_aimed_at(target) {
                self.clear_assassinate_mark(c, on);
            }
            return false;
        };
        let (Some(from), Some(to), Some(side)) =
            (self.pos(c), self.pos(on), self.team.get(c).copied())
        else {
            return false;
        };
        let i = lvl.min(r::ASSASSINATE_COOLDOWN.len() - 1);
        let attack_damage = self.stats.get(c).copied().map_or(0, |s| {
            let spread = self.roll_damage(s.damage_spread, s.roll_count);
            s.damage + spread + self.keen_scope_bonus(c, on)
        });
        let stun_ticks = if self.has_scepter(c) {
            self.tv(c, r::ASSASSINATE_SCEPTER_STUN_VALUE, i)
                .secs()
                .ticks()
        } else {
            r::ASSASSINATE_MINISTUN_TICKS
        };
        let p = TrackingProjectile {
            owner: c,
            target: on,
            last_pos: to,
            speed: r::ASSASSINATE_SPEED,
            disjointable: true,
            payload: TP::Assassinate {
                bonus_damage: self.tv(c, r::ASSASSINATE_DAMAGE_VALUE, i).int(),
                attack_damage,
                stun_ticks,
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), D::Magical),
                physical_amp_bp: self.outgoing_damage_amp_bp(Some(c), D::Physical),
                source_team: side,
            },
        };
        self.spawn_tracking_projectile(from, side, p);
        true
    }

    pub(crate) fn assassinate_impact(&mut self, m: Entity, p: TrackingProjectile) {
        let TP::Assassinate {
            bonus_damage,
            attack_damage,
            stun_ticks,
            damage_amp_bp,
            physical_amp_bp: _,
            source_team,
        } = p.payload
        else {
            return;
        };
        let (o, t, src) = (p.owner, p.target, (p.owner, A::ASSASSINATE));
        self.clear_assassinate_mark(o, t);
        self.emit_projectile_landed(m, Inflictor::Ability(A::ASSASSINATE), o, t, p.last_pos);
        if !self.alive(t) || self.try_spell_block(t, source_team) || self.is_spell_blocked(t, false)
        {
            return;
        }
        self.sniper.assassinate_pending.push((t, o));
        if attack_damage > 0 {
            self.assassinate_attack(o, t, attack_damage);
        }
        self.hit(src, t, bonus_damage, D::Magical, damage_amp_bp);
        let stun = MK::Control {
            control: Control::Stun,
            effect: E::STUNNED,
        };
        self.apply_ability_stat_mod(t, stun, Some(o), A::ASSASSINATE, Some(stun_ticks));
    }

    /// The attack Assassinate lands with the damage Sniper's attack had at the cast: it never
    /// misses, and its item effects work at Assassinate's item potency.
    fn assassinate_attack(&mut self, sniper: Entity, target: Entity, damage: i32) {
        let rank = usize::from(self.carried_level(sniper, A::ASSASSINATE).max(1) - 1);
        let potencies = r::ASSASSINATE_BONUS_POTENCY_PCT;
        let potency = potencies[rank.min(potencies.len() - 1)];
        self.perform_instant_attack(super::strike::InstantAttackSpec {
            true_strike: true,
            damage_override: Some(damage),
            item_potency: Some(ItemPotency::from_percent(
                u8::try_from(potency).unwrap_or(100),
            )),
            attack_ability: Some(A::ASSASSINATE),
            ..super::strike::InstantAttackSpec::with_procs(sniper, target)
        });
    }

    pub(crate) fn on_death_sniper(&mut self, victim: Entity, killer: Option<Entity>) {
        let Some(k) = killer else { return };
        if !self.is_non_illusion_hero(victim) {
            return;
        }
        if let Some(pos) = self
            .sniper
            .assassinate_pending
            .iter()
            .position(|&(t, s)| t == victim && s == k)
        {
            self.sniper.assassinate_pending.remove(pos);
            if let Some(book) = self.abilities.get_mut(k)
                && let Some(slot) = book.slots.iter_mut().find(|s| s.id == A::ASSASSINATE)
            {
                let idx = usize::from(slot.level.max(1) - 1)
                    .min(r::ASSASSINATE_CD_REDUCTION_ON_KILL.len() - 1);
                slot.cooldown = slot
                    .cooldown
                    .saturating_sub(r::ASSASSINATE_CD_REDUCTION_ON_KILL[idx]);
            }
        }
    }

    /// Per-tick Shrapnel charge restoration, non-stacking Shrapnel zones, and Assassinate mark pruning.
    pub(crate) fn tick_sniper(&mut self) {
        let now = self.tick;
        self.sniper.assassinate_pending.clear();
        let stale: Vec<(Entity, Entity)> = self
            .entities
            .iter()
            .flat_map(|u| {
                self.modifiers
                    .get(u)
                    .into_iter()
                    .flat_map(|m| m.active())
                    .filter(|h| h.kind.effect_id() == E::ASSASSINATE_TARGET)
                    .filter_map(move |h| h.source.map(|s| (s, u)))
            })
            .filter(|&(s, u)| !self.assassinate_active(s, u))
            .collect();
        for (s, u) in stale {
            self.clear_assassinate_mark(s, u);
        }
        self.sniper
            .shrapnel_last_hit
            .retain(|&(_, t)| now.saturating_sub(t) < r::TICKS_PER_SECOND);
        self.advance_owned_records(Self::advance_shrapnel);
    }

    pub(in crate::game) fn shrapnel_sights(
        &self,
    ) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.owned_effects
            .records
            .shrapnel_zones
            .iter()
            .filter(|zone| self.tick >= zone.active_at && self.tick <= zone.expires_at)
            .map(|zone| (zone.team, zone.center, zone.radius, true))
    }

    fn advance_shrapnel(&mut self, zone: &mut crate::game::ShrapnelZone) -> bool {
        let now = self.tick;
        if now > zone.expires_at {
            return false;
        }
        if now < zone.active_at {
            return true;
        }
        let beat = now >= zone.next_tick_at;
        if beat {
            zone.next_tick_at = zone.next_tick_at.saturating_add(r::TICKS_PER_SECOND);
        }
        let (slow, src) = ([(S::MovePct, -zone.slow_pct)], (zone.owner, A::SHRAPNEL));
        for victim in self.area_targets(AreaQuery::enemies(
            zone.team,
            zone.center,
            r::units(zone.radius),
            Pierce::NoBkb,
        )) {
            self.put_sb(
                victim,
                src,
                E::SHRAPNEL_SLOW,
                &slow,
                Some(r::SHRAPNEL_SLOW_LINGER_TICKS),
            );
            if beat
                && self
                    .sniper
                    .claim_shrapnel_hit(victim, now, r::TICKS_PER_SECOND)
            {
                self.hit(src, victim, zone.dps, D::Magical, zone.damage_amp_bp);
            }
        }
        true
    }
}
