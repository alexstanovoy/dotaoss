//! Bounty Hunter (`npc_dota_hero_bounty_hunter`) abilities: Shuriken Toss, Jinada,
//! Shadow Walk, Friendly Shadow (Shard), Big Game Hunter (innate), and Track.

use bota_core::heroes::bounty_hunter::{
    BIG_GAME_HUNTER_DATA, JINADA_DATA, SHURIKEN_TOSS_DATA, TRACK_DATA, WIND_WALK_ALLY_DATA,
    WIND_WALK_DATA,
};
use bota_core::{
    Control, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, kind_def, move_towards,
    per_tick, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    GoldPool, Hit, HitEffect, MAX_SHURIKEN_BOUNCES, MAX_SHURIKENS, MAX_WIND_WALKS, RemovalReason,
    ShurikenFlight, WindWalkState, World,
};

impl World {
    /// Q — Shuriken Toss: launches a homing shuriken that deals Magical damage, applies a brief
    /// 100% slow, and bounces to nearby Tracked enemies. Scepter increases cast range to 600,
    /// sets cooldown to 6s, and applies Jinada on hit.
    pub(crate) fn cast_shuriken_toss(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SHURIKEN_TOSS, target, None, false)
        else {
            return false;
        };
        let speed = self
            .ab_int(caster, SHURIKEN_TOSS_DATA, "speed", level)
            .max(1);
        let damage = self.ab_int(caster, SHURIKEN_TOSS_DATA, "bonus_damage", level);
        let slow_pct = self
            .ab_int(caster, SHURIKEN_TOSS_DATA, "slow", level)
            .clamp(0, 100) as i16;
        let slow_ticks = self.ab_ticks(caster, SHURIKEN_TOSS_DATA, "slow_duration", level);
        let bounce_aoe = self.ab_int(caster, SHURIKEN_TOSS_DATA, "bounce_aoe", level);
        let scepter_jinada = self.has_scepter(caster) && self.carried_level(caster, Ab::JINADA) > 0;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let reflected = self.item_wave_c.reflecting;

        if self.bounty_hunter.shurikens.len() >= MAX_SHURIKENS {
            self.bounty_hunter.shurikens.remove(0);
        }
        self.bounty_hunter.shurikens.push(ShurikenFlight {
            owner: caster,
            team: uc.side,
            target: uc.target,
            pos: uc.from,
            last_pos: uc.to,
            speed_per_tick: per_tick(rules::units(speed)),
            level: level as u8,
            damage,
            slow_pct,
            slow_ticks,
            bounce_aoe,
            scepter_jinada,
            damage_amp_bp: amp,
            blockable: true,
            reflected,
            bounces_left: MAX_SHURIKEN_BOUNCES,
            hit: Vec::new(),
        });
        true
    }

    /// W — Jinada manual cast: orb-empowered melee attack dealing bonus physical damage and
    /// stealing unreliable gold from enemy heroes.
    pub(crate) fn cast_jinada(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let valid_target = self.kind.get(on).is_some_and(|&k| {
            let d = kind_def(k);
            d.struck_by_area_spells || d.structure
        });
        let reach = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |s| s.attack_range)
            + rules::units(rules::CAST_RANGE_MOTION_BUFFER);
        let enemy = self
            .team
            .get(caster)
            .is_some_and(|t| self.team.get(on) != Some(t));
        let ok = self.attack_ready(caster)
            && self.alive(caster)
            && !self.disarmed(caster)
            && !self.broken(caster)
            && enemy
            && self.can_see_of(caster, on)
            && valid_target
            && self.within_reach(caster, on, reach);
        if ok {
            self.set_orb_attack_cooldown(caster);
            self.launch_orb_attack(
                caster,
                on,
                HitEffect::BountyHunterStrike {
                    jinada_level: Some(level as u8),
                    wind_walk_stun_ticks: 0,
                },
            );
        }
        ok
    }

    /// Consumes Jinada cooldown on a normal swing if autocast is enabled (or passive-ready),
    /// off cooldown, not broken, and targeting a valid enemy.
    pub(crate) fn maybe_consume_jinada(&mut self, by: Entity, on: Entity) -> HitEffect {
        let lvl = self.carried_level(by, Ab::JINADA);
        if lvl == 0
            || self.wears_illusion(by)
            || self.broken(by)
            || !self
                .team
                .get(by)
                .is_some_and(|t| self.team.get(on) != Some(t))
            || !self.ability_auto_cast(by, Ab::JINADA)
        {
            return HitEffect::None;
        }
        let valid_target = self.kind.get(on).is_some_and(|&k| {
            let d = kind_def(k);
            d.struck_by_area_spells || d.structure
        });
        if !valid_target {
            return HitEffect::None;
        }
        let ready = self.abilities.get(by).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::JINADA && s.cooldown == 0)
        });
        if !ready {
            return HitEffect::None;
        }
        let cd = if self.wtf {
            0
        } else {
            self.ability_cooldown(by, Ab::JINADA, lvl)
        };
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::JINADA)
        {
            slot.cooldown = cd;
        }
        HitEffect::BountyHunterStrike {
            jinada_level: Some(lvl - 1),
            wind_walk_stun_ticks: 0,
        }
    }

    /// Applies Jinada bonus physical damage and unreliable gold steal (used both on attack hit
    /// and on Scepter Shuriken Toss impact).
    pub(crate) fn apply_jinada_hit(&mut self, by: Entity, on: Entity, level: usize) {
        if !self.alive(on) || self.broken(by) {
            return;
        }
        let bonus_dmg = self.ab_int(by, JINADA_DATA, "bonus_damage", level);
        if bonus_dmg > 0 {
            let amp = self.outgoing_damage_amp_bp(Some(by), Dk::Physical);
            let mut hit = Hit::spell(
                Some(by),
                Some(Inflictor::Ability(Ab::JINADA)),
                on,
                bonus_dmg,
                Dk::Physical,
                amp,
            );
            hit.spell = false;
            hit.pierces_immunity = true;
            self.hits.push_back(hit);
        }
        if !self.is_real_hero(on) {
            return;
        }
        let base_steal = self.ab_int(by, JINADA_DATA, "gold_steal", level).max(0);
        let extra_milli = self.track_gold_steal_milli(on);
        let total_steal =
            base_steal + (i64::from(base_steal) * i64::from(extra_milli) / 1000) as i32;
        if total_steal <= 0 {
            return;
        }
        let (Some(victim_seat), Some(thief_seat)) = (self.seat_of(on), self.seat_of(by)) else {
            return;
        };
        let stolen = total_steal.min(self.seats[victim_seat].unreliable_gold());
        if stolen > 0 {
            self.seats[victim_seat].spend_gold(stolen);
            self.seats[victim_seat].net_worth -= stolen;
            self.seats[thief_seat].earn_gold(stolen, GoldPool::Unreliable);
        }
    }

    fn track_gold_steal_milli(&self, victim: Entity) -> i32 {
        let Some(mods) = self.modifiers.get(victim) else {
            return 0;
        };
        let Some(tracker) = mods
            .active()
            .find(|h| h.kind.effect_id() == Ef::BOUNTY_HUNTER_TRACK)
            .and_then(|h| h.source)
        else {
            return 0;
        };
        let track_lvl = usize::from(self.carried_level(tracker, Ab::TRACK).max(1) - 1);
        self.ab_val(tracker, TRACK_DATA, "gold_steal", track_lvl).0
    }

    /// Hooks into `land_strikes`: applies Jinada and/or Shadow Walk invis-break stun on landed hit
    /// (so missed/evaded attacks do not stun).
    pub(crate) fn on_attack_landed_bounty_hunter(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::BountyHunterStrike {
            jinada_level,
            wind_walk_stun_ticks,
        } = fx
        {
            if let Some(level) = jinada_level {
                self.apply_jinada_hit(by, on, usize::from(level));
            }
            if wind_walk_stun_ticks > 0
                && self.alive(on)
                && !self.structure(on)
                && self.kind.get(on) != Some(&UnitKind::Ward)
                && !self.is_debuff_immune(on)
                && !self.is_spell_blocked(on, false)
            {
                self.apply_ability_mod(
                    on,
                    Mk::Control {
                        control: Control::Stun,
                        effect: Ef::STUNNED,
                    },
                    Some(by),
                    Ab::SHADOW_WALK,
                    Some(u32::from(wind_walk_stun_ticks)),
                );
                self.refresh_stats_of(on);
            }
        }
    }

    /// E — Shadow Walk: enters invisibility after `fade_time` with phased movement, bonus MS,
    /// L15 damage reduction, and stun when breaking invisibility with an attack.
    pub(crate) fn cast_shadow_walk(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let fade_ticks = self
            .ab_ticks(caster, WIND_WALK_DATA, "fade_time", level)
            .min(u32::from(u16::MAX)) as u16;
        self.grant_wind_walk(caster, caster, level, fade_ticks, Ab::SHADOW_WALK);
        true
    }

    /// Shard — Friendly Shadow (`bounty_hunter_wind_walk_ally`): grants Shadow Walk to an allied
    /// hero (using `validate_unit_cast` plus explicit friendly-hero check).
    pub(crate) fn cast_friendly_shadow(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(
            caster,
            Ab::FRIENDLY_SHADOW,
            target,
            Some(WIND_WALK_ALLY_DATA.cast_range[0]),
            false,
        ) else {
            return false;
        };
        let on = uc.target;
        if self.team.get(on) != self.team.get(caster) || !self.is_hero(on) {
            return false;
        }
        let ww_level = usize::from(self.carried_level(caster, Ab::SHADOW_WALK).max(1) - 1);
        let fade_ticks = self
            .ab_ticks(caster, WIND_WALK_ALLY_DATA, "fade_time", 0)
            .min(u32::from(u16::MAX)) as u16;
        self.grant_wind_walk(caster, on, ww_level, fade_ticks, Ab::FRIENDLY_SHADOW);
        true
    }

    fn grant_wind_walk(
        &mut self,
        caster: Entity,
        target: Entity,
        ww_level: usize,
        fade_ticks: u16,
        ability: Ab,
    ) {
        let dur = self
            .ab_ticks(caster, WIND_WALK_DATA, "duration", ww_level)
            .max(1);
        let ms_pct = self
            .ab_int(caster, WIND_WALK_DATA, "bonus_move_speed_pct", ww_level)
            .clamp(0, 200) as i16;
        let dr_pct = self
            .ab_int(caster, WIND_WALK_DATA, "damage_reduction_pct", ww_level)
            .clamp(0, 100) as i16;
        let stun_ticks = self.ab_ticks(caster, WIND_WALK_DATA, "stun_duration", ww_level);
        let faded = fade_ticks == 0;
        let (flags, delta) = if faded {
            (
                ModFlags::INVISIBLE.and(ModFlags::PHASED),
                StatDelta {
                    move_speed_pct: ms_pct,
                    incoming_damage_pct: -dr_pct,
                    ..StatDelta::ZERO
                },
            )
        } else {
            (ModFlags::NONE, StatDelta::ZERO)
        };
        self.apply_ability_mod(
            target,
            Mk::StatMod {
                effect: Ef::BOUNTY_HUNTER_WIND_WALK,
                dispel: CoreDispel::No,
                stackable: false,
                delta,
                flags,
            },
            Some(caster),
            ability,
            Some(dur),
        );
        self.bounty_hunter.wind_walks.retain(|w| w.unit != target);
        if self.bounty_hunter.wind_walks.len() >= MAX_WIND_WALKS {
            self.bounty_hunter.wind_walks.remove(0);
        }
        self.bounty_hunter.wind_walks.push(WindWalkState {
            unit: target,
            caster,
            fade_left: fade_ticks,
            faded,
            move_speed_pct: ms_pct,
            damage_reduction_pct: dr_pct,
            stun_ticks,
        });
        self.refresh_stats_of(target);
    }

    /// Consumes Shadow Walk when `attacker` launches an attack; returns stun ticks to apply on
    /// attack land if `attacker` had already faded (so evaded/missed attacks do not stun).
    pub(crate) fn consume_wind_walk_on_attack(&mut self, attacker: Entity) -> u16 {
        let Some(pos) = self
            .bounty_hunter
            .wind_walks
            .iter()
            .position(|w| w.unit == attacker)
        else {
            return 0;
        };
        let state = self.bounty_hunter.wind_walks.remove(pos);
        if self.remove_modifiers_where(attacker, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::BOUNTY_HUNTER_WIND_WALK
        }) > 0
        {
            self.refresh_stats_of(attacker);
        }
        if state.faded {
            state.stun_ticks.min(u32::from(u16::MAX)) as u16
        } else {
            0
        }
    }

    /// Breaks faded Shadow Walk when `unit` casts another ability or item.
    pub(crate) fn reveal_wind_walk(&mut self, unit: Entity) {
        let Some(pos) = self
            .bounty_hunter
            .wind_walks
            .iter()
            .position(|w| w.unit == unit && w.faded)
        else {
            return;
        };
        self.bounty_hunter.wind_walks.remove(pos);
        if self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::BOUNTY_HUNTER_WIND_WALK
        }) > 0
        {
            self.refresh_stats_of(unit);
        }
    }

    /// R — Track: pierces debuff immunity, grants vision + True Sight, amplifies incoming damage
    /// on the target, increases Jinada gold steal, and pays bonus Track gold on kill.
    pub(crate) fn cast_track(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::TRACK, target, None, true) else {
            return false;
        };
        let on = uc.target;
        if !self.is_hero(on) {
            return false;
        }
        let reflecting = self.item_wave_c.reflecting;
        if !self.resolve_unit_spell_target(caster, on, Ab::TRACK, reflecting) {
            return true;
        }
        let dur = self.ab_ticks(caster, TRACK_DATA, "duration", level).max(1);
        let dmg_amp = self
            .ab_int(caster, TRACK_DATA, "target_damage_amp", level)
            .clamp(0, 200) as i16;
        self.apply_ability_mod(
            on,
            Mk::StatMod {
                effect: Ef::BOUNTY_HUNTER_TRACK,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    incoming_damage_pct: dmg_amp,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::REVEALED,
            },
            Some(caster),
            Ab::TRACK,
            Some(dur),
        );
        self.refresh_stats_of(on);
        true
    }

    /// Pays Track bonus gold when a Tracked enemy hero dies (not denied), and Big Game Hunter
    /// +20% kill/assist gold bonus to carriers of `BIG_GAME_HUNTER`.
    pub(crate) fn award_bounty_hunter_kill_bonuses(
        &mut self,
        fallen: Entity,
        at: Vec2,
        before_gold: &[i32],
    ) {
        self.pay_big_game_hunter(fallen, before_gold);
        self.pay_track_gold(fallen, at);
    }

    fn pay_big_game_hunter(&mut self, fallen: Entity, before_gold: &[i32]) {
        let fallen_team = self.team.get(fallen).copied();
        let is_big_game = self.seat_of(fallen).is_some_and(|fallen_idx| {
            let fallen_nw = self.owned_net_worth(&self.seats[fallen_idx]);
            let strictly_richer = self
                .seats
                .iter()
                .filter(|s| Some(s.team) == fallen_team && self.owned_net_worth(s) > fallen_nw)
                .count();
            strictly_richer < 3
        });
        if is_big_game {
            for idx in 0..self.seats.len() {
                if Some(self.seats[idx].team) == fallen_team {
                    continue;
                }
                let Some(hero) = self.seats[idx].unit else {
                    continue;
                };
                if self.carried_level(hero, Ab::BIG_GAME_HUNTER) == 0 || self.broken(hero) {
                    continue;
                }
                let earned = self.seats[idx].gold - before_gold.get(idx).copied().unwrap_or(0);
                if earned <= 0 {
                    continue;
                }
                let pct = self
                    .ab_int(
                        hero,
                        BIG_GAME_HUNTER_DATA,
                        "kill_assist_gold_bonus_percent",
                        0,
                    )
                    .max(0);
                let bonus = (i64::from(earned) * i64::from(pct) / 100) as i32;
                if bonus > 0 {
                    self.seats[idx].earn_gold(bonus, GoldPool::Unreliable);
                }
            }
        }
    }

    fn pay_track_gold(&mut self, fallen: Entity, at: Vec2) {
        let fallen_team = self.team.get(fallen).copied();
        let tracker = self.modifiers.get(fallen).and_then(|mods| {
            mods.active()
                .find(|h| h.kind.effect_id() == Ef::BOUNTY_HUNTER_TRACK)
                .and_then(|h| h.source)
        });
        let Some(tracker) = tracker else {
            return;
        };
        let Some(tracker_team) = self.team.get(tracker).copied() else {
            return;
        };
        if Some(tracker_team) == fallen_team {
            return;
        }
        let track_lvl = usize::from(self.carried_level(tracker, Ab::TRACK).max(1) - 1);
        let gold_self = self
            .ab_int(tracker, TRACK_DATA, "bonus_gold_self", track_lvl)
            .max(0);
        let gold_ally = self
            .ab_int(tracker, TRACK_DATA, "bonus_gold", track_lvl)
            .max(0);
        let radius = self.widened_of(
            tracker,
            self.ab_int(tracker, TRACK_DATA, "bonus_gold_radius", track_lvl),
        );
        let tracker_seat = self.seat_of(tracker);
        if let Some(ts) = tracker_seat
            && gold_self > 0
        {
            self.seats[ts].earn_gold(gold_self, GoldPool::Unreliable);
        }
        if gold_ally > 0 {
            for idx in 0..self.seats.len() {
                if Some(idx) == tracker_seat || self.seats[idx].team != tracker_team {
                    continue;
                }
                let near = self.seats[idx].unit.is_some_and(|u| {
                    self.alive(u) && self.pos(u).is_some_and(|p| p.within(at, radius))
                });
                if near {
                    self.seats[idx].earn_gold(gold_ally, GoldPool::Unreliable);
                }
            }
        }
    }

    /// Per-tick Bounty Hunter update: advances Shuriken Toss flights/bounces and Shadow Walk fade.
    pub(crate) fn tick_bounty_hunter(&mut self) {
        self.tick_wind_walks();
        self.tick_shurikens();
    }

    fn tick_wind_walks(&mut self) {
        if self.bounty_hunter.wind_walks.is_empty() {
            return;
        }
        let states = std::mem::take(&mut self.bounty_hunter.wind_walks);
        let mut kept = Vec::with_capacity(states.len());
        for mut w in states {
            if !self.alive(w.unit) || !self.has_effect(w.unit, Ef::BOUNTY_HUNTER_WIND_WALK) {
                continue;
            }
            if !w.faded {
                if w.fade_left <= 1 {
                    w.fade_left = 0;
                    w.faded = true;
                    if let Some(mods) = self.modifiers.get_mut(w.unit) {
                        for m in &mut mods.0 {
                            if let Mk::StatMod {
                                effect,
                                delta,
                                flags,
                                ..
                            } = &mut m.kind
                                && *effect == Ef::BOUNTY_HUNTER_WIND_WALK
                            {
                                *flags = ModFlags::INVISIBLE.and(ModFlags::PHASED);
                                *delta = StatDelta {
                                    move_speed_pct: w.move_speed_pct,
                                    incoming_damage_pct: -w.damage_reduction_pct,
                                    ..StatDelta::ZERO
                                };
                            }
                        }
                    }
                    self.refresh_stats_of(w.unit);
                } else {
                    w.fade_left -= 1;
                }
            }
            kept.push(w);
        }
        self.bounty_hunter.wind_walks = kept;
    }

    fn tick_shurikens(&mut self) {
        if self.bounty_hunter.shurikens.is_empty() {
            return;
        }
        let flights = std::mem::take(&mut self.bounty_hunter.shurikens);
        let mut kept = Vec::with_capacity(flights.len());
        for mut f in flights {
            if self.alive(f.target)
                && let Some(p) = self.pos(f.target)
            {
                f.last_pos = p;
            }
            f.pos = move_towards(f.pos, f.last_pos, f.speed_per_tick);
            if f.pos != f.last_pos {
                kept.push(f);
                continue;
            }
            let target = f.target;
            if self.alive(target)
                && !self
                    .stats
                    .get(target)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
            {
                if f.blockable
                    && !self.resolve_unit_spell_target(
                        f.owner,
                        target,
                        Ab::SHURIKEN_TOSS,
                        f.reflected,
                    )
                {
                    continue;
                }
                if f.damage > 0 {
                    self.push_spell_hit(
                        Some(f.owner),
                        Ab::SHURIKEN_TOSS,
                        target,
                        f.damage,
                        Dk::Magical,
                        f.damage_amp_bp,
                    );
                }
                if f.slow_ticks > 0
                    && f.slow_pct > 0
                    && self.alive(target)
                    && !self.is_debuff_immune(target)
                {
                    self.apply_ability_mod(
                        target,
                        Mk::StatMod {
                            effect: Ef::BOUNTY_HUNTER_WIND_WALK_SLOW,
                            dispel: CoreDispel::Basic,
                            stackable: false,
                            delta: StatDelta {
                                move_speed_pct: -f.slow_pct,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                        },
                        Some(f.owner),
                        Ab::SHURIKEN_TOSS,
                        Some(f.slow_ticks),
                    );
                    self.refresh_stats_of(target);
                }
                if f.scepter_jinada && self.alive(target) && self.entities.contains(f.owner) {
                    let j_lvl = usize::from(self.carried_level(f.owner, Ab::JINADA).max(1) - 1);
                    self.apply_jinada_hit(f.owner, target, j_lvl);
                }
            }

            f.hit.push(target);
            if f.bounces_left > 0 && f.bounce_aoe > 0 {
                let reach = rules::units(f.bounce_aoe);
                let next_target = self
                    .entities
                    .iter()
                    .filter(|&e| {
                        !f.hit.contains(&e)
                            && self.valid_area_enemy(f.team, e, true)
                            && self.has_effect(e, Ef::BOUNTY_HUNTER_TRACK)
                            && self.pos(e).is_some_and(|p| p.within(f.last_pos, reach))
                    })
                    .min_by_key(|&e| {
                        let d2 = self
                            .pos(e)
                            .map_or(i64::MAX, |p| p.distance_squared(f.last_pos));
                        (d2, e.index().0)
                    });
                if let Some(next) = next_target {
                    let next_pos = self.pos(next).unwrap_or(f.last_pos);
                    f.target = next;
                    f.pos = f.last_pos;
                    f.last_pos = next_pos;
                    f.blockable = false;
                    f.bounces_left -= 1;
                    kept.push(f);
                }
            }
        }
        self.bounty_hunter.shurikens = kept;
    }

    pub(crate) fn teardown_bounty_hunter(&mut self, entity: Entity, full: bool) {
        self.bounty_hunter.wind_walks.retain(|w| w.unit != entity);
        if full {
            self.bounty_hunter.shurikens.retain(|s| s.owner != entity);
            self.bounty_hunter.wind_walks.retain(|w| w.caster != entity);
            let all = self.take_entity_snapshot();
            for unit in all.iter().copied() {
                let removed = self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
                    h.source == Some(entity)
                        && matches!(
                            h.kind.effect_id(),
                            Ef::BOUNTY_HUNTER_TRACK | Ef::BOUNTY_HUNTER_WIND_WALK
                        )
                });
                if removed > 0 {
                    self.refresh_stats_of(unit);
                }
            }
            self.recycle_entity_snapshot(all);
        }
    }
}
