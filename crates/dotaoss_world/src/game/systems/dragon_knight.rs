//! Dragon Knight (`npc_dota_hero_dragon_knight`):
//! - Q — Breathe Fire (`dragon_knight_breathe_fire`)
//! - W — Dragon Tail (`dragon_knight_dragon_tail`)
//! - E — Wyrm's Wrath (`dragon_knight_wyrms_wrath`)
//! - D (Shard) — Fireball (`dragon_knight_fireball`)
//! - Innate — Dragon Blood (`dragon_knight_dragon_blood`)
//! - R — Elder Dragon Form (`dragon_knight_elder_dragon_form`)

use std::num::NonZeroU32;

use dotaoss_core::heroes::dragon_knight::FIREBALL_ENTRY_BEATS;
use dotaoss_core::{ModFlags, ModifierKind as Mk, rules as r};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Period, Target, UnitKind,
};

use super::cadence::period_of;
use crate::engine::Entity;
use crate::game::{Category, GroundZone, Landed, Modifier, WaveSpell, World, ZoneDef};
use dotaoss_core::heroes::dragon_knight::data::{
    DRAGON_KNIGHT_BREATHE_FIRE_V, DRAGON_KNIGHT_DRAGON_TAIL_V, DRAGON_KNIGHT_ELDER_DRAGON_FORM_V,
    DRAGON_KNIGHT_FIREBALL_V, DRAGON_KNIGHT_WYRMS_WRATH_V,
};

impl World {
    /// Whether `u` is currently transformed by Elder Dragon Form.
    pub(crate) fn has_elder_dragon_form(&self, u: Entity) -> bool {
        self.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::ELDER_DRAGON_FORM)
        })
    }

    /// Effective 0-based Elder Dragon Form level index (`0` = Green, `1` = Red, `2` = Blue,
    /// `3` = Black Dragon with Aghanim's Scepter): the one `u` took the form with for as long as it
    /// holds, whatever becomes of the Scepter, and the one a cast would take now otherwise.
    pub(crate) fn elder_dragon_form_level(&self, u: Entity) -> usize {
        let taken = self.modifiers.get(u).and_then(|worn| {
            let form = worn
                .active()
                .find(|held| held.effect_id() == Ef::ELDER_DRAGON_FORM)?;
            usize::try_from(self.modifiers.cached_radius(form)?).ok()
        });
        taken.unwrap_or_else(|| self.elder_dragon_form_rank(u))
    }

    fn elder_dragon_form_rank(&self, u: Entity) -> usize {
        usize::from(self.carried_level(u, Ab::ELDER_DRAGON_FORM).max(1) - 1).min(3)
    }

    /// Q — Breathe Fire: expanding cone Magical wave that reduces enemy total attack damage.
    pub(crate) fn cast_breathe_fire(&mut self, dk: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(dk, Ab::BREATHE_FIRE, target, None)
        else {
            return false;
        };
        let d = &DRAGON_KNIGHT_BREATHE_FIRE_V;
        let start_r = self.lv_int(dk, &d.start_radius, lvl);
        let end_r = self.lv_int(dk, &d.end_radius, lvl);
        let range = self.lv_int(dk, &d.range, lvl);
        let speed = self.lv_int(dk, &d.speed, lvl).max(1);
        let dmg = self.lv_int(dk, &d.damage, lvl);
        let dur = self.lv_ticks(dk, &d.duration, lvl);
        let debuff = Mk::stat_mod(
            Ef::BREATHE_FIRE_REDUCTION,
            self.laid_stat(Ef::BREATHE_FIRE_REDUCTION, dk, lvl).delta,
            ModFlags::NONE,
        );
        let mut spell = WaveSpell::magical(Ab::BREATHE_FIRE, dmg);
        spell.modifier = Some((debuff, dur));
        self.spawn_spell_wave(
            dk,
            (from, to, side),
            (range, speed),
            (
                self.ability_reach_units(dk, Ab::BREATHE_FIRE, start_r),
                self.ability_reach_units(dk, Ab::BREATHE_FIRE, end_r),
            ),
            spell,
            true,
        );
        true
    }

    /// W — Dragon Tail: instant melee Magical stun, or 500-range homing projectile in Elder Dragon Form.
    pub(crate) fn cast_dragon_tail(&mut self, dk: Entity, lvl: usize, target: Target) -> bool {
        let d = &DRAGON_KNIGHT_DRAGON_TAIL_V;
        let range = self.ability_cast_range(dk, Ab::DRAGON_TAIL, (lvl + 1) as u8, false);
        let Some(uc) = self.validate_unit_cast(dk, Ab::DRAGON_TAIL, target, Some(range), false)
        else {
            return false;
        };
        let dmg = self.lv_int(dk, &d.damage, lvl);
        let stun = self.lv_ticks(dk, &d.stun_duration, lvl);
        let aoe = self.lv_int(dk, &d.aoe, lvl);
        if self.has_elder_dragon_form(dk) {
            let speed = self.lv_int(dk, &d.projectile_speed, lvl).max(1);
            self.spawn_spell_projectile(
                dk,
                uc.target,
                Ab::DRAGON_TAIL,
                speed,
                true,
                dmg,
                Dk::Magical,
                stun as u16,
                None,
                0,
                aoe,
                true, // Immunity admission only. The resolved hit uses the spell’s resistance rule.
                true,
            );
            return true;
        }
        if !self.resolve_unit_spell_target(
            dk,
            uc.target,
            Ab::DRAGON_TAIL,
            self.item_wave_c.reflecting,
        ) {
            return true;
        }
        let mut targets = if aoe > 0 {
            self.enemy_area_targets(dk, uc.to, crate::game::Radius::aoe(aoe), true)
        } else {
            self.area_targets_from([])
        };
        if !targets.contains(&uc.target) {
            targets.push(uc.target);
            targets.rotate_right(1);
        }
        for v in targets {
            self.apply_ability_mod(v, Mk::Stunned, Some(dk), Ab::DRAGON_TAIL, Some(stun));
            self.push_spell_hit(Some(dk), Ab::DRAGON_TAIL, v, dmg, Dk::Magical);
            self.ensure_stats(v);
        }
        true
    }

    /// D (Shard) — Fireball: spawns a burning ground zone with lingering Magical DoT.
    pub(crate) fn cast_fireball(&mut self, dk: Entity, _lvl: usize, target: Target) -> bool {
        if !self.has_shard(dk) {
            return false;
        }
        let Some((_from, to, side)) = self.validate_point_cast(dk, Ab::FIREBALL, target, None)
        else {
            return false;
        };
        let d = &DRAGON_KNIGHT_FIREBALL_V;
        let radius = self.lv_int(dk, &d.radius, 0);
        let dps = self.lv_int(dk, &d.damage, 0);
        let duration = self.lv_ticks(dk, &d.duration, 0);
        let interval = self.lv_ticks(dk, &d.burn_interval, 0).max(1);
        let linger = self.lv_ticks(dk, &d.linger_duration, 0).max(interval);
        // Counted from the tick after the last one the fire stands.
        let linger = NonZeroU32::MIN.saturating_add(linger);
        let tick_dmg = (dps * interval as i32) / r::TICKS_PER_SECOND as i32;
        let burn = Mk::periodic(
            Ef::FIREBALL_BURN,
            period_of(interval),
            tick_dmg,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        );
        let zone = GroundZone {
            damage: tick_dmg * FIREBALL_ENTRY_BEATS,
            affect_enemies: true,
            pierces_bkb: true,
            ..GroundZone::new(dk, side, Ab::FIREBALL, to, radius, duration)
        };
        self.spawn_ground_zone(zone.keeping(ZoneDef {
            debuff: burn,
            linger,
        }));
        true
    }

    /// R — Elder Dragon Form: transforms Dragon Knight into a ranged Elder Dragon for 60s.
    pub(crate) fn cast_elder_dragon_form(&mut self, dk: Entity, _lvl: usize) -> bool {
        if !self.alive(dk) {
            return false;
        }
        let d = &DRAGON_KNIGHT_ELDER_DRAGON_FORM_V;
        let eff_lvl = self.elder_dragon_form_rank(dk);
        let dur = self.lv_ticks(dk, &d.duration, eff_lvl);
        let flying = self.lv_int(dk, &d.flying_movement, eff_lvl) > 0;
        let flags = if flying {
            ModFlags::FREE_PATHING
        } else {
            ModFlags::NONE
        };
        let form = Mk::stat_mod(
            Ef::ELDER_DRAGON_FORM,
            self.laid_stat(Ef::ELDER_DRAGON_FORM, dk, eff_lvl).delta,
            flags,
        );
        self.put_stat_modifier(
            dk,
            Modifier::from_delta(
                form,
                Some(dk),
                Some(Inflictor::Ability(Ab::ELDER_DRAGON_FORM)),
                Some(dur),
            )
            .with_cached_radius(Some(eff_lvl as i32)),
        );
        true
    }

    /// Applies Wyrm's Wrath bonus Magical attack damage and Elder Dragon Form Corrosive Breath,
    /// Ranged Splash, and Frost Breath on landed attacks. An illusion's attack does none of it.
    pub(crate) fn on_attack_landed_dragon_knight(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if self.wears_illusion(by) {
            return;
        }
        let on_kind = self.kind.get(on).copied();
        let is_ward_or_courier =
            on_kind.is_some_and(|k| k == UnitKind::Ward || k == UnitKind::Courier);
        let is_structure = on_kind.is_some_and(|k| dotaoss_core::kind_def(k).structure);
        let wyrm_lvl = self.carried_level(by, Ab::WYRMS_WRATH);
        let wyrm_dmg = if wyrm_lvl > 0
            && self.passive_active(by, Ab::WYRMS_WRATH)
            && !is_structure
            && !is_ward_or_courier
        {
            let idx = usize::from(wyrm_lvl - 1).min(3);
            self.lv_int(by, &DRAGON_KNIGHT_WYRMS_WRATH_V.magic_damage, idx)
        } else {
            0
        };
        if wyrm_dmg > 0 && self.alive(on) {
            self.push_spell_hit(Some(by), Ab::WYRMS_WRATH, on, wyrm_dmg, Dk::Magical);
        }

        if !self.has_elder_dragon_form(by) || is_ward_or_courier {
            return;
        }
        let affected = self.elder_dragon_splash(by, on, blow, is_structure);
        self.apply_elder_dragon_breath(by, &affected);
    }

    fn elder_dragon_splash(
        &mut self,
        by: Entity,
        on: Entity,
        blow: &Landed,
        is_structure: bool,
    ) -> crate::game::area_scratch::AreaTargets {
        let d = &DRAGON_KNIGHT_ELDER_DRAGON_FORM_V;
        let eff_lvl = self.elder_dragon_form_level(by);
        let splash_r = self.lv_int(by, &d.ranged_splash_radius, eff_lvl);
        let splash_pct = self.lv_int(by, &d.ranged_splash_damage_pct, eff_lvl);
        let mut affected = self.area_targets_from([on]);
        if !is_structure && splash_r > 0 && splash_pct > 0 {
            let splash_dmg = blow.dealt_damage.percent(splash_pct).health();
            for v in self.enemy_area_targets(by, blow.at, crate::game::Radius::aoe(splash_r), true)
            {
                if v == on {
                    continue;
                }
                if splash_dmg > Fixed::ZERO {
                    self.push_splash_fixed(
                        Some(by),
                        v,
                        splash_dmg,
                        Some(Inflictor::Ability(Ab::ELDER_DRAGON_FORM)),
                        Category::Plain,
                    );
                }
                affected.push(v);
            }
        }
        affected
    }

    fn apply_elder_dragon_breath(&mut self, by: Entity, affected: &[Entity]) {
        let d = &DRAGON_KNIGHT_ELDER_DRAGON_FORM_V;
        let eff_lvl = self.elder_dragon_form_level(by);
        let corrosive_dps = self.lv_int(by, &d.corrosive_damage_per_second, eff_lvl);
        let corrosive_dur = self.lv_ticks(by, &d.corrosive_duration, eff_lvl);
        let frost_slow = self.laid_stat(Ef::FROST_BREATH_SLOW, by, eff_lvl).delta;
        let frost_dur = self.lv_ticks(by, &d.frost_duration, eff_lvl);

        let corrosive = (corrosive_dps > 0 && corrosive_dur > 0).then_some(Mk::periodic(
            Ef::CORROSIVE_BREATH_DOT,
            Period::SECOND,
            corrosive_dps,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        ));
        let frost = ((frost_slow.move_speed_bp < 0 || frost_slow.attack_speed < 0)
            && frost_dur > 0)
            .then_some(Mk::stat_mod(
                Ef::FROST_BREATH_SLOW,
                frost_slow,
                ModFlags::NONE,
            ));

        for &v in affected {
            if !self.alive(v) {
                continue;
            }
            let v_is_structure = self
                .kind
                .get(v)
                .is_some_and(|&k| dotaoss_core::kind_def(k).structure);
            if let Some(dot) = corrosive {
                self.apply_ability_mod(
                    v,
                    dot,
                    Some(by),
                    Ab::ELDER_DRAGON_FORM,
                    Some(corrosive_dur),
                );
            }
            if !v_is_structure && let Some(slow) = frost {
                self.apply_ability_stat_mod(
                    v,
                    slow,
                    Some(by),
                    Ab::ELDER_DRAGON_FORM,
                    Some(frost_dur),
                );
            }
        }
    }
}
