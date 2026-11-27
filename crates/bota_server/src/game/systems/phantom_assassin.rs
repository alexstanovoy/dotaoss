//! Phantom Assassin: Stifling Dagger, Phantom Strike, Immaterial, Coup de Grace, Blur, and Fan of Knives.

use bota_core::rules::{self, units};
use bota_core::{
    Dispel, ModFlags as Fl, ModifierKind as Mk, Odds, StatDelta as Sd, ability_def, facing_towards,
    move_towards,
};
use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    AbilityChargeSlot, CooldownAdjust, Hit, PseudoRandom, Purpose, RemovalReason as Rm,
    TrackingProjectile, UnitOrder, World, wire_id,
};

use super::strike::{Boost, InstantAttackSpec};
use bota_core::heroes::phantom_assassin::data::{
    PHANTOM_ASSASSIN_BLUR_V as BLUR_V, PHANTOM_ASSASSIN_COUP_DE_GRACE_V as COUP_V,
    PHANTOM_ASSASSIN_FAN_OF_KNIVES_V as FAN_V, PHANTOM_ASSASSIN_PHANTOM_STRIKE_V as STRIKE_V,
    PHANTOM_ASSASSIN_STIFLING_DAGGER_V as DAGGER_V,
};

const fn smod(effect: Ef, dispel: Dispel, delta: Sd, flags: Fl) -> Mk {
    Mk::StatMod {
        effect,
        dispel,
        stackable: false,
        delta,
        flags,
    }
}

impl World {
    fn spawn_dagger(&mut self, c: Entity, on: Entity, spd: i32, blockable: bool) {
        self.spawn_spell_projectile(
            c,
            on,
            Ab::STIFLING_DAGGER,
            spd,
            true,
            0,
            DamageKind::Physical,
            0,
            None,
            0,
            0,
            false,
            blockable,
        );
    }

    pub(crate) fn cast_stifling_dagger(&mut self, c: Entity, lvl: usize, t: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(c, Ab::STIFLING_DAGGER, t, None, false) else {
            return false;
        };
        let spd = self.lv_int(c, &DAGGER_V.dagger_speed, lvl);
        self.spawn_dagger(c, uc.target, spd, true);
        let extra = self.lv_int(c, &DAGGER_V.extra_daggers, lvl);
        if extra > 0 {
            let base_r = self.ability_cast_range(c, Ab::STIFLING_DAGGER, (lvl + 1) as u8, false);
            let r = self.reach_of(c, base_r);
            let mut others: Vec<(bool, i64, Entity)> = self
                .enemy_area_targets(c, uc.from, r, true)
                .into_iter()
                .filter(|&e| e != uc.target && self.can_see_of(c, e))
                .filter_map(|e| {
                    let d2 = self.pos(e)?.distance_squared(uc.from);
                    Some((self.kind.get(e) != Some(&UnitKind::Hero), d2, e))
                })
                .collect();
            others.sort();
            for (_, _, o) in others.into_iter().take(extra as usize) {
                self.spawn_dagger(c, o, spd, false);
            }
        }
        true
    }

    pub(crate) fn stifling_dagger_impact(&mut self, proj: TrackingProjectile) {
        let (owner, on) = (proj.owner, proj.target);
        if !self.alive(on)
            || self.is_out_of_world(on)
            || self.stats.get(on).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        if let Some(side) = self.team.get(owner).copied() {
            self.add_ground_fow_viewer(side, proj.last_pos, 400, 100);
        }
        let lvl = usize::from(self.carried_level(owner, Ab::STIFLING_DAGGER).max(1) - 1);
        if !self.is_spell_blocked(on, false)
            && !self.is_debuff_immune(on)
            && !self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            let slow = self.lv_int(owner, &DAGGER_V.move_slow, lvl) as i16;
            let dur = self.lv_ticks(owner, &DAGGER_V.duration, lvl);
            if dur > 0 {
                let d = Sd {
                    move_speed_pct: slow,
                    ..Sd::ZERO
                };
                let kind = smod(Ef::STIFLING_DAGGER_SLOW, Dispel::Basic, d, Fl::NONE);
                self.apply_ability_mod(on, kind, Some(owner), Ab::STIFLING_DAGGER, Some(dur));
                self.refresh_stats_of(on);
            }
        }
        let factor = (100 + self.lv_int(owner, &DAGGER_V.attack_factor, lvl)).max(0);
        let base_dmg = self.lv_int(owner, &DAGGER_V.base_damage, lvl);
        let scaled = self.stats.get(owner).map_or(0, |s| s.damage) * factor / 100;
        self.perform_instant_attack(InstantAttackSpec {
            is_dagger: true,
            damage_override: Some(scaled),
            bonus_flat_damage: base_dmg,
            reveal_attacker: false,
            ..InstantAttackSpec::with_procs(owner, on)
        });
    }

    fn ps_params(&self, unit: Entity, lvl: usize) -> (u8, u32) {
        let max_c = self.lv_int(unit, &STRIKE_V.ability_charges, lvl).max(1) as u8;
        let base = self.lv_ticks(unit, &STRIKE_V.ability_charge_restore_time, lvl);
        (max_c, self.cooldown_after_rate(unit, base).max(1))
    }

    fn ps_charge_mut(&mut self, unit: Entity) -> Option<&mut AbilityChargeSlot> {
        self.death_prophet
            .charges
            .iter_mut()
            .find(|s| s.owner == unit && s.ability == Ab::PHANTOM_STRIKE)
    }

    fn ps_slot_cd(&self, unit: Entity) -> u32 {
        if self.wtf {
            return 0;
        }
        self.death_prophet
            .charges
            .iter()
            .find(|s| s.owner == unit && s.ability == Ab::PHANTOM_STRIKE)
            .map_or(0, |s| if s.charges == 0 { s.recharge_left } else { 0 })
    }

    fn set_pa_slot_cd(&mut self, unit: Entity, id: Ab, cd: u32) {
        if let Some(b) = self.abilities.get_mut(unit)
            && let Some(s) = b.slots.iter_mut().find(|s| s.id == id)
        {
            s.cooldown = cd;
        }
    }

    pub(crate) fn spend_blocked_phantom_strike(&mut self, c: Entity) -> Option<CooldownAdjust> {
        if self.item_wave_c.reflecting {
            return Some(CooldownAdjust::None);
        }
        let lvl = usize::from(self.carried_level(c, Ab::PHANTOM_STRIKE).max(1) - 1);
        let (max_c, restore) = self.ps_params(c, lvl);
        if !self.wtf
            && self
                .death_prophet
                .spend_charge(c, Ab::PHANTOM_STRIKE, max_c, restore)
                .is_none()
        {
            return None;
        }
        Some(CooldownAdjust::Set(self.ps_slot_cd(c)))
    }

    pub(crate) fn cast_phantom_strike(
        &mut self,
        c: Entity,
        lvl: usize,
        t: Target,
    ) -> Option<CooldownAdjust> {
        if !self.wtf
            && !self.item_wave_c.reflecting
            && self.ps_charge_mut(c).is_some_and(|s| s.charges == 0)
        {
            return None;
        }
        let range = self.ability_cast_range(c, Ab::PHANTOM_STRIKE, (lvl + 1) as u8, false);
        let (on, ally) =
            self.resolve_ability_unit_target(c, Ab::PHANTOM_STRIKE, t, Some(range), true)?;
        if on == c {
            return None;
        }
        let adjust = self.spend_blocked_phantom_strike(c)?;
        let (from, tpos) = (self.pos(c)?, self.pos(on)?);
        let offset = move_towards(tpos, from, units(50));
        let dest = if self.clearance.walkable(offset) {
            offset
        } else {
            tpos
        };
        if let Some(tf) = self.transform.get_mut(c) {
            tf.pos = dest;
            if dest != tpos {
                tf.facing = facing_towards(dest, tpos);
            }
        }
        if !ally {
            let dur = self.lv_ticks(c, &STRIKE_V.duration, lvl);
            let d = Sd {
                attack_speed: self.lv_int(c, &STRIKE_V.bonus_attack_speed, lvl) as i16,
                ..Sd::ZERO
            };
            let kind = smod(Ef::PHANTOM_STRIKE, Dispel::Basic, d, Fl::NONE);
            self.apply_ability_mod(c, kind, Some(c), Ab::PHANTOM_STRIKE, Some(dur));
            self.refresh_stats_of(c);
            self.set_order(
                c,
                UnitOrder::Attack {
                    target: on,
                    last_seen: tpos,
                },
            );
            self.set_target(c, on);
        } else {
            self.target.remove(c);
        }
        Some(adjust)
    }

    pub(crate) fn cast_blur(&mut self, c: Entity, _lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        self.disjoint(c);
        let dur = self.lv_ticks(c, &BLUR_V.duration, 0);
        let d = Sd {
            move_speed_pct: (self.lv(c, &BLUR_V.active_movespeed_bonus, 0).0 / 1000) as i16,
            ..Sd::ZERO
        };
        let active = smod(Ef::BLUR_ACTIVE, Dispel::No, d, Fl::INVISIBLE);
        let blurred = smod(Ef::BLURRED, Dispel::No, Sd::ZERO, Fl::INVISIBLE);
        self.apply_ability_mod(c, active, Some(c), Ab::BLUR, Some(dur));
        self.apply_ability_mod(c, blurred, Some(c), Ab::BLUR, None);
        self.refresh_stats_of(c);
        true
    }

    pub(crate) fn break_blur(&mut self, unit: Entity) {
        let n = self.remove_modifiers_where(unit, Rm::Consumed, |h| {
            matches!(h.kind.effect_id(), Ef::BLUR_ACTIVE | Ef::BLURRED)
        });
        if n > 0 {
            self.refresh_stats_of(unit);
        }
    }

    pub(crate) fn cast_fan_of_knives(&mut self, c: Entity, _lvl: usize) -> bool {
        if !self.alive(c) || (!self.has_shard(c) && !self.has_scepter(c)) {
            return false;
        }
        let Some(center) = self.pos(c) else {
            return false;
        };
        let radius = self.lv_int(c, &FAN_V.radius, 0);
        let pct_init = i64::from(self.lv_int(c, &FAN_V.pct_health_damage_initial, 0));
        let pct_dot = i64::from(self.lv_int(c, &FAN_V.pct_health_damage, 0));
        let degen = self.lv_int(c, &FAN_V.degen, 0) as i16;
        let dur = self.lv_ticks(c, &FAN_V.duration, 0);
        let amp = self.outgoing_spell_amp_bp(Some(c), DamageKind::Physical);
        for enemy in self.enemy_area_targets(c, center, radius, true) {
            let max_hp = self
                .stats
                .get(enemy)
                .map_or(0, |s| s.max_hp.to_int().max(0));
            let dmg = (i64::from(max_hp) * pct_init / 100) as i32;
            if dmg > 0 {
                let inf = Some(Inflictor::Ability(Ab::FAN_OF_KNIVES));
                let mut hit = Hit::spell(Some(c), inf, enemy, dmg, DamageKind::Physical, amp);
                hit.pierces_immunity = true;
                self.hits.push_back(hit);
            }
            if dur > 0 {
                let dot_dmg = (i64::from(max_hp) * pct_dot / 100) as i32;
                let debuff = Mk::Periodic {
                    effect: Ef::FAN_OF_KNIVES,
                    dispel: Dispel::No,
                    interval_ticks: rules::TICKS_PER_SECOND as u16,
                    amount: dot_dmg,
                    kind: DamageKind::Physical,
                    is_heal: false,
                    lethal: true,
                    since: self.tick,
                    delta: Sd {
                        heal_amp_pct: degen,
                        ..Sd::ZERO
                    },
                    flags: Fl::BROKEN,
                };
                self.apply_ability_mod(enemy, debuff, Some(c), Ab::FAN_OF_KNIVES, Some(dur));
                self.refresh_stats_of(enemy);
            }
        }
        true
    }

    pub(crate) fn apply_coup_de_grace(
        &mut self,
        atk: Entity,
        on: Entity,
        dagger: bool,
        boost: &mut Boost,
    ) {
        let lvl = self.carried_level(atk, Ab::COUP_DE_GRACE);
        if lvl == 0
            || self.broken(atk)
            || !self.foes(atk, on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
        {
            return;
        }
        let idx = usize::from(lvl - 1);
        let src = self.illusion.get(atk).map_or(atk, |i| i.owner());
        if self.has_effect(atk, Ef::MARK_OF_DEATH) {
            let crit_bonus = self.lv_int(src, &COUP_V.crit_bonus, idx);
            if crit_bonus >= boost.crit_pct {
                self.remove_modifiers_where(atk, Rm::Consumed, |h| {
                    h.kind.effect_id() == Ef::MARK_OF_DEATH
                });
                boost.crit_pct = crit_bonus;
                boost.critical = true;
                return;
            }
        }
        let chance = if dagger {
            &COUP_V.dagger_crit_chance
        } else {
            &COUP_V.crit_chance
        };
        let chance_pct = self.lv_int(src, chance, idx).clamp(0, 100) as u8;
        let odds = self.fortune_proc_odds(atk, on, Odds::percent(chance_pct));
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(atk, Default::default);
        let prd = bank.crit.at(3, || {
            PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(atk), 3))
        });
        if prd.roll(odds) {
            let dur = self.lv_ticks(src, &COUP_V.duration, idx);
            if dur > 0 {
                let mark = smod(Ef::MARK_OF_DEATH, Dispel::No, Sd::ZERO, Fl::NONE);
                self.apply_ability_mod(atk, mark, Some(atk), Ab::COUP_DE_GRACE, Some(dur));
            }
        }
    }

    pub(crate) fn on_hero_death_phantom_assassin(
        &mut self,
        fallen: Entity,
        killer: Option<Entity>,
    ) {
        if !self.is_real_hero(fallen) {
            return;
        }
        let Some(pa) = killer.filter(|&k| self.alive(k) && self.foes(k, fallen)) else {
            return;
        };
        if self.carried_level(pa, Ab::BLUR) == 0 {
            return;
        }
        let ps_lvl = self.carried_level(pa, Ab::PHANTOM_STRIKE);
        if self.has_scepter(pa) {
            if let Some(book) = self.abilities.get_mut(pa) {
                for s in &mut book.slots {
                    if !ability_def(s.id).is_some_and(|d| d.ultimate) {
                        s.cooldown = 0;
                    }
                }
            }
            if ps_lvl > 0 {
                let (max_c, _) = self.ps_params(pa, usize::from(ps_lvl - 1));
                if let Some(s) = self.ps_charge_mut(pa) {
                    s.charges = max_c;
                    s.recharge_left = 0;
                }
            }
        } else if self.has_shard(pa) {
            let refund = self.lv_int(pa, &BLUR_V.cooldown_refund_pct, 0);
            if refund <= 0 {
                return;
            }
            let slots: Vec<(Ab, u8)> = self
                .abilities
                .get(pa)
                .map(|b| b.slots.iter().map(|s| (s.id, s.level)).collect())
                .unwrap_or_default();
            for (id, level) in slots {
                if level > 0 {
                    let cut = (u64::from(self.ability_cooldown(pa, id, level)) * refund as u64
                        / 100) as u32;
                    if let Some(b) = self.abilities.get_mut(pa)
                        && let Some(s) = b.slots.iter_mut().find(|s| s.id == id)
                    {
                        s.cooldown = s.cooldown.saturating_sub(cut);
                    }
                }
            }
            if ps_lvl > 0 {
                let (max_c, restore) = self.ps_params(pa, usize::from(ps_lvl - 1));
                let cut = (u64::from(restore) * refund as u64 / 100) as u32;
                if let Some(s) = self.ps_charge_mut(pa)
                    && s.charges < max_c
                {
                    if s.recharge_left <= cut {
                        s.charges = (s.charges + 1).min(max_c);
                        s.recharge_left = if s.charges < max_c { restore } else { 0 };
                    } else {
                        s.recharge_left -= cut;
                    }
                }
                let new_cd = self.ps_slot_cd(pa);
                self.set_pa_slot_cd(pa, Ab::PHANTOM_STRIKE, new_cd);
            }
        }
    }

    fn enemy_breaks_blur(&self, side: Team, at: Vec2, range: Fixed) -> bool {
        self.entities.iter().any(|e| {
            let Some(&t) = self.team.get(e) else {
                return false;
            };
            if t == side || t == Team::Neutral || !self.alive(e) {
                return false;
            }
            let brk = self.is_real_hero(e)
                || matches!(
                    self.kind.get(e),
                    Some(UnitKind::Tower | UnitKind::Ancient | UnitKind::Fountain)
                );
            brk && self.pos(e).is_some_and(|p| p.within(at, range))
        })
    }

    pub(crate) fn tick_phantom_assassin(&mut self) {
        for index in 0..self.seats.len() {
            let Some(hero) = self.seats[index].unit else {
                continue;
            };
            let ps_lvl = self.carried_level(hero, Ab::PHANTOM_STRIKE);
            if ps_lvl > 0 {
                let (max_c, restore) = self.ps_params(hero, usize::from(ps_lvl - 1));
                if self
                    .death_prophet
                    .tick_charge(hero, Ab::PHANTOM_STRIKE, max_c, restore)
                {
                    self.set_pa_slot_cd(hero, Ab::PHANTOM_STRIKE, 0);
                }
            }
            if !self.alive(hero) {
                continue;
            }
            let (has_act, has_blr) = (
                self.has_effect(hero, Ef::BLUR_ACTIVE),
                self.has_effect(hero, Ef::BLURRED),
            );
            if !has_act {
                if has_blr {
                    self.remove_modifiers_where(hero, Rm::Expired, |h| {
                        h.kind.effect_id() == Ef::BLURRED
                    });
                    self.refresh_stats_of(hero);
                }
                continue;
            }
            if !has_blr {
                self.remove_modifiers_where(hero, Rm::Expired, |h| {
                    h.kind.effect_id() == Ef::BLUR_ACTIVE
                });
                self.refresh_stats_of(hero);
                continue;
            }
            let Some(at) = self.pos(hero) else { continue };
            let radius = units(self.lv_int(hero, &BLUR_V.radius, 0));
            let fade = self.lv_ticks(hero, &BLUR_V.fade_duration, 0);
            let near = self.enemy_breaks_blur(self.seats[index].team, at, radius);
            if let Some(mods) = self.modifiers.get_mut(hero)
                && let Some(b) = mods
                    .0
                    .iter_mut()
                    .find(|h| h.kind.effect_id() == Ef::BLURRED)
            {
                if near && b.ticks_left.is_none() {
                    b.ticks_left = Some(fade);
                    b.ticks_total = Some(fade);
                } else if !near && b.ticks_left.is_some() {
                    b.ticks_left = None;
                    b.ticks_total = None;
                }
            }
        }
    }
}
