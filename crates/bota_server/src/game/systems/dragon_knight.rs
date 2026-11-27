//! Dragon Knight (`npc_dota_hero_dragon_knight`):
//! - Q — Breathe Fire (`dragon_knight_breathe_fire`)
//! - W — Dragon Tail (`dragon_knight_dragon_tail`)
//! - E — Wyrm's Wrath (`dragon_knight_wyrms_wrath`)
//! - D (Shard) — Fireball (`dragon_knight_fireball`)
//! - Innate — Dragon Blood (`dragon_knight_dragon_blood`)
//! - R — Elder Dragon Form (`dragon_knight_elder_dragon_form`)

use bota_core::heroes::dragon_knight::data::{
    DRAGON_KNIGHT_BREATHE_FIRE, DRAGON_KNIGHT_DRAGON_TAIL, DRAGON_KNIGHT_ELDER_DRAGON_FORM,
    DRAGON_KNIGHT_FIREBALL, DRAGON_KNIGHT_WYRMS_WRATH,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, point_ahead, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
};

use crate::engine::Entity;
use crate::game::{Category, GroundZone, Landed, LinearWave, World};

impl World {
    /// Whether `u` is currently transformed by Elder Dragon Form.
    pub(crate) fn has_elder_dragon_form(&self, u: Entity) -> bool {
        self.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::ELDER_DRAGON_FORM)
        })
    }

    /// Effective 0-based Elder Dragon Form level index (`0` = Green, `1` = Red, `2` = Blue,
    /// `3` = Black Dragon with Aghanim's Scepter).
    pub(crate) fn elder_dragon_form_level(&self, u: Entity) -> usize {
        let base = usize::from(self.carried_level(u, Ab::ELDER_DRAGON_FORM).max(1) - 1);
        (base + usize::from(self.has_scepter(u))).min(3)
    }

    /// Q — Breathe Fire: expanding cone Magical wave that reduces enemy total attack damage.
    pub(crate) fn cast_breathe_fire(&mut self, dk: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(dk, Ab::BREATHE_FIRE, target, None)
        else {
            return false;
        };
        let d = &DRAGON_KNIGHT_BREATHE_FIRE;
        let start_r = self.ab_int(dk, d, "start_radius", lvl);
        let end_r = self.ab_int(dk, d, "end_radius", lvl);
        let range = self.ab_int(dk, d, "range", lvl);
        let speed = self.ab_int(dk, d, "speed", lvl).max(1);
        let dmg = self.ab_int(dk, d, "damage", lvl);
        let red = self.ab_int(dk, d, "reduction", lvl).abs();
        let dur = self.ab_ticks(dk, d, "duration", lvl);
        let dir = if to == from {
            let facing = self
                .transform
                .get(dk)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        let debuff = Mk::StatMod {
            effect: Ef::BREATHE_FIRE_REDUCTION,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                damage_pct: -(red as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.spawn_linear_wave(LinearWave {
            owner: dk,
            team: side,
            ability: Ab::BREATHE_FIRE,
            origin: from,
            pos: from,
            dir,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            distance_left: Fixed::from_int(range),
            start_radius: start_r,
            end_radius: end_r,
            total_distance: Fixed::from_int(range),
            damage: dmg,
            damage_kind: Dk::Magical,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(dk), Dk::Magical),
            pierces_bkb: true,
            modifier: Some(debuff),
            modifier_ticks: dur,
            stun_ticks: 0,
            hit: Vec::new(),
            shadow_poison_level: None,
            vision_radius: 0,
        });
        true
    }

    /// W — Dragon Tail: instant melee Magical stun, or 500-range homing projectile in Elder Dragon Form.
    pub(crate) fn cast_dragon_tail(&mut self, dk: Entity, lvl: usize, target: Target) -> bool {
        let d = &DRAGON_KNIGHT_DRAGON_TAIL;
        let range = self.ability_cast_range(dk, Ab::DRAGON_TAIL, (lvl + 1) as u8, false);
        let Some(uc) = self.validate_unit_cast(dk, Ab::DRAGON_TAIL, target, Some(range), false)
        else {
            return false;
        };
        let dmg = self.ab_int(dk, d, "damage", lvl);
        let stun = self.ab_ticks(dk, d, "stun_duration", lvl);
        let aoe = self.ab_int(dk, d, "aoe", lvl);
        if self.has_elder_dragon_form(dk) {
            let speed = self.ab_int(dk, d, "projectile_speed", lvl).max(1);
            let proj_aoe = if self.aoe_bonus_of(dk) > 0 { aoe } else { 0 };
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
                proj_aoe,
                true,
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
        let amp = self.outgoing_spell_amp_bp(Some(dk), Dk::Magical);
        let mut targets = if self.aoe_bonus_of(dk) > 0 && aoe > 0 {
            self.enemy_area_targets(dk, uc.to, aoe, true)
        } else {
            self.area_targets_from([])
        };
        if !targets.contains(&uc.target) {
            targets.push(uc.target);
            targets.rotate_right(1);
        }
        for v in targets {
            self.apply_ability_mod(v, Mk::Stunned, Some(dk), Ab::DRAGON_TAIL, Some(stun));
            self.push_piercing_spell_hit(Some(dk), Ab::DRAGON_TAIL, v, dmg, Dk::Magical, amp);
            self.refresh_stats_of(v);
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
        let d = &DRAGON_KNIGHT_FIREBALL;
        let radius = self.ab_int(dk, d, "radius", 0);
        let dps = self.ab_int(dk, d, "damage", 0);
        let duration = self.ab_ticks(dk, d, "duration", 0);
        let interval = self.ab_ticks(dk, d, "burn_interval", 0).max(1);
        let linger = self.ab_ticks(dk, d, "linger_duration", 0).max(interval);
        let tick_dmg = (dps * interval as i32) / r::TICKS_PER_SECOND as i32;
        while self
            .ground_zones
            .0
            .iter()
            .filter(|z| z.owner == dk && z.ability == Ab::FIREBALL)
            .count()
            >= 4
        {
            if let Some(pos) = self
                .ground_zones
                .0
                .iter()
                .position(|z| z.owner == dk && z.ability == Ab::FIREBALL)
            {
                self.ground_zones.0.remove(pos);
            } else {
                break;
            }
        }
        let burn = Mk::Periodic {
            effect: Ef::FIREBALL_BURN,
            dispel: CoreDispel::Basic,
            interval_ticks: interval as u16,
            amount: tick_dmg,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.spawn_ground_zone(GroundZone {
            owner: dk,
            team: side,
            ability: Ab::FIREBALL,
            center: to,
            radius,
            remaining_ticks: duration,
            interval_ticks: interval as u16,
            next_tick_in: 1,
            damage: 0,
            damage_kind: Dk::Magical,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(dk), Dk::Magical),
            is_heal: false,
            affect_enemies: true,
            affect_allies: false,
            pierces_bkb: true,
            heroes_only: false,
            modifier: Some(burn),
            modifier_ticks: linger,
            vision_radius: 0,
        });
        true
    }

    /// R — Elder Dragon Form: transforms Dragon Knight into a ranged Elder Dragon for 60s.
    pub(crate) fn cast_elder_dragon_form(&mut self, dk: Entity, _lvl: usize) -> bool {
        if !self.alive(dk) {
            return false;
        }
        let d = &DRAGON_KNIGHT_ELDER_DRAGON_FORM;
        let eff_lvl = self.elder_dragon_form_level(dk);
        let dur = self.ab_ticks(dk, d, "duration", eff_lvl);
        let bonus_ms = self.ab_int(dk, d, "bonus_movement_speed", eff_lvl);
        let bonus_range = self.ab_int(dk, d, "bonus_attack_range", eff_lvl);
        let mr_pct = self.ab_int(dk, d, "magic_resistance", eff_lvl);
        let flying = self.ab_int(dk, d, "flying_movement", eff_lvl) > 0;
        let flags = if flying {
            ModFlags::FREE_PATHING
        } else {
            ModFlags::NONE
        };
        let form = Mk::StatMod {
            effect: Ef::ELDER_DRAGON_FORM,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed: bonus_ms as i16,
                attack_range: bonus_range as i16,
                magic_resist_pct: mr_pct as i16,
                ..StatDelta::ZERO
            },
            flags,
        };
        self.apply_ability_mod(dk, form, Some(dk), Ab::ELDER_DRAGON_FORM, Some(dur));
        self.refresh_stats_of(dk);
        true
    }

    /// Applies Wyrm's Wrath bonus Magical attack damage and Elder Dragon Form Corrosive Breath,
    /// Ranged Splash, and Frost Breath on landed attacks.
    pub(crate) fn on_attack_landed_dragon_knight(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if self.wears_illusion(by) {
            return;
        }
        let on_kind = self.kind.get(on).copied();
        let is_ward_or_courier =
            on_kind.is_some_and(|k| k == UnitKind::Ward || k == UnitKind::Courier);
        let is_structure = on_kind.is_some_and(|k| bota_core::kind_def(k).structure);
        let wyrm_lvl = self.carried_level(by, Ab::WYRMS_WRATH);
        let wyrm_dmg = if wyrm_lvl > 0 && !self.broken(by) && !is_structure && !is_ward_or_courier {
            let idx = usize::from(wyrm_lvl - 1).min(3);
            self.ab_int(by, &DRAGON_KNIGHT_WYRMS_WRATH, "magic_damage", idx)
        } else {
            0
        };
        let wyrm_amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);
        if wyrm_dmg > 0 && self.alive(on) {
            self.push_spell_hit(
                Some(by),
                Ab::WYRMS_WRATH,
                on,
                wyrm_dmg,
                Dk::Magical,
                wyrm_amp,
            );
        }

        if !self.has_elder_dragon_form(by) || is_ward_or_courier {
            return;
        }
        let affected = self.elder_dragon_splash(by, on, blow, is_structure, wyrm_dmg, wyrm_amp);
        self.apply_elder_dragon_breath(by, &affected);
    }

    fn elder_dragon_splash(
        &mut self,
        by: Entity,
        on: Entity,
        blow: &Landed,
        is_structure: bool,
        wyrm_dmg: i32,
        wyrm_amp: i32,
    ) -> crate::game::area_scratch::AreaTargets {
        let d = &DRAGON_KNIGHT_ELDER_DRAGON_FORM;
        let eff_lvl = self.elder_dragon_form_level(by);
        let splash_r = self.ab_int(by, d, "ranged_splash_radius", eff_lvl);
        let splash_pct = self.ab_int(by, d, "ranged_splash_damage_pct", eff_lvl);
        let mut affected = self.area_targets_from([on]);
        if !is_structure && splash_r > 0 && splash_pct > 0 {
            let splash_dmg = (blow.dealt * splash_pct) / 100;
            for v in self.enemy_area_targets(by, blow.at, splash_r, true) {
                if v == on {
                    continue;
                }
                if splash_dmg > 0 {
                    self.push_splash_hit(
                        Some(by),
                        v,
                        splash_dmg,
                        Some(Inflictor::Ability(Ab::ELDER_DRAGON_FORM)),
                        Category::Plain,
                    );
                }
                if wyrm_dmg > 0 {
                    self.push_spell_hit(
                        Some(by),
                        Ab::WYRMS_WRATH,
                        v,
                        wyrm_dmg,
                        Dk::Magical,
                        wyrm_amp,
                    );
                }
                affected.push(v);
            }
        }
        affected
    }

    fn apply_elder_dragon_breath(&mut self, by: Entity, affected: &[Entity]) {
        let d = &DRAGON_KNIGHT_ELDER_DRAGON_FORM;
        let eff_lvl = self.elder_dragon_form_level(by);
        let corrosive_dps = self.ab_int(by, d, "corrosive_damage_per_second", eff_lvl);
        let corrosive_dur = self.ab_ticks(by, d, "corrosive_duration", eff_lvl);
        let frost_ms = self
            .ab_int(by, d, "frost_bonus_movement_speed", eff_lvl)
            .abs();
        let frost_as = self
            .ab_int(by, d, "frost_bonus_attack_speed", eff_lvl)
            .abs();
        let frost_dur = self.ab_ticks(by, d, "frost_duration", eff_lvl);

        let corrosive = (corrosive_dps > 0 && corrosive_dur > 0).then_some(Mk::Periodic {
            effect: Ef::CORROSIVE_BREATH_DOT,
            dispel: CoreDispel::Basic,
            interval_ticks: r::TICKS_PER_SECOND as u16,
            amount: corrosive_dps,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        });
        let frost = ((frost_ms > 0 || frost_as > 0) && frost_dur > 0).then_some(Mk::StatMod {
            effect: Ef::FROST_BREATH_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(frost_ms as i16),
                attack_speed: -(frost_as as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        });

        for &v in affected {
            if !self.alive(v) {
                continue;
            }
            let v_is_structure = self
                .kind
                .get(v)
                .is_some_and(|&k| bota_core::kind_def(k).structure);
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
                self.apply_ability_mod(v, slow, Some(by), Ab::ELDER_DRAGON_FORM, Some(frost_dur));
                self.refresh_stats_of(v);
            }
        }
    }
}
