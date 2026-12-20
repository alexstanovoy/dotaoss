//! Jakiro (`npc_dota_hero_jakiro`) abilities:
//! Dual Breath, Ice Path, Liquid Fire, Liquid Ice (linked cooldown-sharing attack modifiers),
//! Double Trouble (innate), and Macropyre (with Scepter Pure/BKB-piercing & ice edges).

use dotaoss_core::heroes::jakiro::{ICE_PATH_DATA, MACROPYRE_DATA};
use dotaoss_core::{
    ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64, kind_def, rules,
    segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};

use super::vengefulspirit::direction_or_facing;
use crate::engine::Entity;
use crate::game::area_scratch::AreaTargets;
use crate::game::{
    HitEffect, IcePathZone, Landed, MAX_DOUBLE_TROUBLE_SHOTS, MAX_ICE_PATH_HITS, MAX_ICE_PATHS,
    MacropyreZone, Modifier, PendingDoubleTrouble, PendingDualBreathFire, WaveSpell, World,
};
use dotaoss_core::heroes::jakiro::data::{
    JAKIRO_DOUBLE_TROUBLE_V as DOUBLE_TROUBLE_V, JAKIRO_DUAL_BREATH_V as DUAL_BREATH_V,
    JAKIRO_ICE_PATH_V as ICE_PATH_V, JAKIRO_LIQUID_FIRE_V as LIQUID_FIRE_V,
    JAKIRO_LIQUID_ICE_V as LIQUID_ICE_V, JAKIRO_MACROPYRE_V as MACROPYRE_V,
};

impl World {
    /// Q — Dual Breath: launches an immediate Ice wave (slowing move & attack speed) followed
    /// after `fire_delay` by a Fire wave (applying Magical burn DoT).
    pub(crate) fn cast_dual_breath(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::DUAL_BREATH, target, Some(0))
        else {
            return false;
        };
        let cast_range = self.lv_int(caster, &DUAL_BREATH_V.ability_cast_range, level);
        let fire = PendingDualBreathFire {
            owner: caster,
            team: side,
            origin: from,
            dir: direction_or_facing(self, caster, from, to),
            distance: self.reach_of(caster, cast_range).max(1),
            speed: self.lv_int(caster, &DUAL_BREATH_V.speed_fire, level).max(1),
            start_radius: self.lv_int(caster, &DUAL_BREATH_V.start_radius, level),
            end_radius: self.lv_int(caster, &DUAL_BREATH_V.end_radius, level),
            ticks_left: self
                .lv_ticks(caster, &DUAL_BREATH_V.fire_delay, level)
                .max(1) as u16,
            burn_dps: self.lv_int(caster, &DUAL_BREATH_V.burn_damage, level),
            duration_ticks: self
                .lv_ticks(caster, &DUAL_BREATH_V.ability_duration, level)
                .max(1),
        };
        self.launch_dual_breath_ice(&fire, level);
        self.register_owned_record(fire);
        true
    }

    fn launch_dual_breath_ice(&mut self, fire: &PendingDualBreathFire, level: usize) {
        let caster = fire.owner;
        let speed = self.lv_int(caster, &DUAL_BREATH_V.speed, level).max(1);
        let mut spell = WaveSpell::magical(Ab::DUAL_BREATH, 0, rules::NOMINAL_BP);
        spell.modifier = Some((
            Mk::stat_mod(
                Ef::DUAL_BREATH_SLOW,
                self.laid_stat(Ef::DUAL_BREATH_SLOW, caster, level).delta,
                ModFlags::NONE,
            ),
            fire.duration_ticks,
        ));
        self.spawn_spell_wave(
            fire.owner,
            (fire.origin, fire.origin + fire.dir, fire.team),
            (fire.distance, speed),
            (
                self.widened_units_of(fire.owner, fire.start_radius),
                self.widened_units_of(fire.owner, fire.end_radius),
            ),
            spell,
            true,
        );
    }

    /// W — Ice Path: creates a delayed linear ice wall that damages (hitting BKB) and stuns
    /// (non-piercing) every enemy touching it once for the path's duration.
    pub(crate) fn cast_ice_path(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::ICE_PATH, target, Some(0))
        else {
            return false;
        };
        let base_range = ICE_PATH_DATA.cast_range.first().copied().unwrap_or(1100);
        let range = self.reach_of(caster, base_range);
        let dir = direction_or_facing(self, caster, from, to);
        let end = clamp_to_map(advance_along(from, dir, rules::units(range.max(1))));
        let radius = self.lv_int(caster, &ICE_PATH_V.path_radius, level);
        let delay_ticks = self
            .lv_ticks(caster, &ICE_PATH_V.path_delay, level)
            .min(u32::from(u16::MAX)) as u16;
        let path_ticks = self
            .lv_ticks(caster, &ICE_PATH_V.path_duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_ticks = self.lv_ticks(caster, &ICE_PATH_V.stun_duration, level);
        let damage = self.lv_int(caster, &ICE_PATH_V.damage, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.jakiro.ice_paths.len() >= MAX_ICE_PATHS {
            self.jakiro.ice_paths.remove(0);
        }
        self.jakiro.ice_paths.push(IcePathZone {
            owner: caster,
            team: side,
            start: from,
            end,
            radius,
            delay_ticks,
            remaining_ticks: path_ticks,
            damage,
            damage_amp_bp: amp,
            stun_ticks,
            hit: Vec::new(),
        });
        true
    }

    /// E1 — Liquid Fire manual cast: launches an orb-empowered attack (works on buildings).
    pub(crate) fn cast_liquid_fire(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        self.cast_jakiro_orb(caster, Ab::LIQUID_FIRE, level, target, true)
    }

    /// E2 — Liquid Ice manual cast: launches an orb-empowered attack (heroes & basic units).
    pub(crate) fn cast_liquid_ice(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        self.cast_jakiro_orb(caster, Ab::LIQUID_ICE, level, target, false)
    }

    fn cast_jakiro_orb(
        &mut self,
        caster: Entity,
        ability: Ab,
        level: usize,
        target: Target,
        allow_buildings: bool,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        if !self.attack_ready(caster)
            || !self.alive(caster)
            || self.disarmed(caster)
            || !self.hostile_unseen(caster, on)
            || !self.can_see_of(caster, on)
            || !self.valid_jakiro_orb_target(on, allow_buildings)
        {
            return false;
        }
        let cast_range = self.ability_cast_range(caster, ability, (level + 1) as u8, false);
        let reach = rules::units(
            self.jakiro_orb_reach(caster, cast_range) + rules::CAST_RANGE_MOTION_BUFFER,
        );
        if !self.within_reach(caster, on, reach) {
            return false;
        }
        let fx = if ability == Ab::LIQUID_FIRE {
            HitEffect::LiquidFire { level: level as u8 }
        } else {
            HitEffect::LiquidIce { level: level as u8 }
        };
        self.sync_shared_liquid_cooldown(caster, ability, (level + 1) as u8);
        self.set_orb_attack_cooldown(caster);
        self.launch_orb_attack(caster, on, fx);
        true
    }

    pub(super) fn jakiro_orb_reach(&self, caster: Entity, cast_range: i32) -> i32 {
        let attack_range = self
            .stats
            .get(caster)
            .map_or(0, |stats| stats.attack_range.to_int());
        self.reach_of(caster, cast_range).max(attack_range)
    }

    fn valid_jakiro_orb_target(&self, on: Entity, allow_buildings: bool) -> bool {
        self.kind.get(on).is_some_and(|&k| {
            let def = kind_def(k);
            def.struck_by_area_spells || (allow_buildings && def.structure)
        })
    }

    /// Whether a manual Liquid Frost cast rides Double Trouble's second (ice) head instead of
    /// firing on the first head (Dota 7.42a build 6997).
    pub(super) fn can_delay_jakiro_liquid_ice(
        &self,
        caster: Entity,
        slot: dotaoss_proto::AbilitySlot,
        on: Entity,
        stats: &crate::game::Stats,
    ) -> bool {
        let Some(ability) = self.ability_state(caster, slot) else {
            return false;
        };
        if ability.id != Ab::LIQUID_ICE
            || self.carried_level(caster, Ab::DOUBLE_TROUBLE) == 0
            || self.wears_illusion(caster)
            || stats.projectile_speed.is_none()
            || !self.alive(caster)
            || !self.alive(on)
            || self.disarmed(caster)
            || !self.hostile_unseen(caster, on)
            || !self.can_see_of(caster, on)
            || !self.valid_jakiro_orb_target(on, false)
        {
            return false;
        }
        let Some(def) = dotaoss_core::ability_def(ability.id) else {
            return false;
        };
        if self.cast_blocked(caster, ability, def).is_some()
            || (self.silenced(caster) && !def.cast_while_silenced())
            || self.short_of_mana_for_cast(caster, ability)
        {
            return false;
        }
        let cast_range = self.ability_cast_range(caster, Ab::LIQUID_ICE, ability.level, false);
        let reach = rules::units(
            self.jakiro_orb_reach(caster, cast_range) + rules::CAST_RANGE_MOTION_BUFFER,
        );
        self.within_reach(caster, on, reach)
    }

    pub(super) fn bind_pending_liquid_ice(
        &mut self,
        attacker: Entity,
        target: Entity,
        slot: dotaoss_proto::AbilitySlot,
    ) {
        if let Some(shot) =
            self.jakiro.double_troubles.iter_mut().rev().find(|s| {
                s.attacker == attacker && s.target == target && s.manual_liquid_ice.is_none()
            })
        {
            shot.manual_liquid_ice = Some(slot.0);
        }
    }

    fn settle_second_head_liquid_ice(
        &mut self,
        caster: Entity,
        slot: dotaoss_proto::AbilitySlot,
        target: Entity,
    ) -> Option<HitEffect> {
        let at = usize::from(slot.0);
        let held = self.ability_state(caster, slot)?;
        let def = dotaoss_core::ability_def(held.id)?;
        if held.id != Ab::LIQUID_ICE
            || held.level == 0
            || self.cast_blocked(caster, held, def).is_some()
            || (self.silenced(caster) && !def.cast_while_silenced())
            || self.short_of_mana_for_cast(caster, held)
            || !self.valid_jakiro_orb_target(target, false)
        {
            return None;
        }
        let cost = self.ability_mana_cost(caster, held.id, held.level);
        let cooldown = self.ability_cooldown(caster, held.id, held.level);
        let committed =
            self.cast_commit(caster, held.id, Target::Unit(crate::game::wire_id(target)));
        let bill = super::cast_settle::CastBill {
            at,
            held,
            cost,
            cooldown,
            adjust: crate::game::CooldownAdjust::None,
            pre_paid_mana: None,
        };
        _ = self.settle_cast(committed, bill);
        self.sync_shared_liquid_cooldown(caster, Ab::LIQUID_ICE, held.level);
        Some(HitEffect::LiquidIce {
            level: held.level - 1,
        })
    }

    /// Consumes autocast Liquid Fire or Liquid Ice on a normal swing if enabled, ready, and legal.
    /// With Double Trouble active, Liquid Fire rides the first (fire) head and Liquid Frost rides
    /// the delayed second (ice) head.
    pub(crate) fn maybe_consume_jakiro_orb(&mut self, by: Entity, on: Entity) -> HitEffect {
        if self.wears_illusion(by) || self.silenced(by) || !self.hostile_unseen(by, on) {
            return HitEffect::None;
        }
        if let Some(fx) = self.maybe_consume_jakiro_orb_for(by, on, Ab::LIQUID_FIRE, true) {
            return fx;
        }
        if self.carried_level(by, Ab::DOUBLE_TROUBLE) == 0
            && let Some(fx) = self.maybe_consume_jakiro_orb_for(by, on, Ab::LIQUID_ICE, false)
        {
            return fx;
        }
        HitEffect::None
    }

    fn maybe_consume_jakiro_orb_for(
        &mut self,
        by: Entity,
        on: Entity,
        ab: Ab,
        allow_bldg: bool,
    ) -> Option<HitEffect> {
        if self.wears_illusion(by) || self.silenced(by) || !self.hostile_unseen(by, on) {
            return None;
        }
        let lvl = self.carried_level(by, ab);
        if lvl == 0
            || !self.ability_auto_cast(by, ab)
            || !self.valid_jakiro_orb_target(on, allow_bldg)
        {
            return None;
        }
        let ready = self.abilities.get(by).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == ab && s.level > 0 && s.cooldown == 0)
        });
        if !ready || !self.pay_attack_modifier_cost(by, ab, lvl) {
            return None;
        }
        let cd = self.ability_cooldown(by, ab, lvl);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ab)
        {
            slot.cooldown = cd;
        }
        self.sync_shared_liquid_cooldown(by, ab, lvl);
        Some(if ab == Ab::LIQUID_FIRE {
            HitEffect::LiquidFire { level: lvl - 1 }
        } else {
            HitEffect::LiquidIce { level: lvl - 1 }
        })
    }

    /// Shares cooldown between Liquid Fire and Liquid Ice unless Aghanim's Shard sets
    /// `shares_cooldown` to 0.
    fn sync_shared_liquid_cooldown(&mut self, caster: Entity, cast_ab: Ab, level_1: u8) {
        let lvl = usize::from(level_1.max(1) - 1);
        let shares_cooldown = if cast_ab == Ab::LIQUID_FIRE {
            &LIQUID_FIRE_V.shares_cooldown
        } else {
            &LIQUID_ICE_V.shares_cooldown
        };
        if self.lv_int(caster, shares_cooldown, lvl) <= 0 {
            return;
        }
        let other = if cast_ab == Ab::LIQUID_FIRE {
            Ab::LIQUID_ICE
        } else {
            Ab::LIQUID_FIRE
        };
        let cd = self.ability_cooldown(caster, cast_ab, level_1);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == other)
        {
            slot.cooldown = slot.cooldown.max(cd);
        }
    }

    /// Hooks into `land_strikes`: applies Liquid Fire AoE burn/AS-slow or Liquid Ice debuff.
    pub(crate) fn on_attack_landed_jakiro(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        match fx {
            HitEffect::LiquidFire { level } => {
                self.apply_liquid_fire(by, on, usize::from(level));
            }
            HitEffect::LiquidIce { level } => {
                self.apply_liquid_ice(by, on, usize::from(level));
            }
            _ => {}
        }
    }

    fn apply_liquid_fire(&mut self, caster: Entity, primary: Entity, level: usize) {
        let Some(center) = self.pos(primary) else {
            return;
        };
        let radius = self.lv_int(caster, &LIQUID_FIRE_V.radius, level);
        let base_dps = self.lv_int(caster, &LIQUID_FIRE_V.damage, level);
        let bldg_pct = self.lv_int(caster, &LIQUID_FIRE_V.building_dmg_pct, level);
        let pct_hp_milli = self.lv(caster, &LIQUID_FIRE_V.pct_health_damage, level).0;
        let interval = self
            .lv_ticks(caster, &LIQUID_FIRE_V.tick_rate, level)
            .max(1) as u16;
        let dur_ticks = self
            .lv_ticks(caster, &LIQUID_FIRE_V.ability_duration, level)
            .max(1);

        for victim in self.liquid_fire_targets(caster, primary, center, radius) {
            let is_bldg = self
                .kind
                .get(victim)
                .is_some_and(|&k| kind_def(k).structure);
            let dps = if is_bldg {
                base_dps * bldg_pct / 100
            } else {
                let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
                base_dps + (i64::from(max_hp) * i64::from(pct_hp_milli) / 100_000) as i32
            };
            let per_beat = (i64::from(dps) * i64::from(interval)
                / i64::from(rules::TICKS_PER_SECOND))
            .max(1) as i32;
            self.apply_ability_stat_mod(
                victim,
                Mk::Periodic {
                    effect: Ef::LIQUID_FIRE_BURN,
                    interval_ticks: interval,
                    amount: per_beat,
                    kind: Dk::Magical,
                    is_heal: false,
                    lethal: true,
                    since: self.tick,
                    delta: dotaoss_core::PeriodicStats::of(
                        self.laid_stat(Ef::LIQUID_FIRE_BURN, caster, level).delta,
                    ),
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::LIQUID_FIRE,
                Some(dur_ticks),
            );
        }
    }

    fn liquid_fire_targets(
        &self,
        caster: Entity,
        primary: Entity,
        center: Vec2,
        radius: i32,
    ) -> AreaTargets {
        let mut victims =
            self.enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true);
        if !victims.contains(&primary)
            && self.alive(primary)
            && self.hostile_unseen(caster, primary)
            && self.valid_jakiro_orb_target(primary, true)
        {
            victims.push(primary);
        }
        // Also hit enemy buildings within radius.
        let reach = self.widened_of(caster, radius);
        for entity in self.entities.iter() {
            let hull = self.hull.get(entity).map_or(Fixed::ZERO, |h| h.bound);
            if !victims.contains(&entity)
                && self.alive(entity)
                && self.hostile_unseen(caster, entity)
                && self
                    .kind
                    .get(entity)
                    .is_some_and(|&k| kind_def(k).structure)
                && !self.stats.get(entity).is_some_and(|s| s.invulnerable)
                && self
                    .pos(entity)
                    .is_some_and(|p| p.within(center, reach + hull))
            {
                victims.push(entity);
            }
        }
        victims
    }

    fn apply_liquid_ice(&mut self, caster: Entity, target: Entity, level: usize) {
        if !self.alive(target) || !self.valid_jakiro_orb_target(target, false) {
            return;
        }
        // Build 6997's damage is per instance, including each half-second beat.
        let base = self.lv_fixed(caster, &LIQUID_ICE_V.damage, level);
        let pct_hp_milli = self.lv(caster, &LIQUID_ICE_V.pct_health_damage, level).0;
        let max_hp = self
            .stats
            .get(target)
            .map_or(Fixed::ZERO, |stats| stats.max_hp);
        let instance = base + max_hp.mul_ratio(pct_hp_milli, 100_000);
        let (amount, fraction) =
            Modifier::split_damage_amount(dotaoss_core::Damage::fixed(instance));
        let interval = self.lv_ticks(caster, &LIQUID_ICE_V.tick_rate, level).max(1) as u16;
        let dur_ticks = self.lv_ticks(caster, &LIQUID_ICE_V.duration, level).max(1);
        let kind = Mk::Periodic {
            effect: Ef::LIQUID_ICE_DEBUFF,
            interval_ticks: interval,
            amount,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: dotaoss_core::PeriodicStats::of(
                self.laid_stat(Ef::LIQUID_ICE_DEBUFF, caster, level).delta,
            ),
            flags: ModFlags::NONE,
        };
        self.put_stat_modifier(
            target,
            Modifier::new(
                kind,
                Some(caster),
                Some(Inflictor::Ability(Ab::LIQUID_ICE)),
                Some(dur_ticks),
            )
            .with_damage_fraction(fraction),
        );
    }

    /// Liquid Ice bonus instance damage whenever another ability OR regular attack from the
    /// caster damages a unit afflicted by `LIQUID_ICE_DEBUFF`.
    pub(crate) fn on_damage_jakiro(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal
                || blow.reflected
                || blow.amount <= 0
                || blow.inflictor == Some(Inflictor::Ability(Ab::LIQUID_ICE))
            {
                continue;
            }
            let Some(src) = blow.source.filter(|&e| self.entities.contains(e)) else {
                continue;
            };
            let afflicted = self.modifiers.get(blow.target).is_some_and(|m| {
                m.active().any(|held| {
                    held.kind.effect_id() == Ef::LIQUID_ICE_DEBUFF
                        && held.source == Some(src)
                        && !crate::game::modifier_suppressed_by_immunity(
                            held,
                            crate::game::has_debuff_immunity(m),
                        )
                })
            });
            if !afflicted || !self.alive(blow.target) {
                continue;
            }
            let lvl = self.carried_level(src, Ab::LIQUID_ICE);
            if lvl == 0 {
                continue;
            }
            let bonus = self.lv_int(
                src,
                &LIQUID_ICE_V.bonus_instance_damage_from_other_abilities,
                usize::from(lvl - 1),
            );
            if bonus > 0 {
                let amp = self.outgoing_spell_amp_bp(Some(src), Dk::Magical);
                self.push_spell_hit(
                    Some(src),
                    Ab::LIQUID_ICE,
                    blow.target,
                    bonus,
                    Dk::Magical,
                    amp,
                );
            }
        }
    }

    /// Innate — Double Trouble: called on normal ranged attack launch (`strike_with_effect`).
    /// Returns the damage scale percentage (`1..=100`) for the primary shot and queues the
    /// delayed second attack projectile.
    pub(crate) fn trigger_double_trouble(
        &mut self,
        attacker: Entity,
        target: Entity,
    ) -> Option<i32> {
        if self.carried_level(attacker, Ab::DOUBLE_TROUBLE) == 0 || self.wears_illusion(attacker) {
            return None;
        }
        let red = self
            .lv_int(attacker, &DOUBLE_TROUBLE_V.attack_damage_reduction, 0)
            .clamp(0, 99);
        let pct = 100 - red;
        let delay = self
            .lv_ticks(attacker, &DOUBLE_TROUBLE_V.second_attack_delay, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        if self.jakiro.double_troubles.len() >= MAX_DOUBLE_TROUBLE_SHOTS {
            self.jakiro.double_troubles.remove(0);
        }
        self.jakiro.double_troubles.push(PendingDoubleTrouble {
            attacker,
            target,
            ticks_left: delay,
            damage_scale_bp: (pct * 100) as u16,
            manual_liquid_ice: None,
        });
        Some(pct)
    }

    /// R — Macropyre: creates a linear burning ground zone.
    /// With Scepter, converts to Pure damage piercing Debuff Immunity, extends duration, and
    /// adds slowing ice borders along both lateral edges.
    pub(crate) fn cast_macropyre(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::MACROPYRE, target, Some(0))
        else {
            return false;
        };
        let base_range = MACROPYRE_DATA.cast_range.first().copied().unwrap_or(1400);
        let range = self.reach_of(caster, base_range);
        let dir = direction_or_facing(self, caster, from, to);
        let end = clamp_to_map(advance_along(from, dir, rules::units(range.max(1))));
        let path_width = self.lv_int(caster, &MACROPYRE_V.path_width, level);
        let half_width = (path_width / 2).max(1);

        let dur_ticks = self
            .lv_ticks(caster, &MACROPYRE_V.duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let interval = self
            .lv_ticks(caster, &MACROPYRE_V.burn_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let linger_ticks = self
            .lv_ticks(caster, &MACROPYRE_V.linger_duration, level)
            .max(1);
        let dps = self.lv_int(caster, &MACROPYRE_V.damage, level);
        let tick_damage = (i64::from(dps) * i64::from(interval)
            / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
        let is_pure = self.lv_int(caster, &MACROPYRE_V.pure_damage_type, level) > 0;
        let pierces_bkb = self.lv_int(caster, &MACROPYRE_V.pierces_magic_immunity, level) > 0;
        let ice_edge_radius = self.lv_int(caster, &MACROPYRE_V.ice_edge_path_radius, level);
        let ice_edge_offset = self.lv_int(caster, &MACROPYRE_V.ice_edge_path_offset, level);
        let ice_edge_linger_ticks =
            self.lv_ticks(caster, &MACROPYRE_V.ice_edge_linger_duration, level);
        let ice_edge_slow_pct = self
            .laid_stat(Ef::MACROPYRE_ICE_SLOW, caster, level)
            .delta
            .move_speed_pct;

        self.register_owned_record(MacropyreZone {
            owner: caster,
            team: side,
            start: from,
            end,
            half_width,
            remaining_ticks: dur_ticks,
            burn_interval: interval,
            linger_ticks,
            tick_damage,
            damage_kind: if is_pure { Dk::Pure } else { Dk::Magical },
            pierces_bkb,
            ice_edge_radius,
            ice_edge_offset,
            ice_edge_linger_ticks,
            ice_edge_slow_pct,
        });
        true
    }

    /// Per-tick Jakiro update: delayed Dual Breath fire waves, Double Trouble shots,
    /// active Ice Paths, and active Macropyre zones.
    pub(crate) fn tick_jakiro(&mut self) {
        self.tick_dual_breath_fires();
        self.tick_double_troubles();
        self.tick_ice_paths();
        self.tick_macropyres();
    }

    fn tick_dual_breath_fires(&mut self) {
        self.advance_owned_records(Self::launch_dual_breath_fire);
    }

    fn launch_dual_breath_fire(&mut self, f: &mut PendingDualBreathFire) -> bool {
        if f.ticks_left > 1 {
            f.ticks_left -= 1;
            return true;
        }
        let tick_dmg = (f.burn_dps / 2).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(f.owner), Dk::Magical);
        let mut spell = WaveSpell::magical(Ab::DUAL_BREATH, 0, amp);
        spell.modifier = Some((
            Mk::Periodic {
                effect: Ef::DUAL_BREATH_BURN,
                interval_ticks: 15,
                amount: tick_dmg,
                kind: Dk::Magical,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: dotaoss_core::PeriodicStats::ZERO,
                flags: ModFlags::NONE,
            },
            f.duration_ticks,
        ));
        self.spawn_spell_wave(
            f.owner,
            (f.origin, f.origin + f.dir, f.team),
            (f.distance, f.speed),
            (
                self.widened_units_of(f.owner, f.start_radius),
                self.widened_units_of(f.owner, f.end_radius),
            ),
            spell,
            true,
        );
        false
    }

    fn tick_double_troubles(&mut self) {
        if self.jakiro.double_troubles.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.jakiro.double_troubles);
        let mut kept = Vec::with_capacity(pending.len());
        for mut shot in pending {
            if shot.ticks_left <= 1 {
                if self.alive(shot.attacker)
                    && self.alive(shot.target)
                    && let Some(speed) = self
                        .stats
                        .get(shot.attacker)
                        .and_then(|s| s.projectile_speed)
                {
                    let hit_effect = if let Some(slot) = shot.manual_liquid_ice {
                        self.settle_second_head_liquid_ice(
                            shot.attacker,
                            dotaoss_proto::AbilitySlot(slot),
                            shot.target,
                        )
                        .unwrap_or(HitEffect::DoubleTrouble)
                    } else {
                        self.maybe_consume_jakiro_orb_for(
                            shot.attacker,
                            shot.target,
                            Ab::LIQUID_ICE,
                            false,
                        )
                        .unwrap_or(HitEffect::DoubleTrouble)
                    };
                    self.perform_instant_attack(super::strike::InstantAttackSpec {
                        roll_damage: true,
                        damage_scale_bp: shot.damage_scale_bp,
                        projectile_speed: Some(speed),
                        hit_effect,
                        ..super::strike::InstantAttackSpec::with_procs(shot.attacker, shot.target)
                    });
                }
            } else {
                shot.ticks_left -= 1;
                kept.push(shot);
            }
        }
        self.jakiro.double_troubles = kept;
    }

    fn tick_ice_paths(&mut self) {
        if self.jakiro.ice_paths.is_empty() {
            return;
        }
        let paths = std::mem::take(&mut self.jakiro.ice_paths);
        let mut kept = Vec::with_capacity(paths.len());
        for mut path in paths {
            if path.delay_ticks > 0 {
                path.delay_ticks -= 1;
                kept.push(path);
                continue;
            }
            if path.remaining_ticks == 0 {
                continue;
            }
            let reach = self.widened_of(path.owner, path.radius);
            let candidates = self.take_entity_snapshot();
            for enemy in candidates.iter().copied() {
                if path.hit.len() >= MAX_ICE_PATH_HITS {
                    break;
                }
                if path.hit.contains(&enemy) || !self.valid_area_enemy(path.team, enemy, true) {
                    continue;
                }
                let Some(p) = self.pos(enemy) else {
                    continue;
                };
                let hull = self.hull.get(enemy).map_or(Fixed::ZERO, |h| h.bound);
                if segment_distance_squared(p, path.start, path.end) <= (reach + hull).squared_raw()
                {
                    path.hit.push(enemy);
                    if path.damage > 0 {
                        self.push_spell_hit(
                            Some(path.owner),
                            Ab::ICE_PATH,
                            enemy,
                            path.damage,
                            Dk::Magical,
                            path.damage_amp_bp,
                        );
                    }
                    if path.stun_ticks > 0 {
                        self.apply_ability_stat_mod(
                            enemy,
                            Mk::Marker {
                                effect: Ef::ICE_PATH_STUN,
                            },
                            Some(path.owner),
                            Ab::ICE_PATH,
                            Some(path.stun_ticks.min(u32::from(path.remaining_ticks))),
                        );
                    }
                }
            }
            self.recycle_entity_snapshot(candidates);
            path.remaining_ticks -= 1;
            if path.remaining_ticks > 0 {
                kept.push(path);
            }
        }
        self.jakiro.ice_paths = kept;
    }

    fn tick_macropyres(&mut self) {
        self.advance_owned_records(|world, zone: &mut MacropyreZone| {
            if zone.remaining_ticks == 0 {
                return false;
            }
            world.apply_macropyre_zone(zone);
            zone.remaining_ticks -= 1;
            zone.remaining_ticks > 0
        });
    }

    fn apply_macropyre_zone(&mut self, zone: &MacropyreZone) {
        let reach = self.widened_of(zone.owner, zone.half_width);
        let has_ice_edges = zone.pierces_bkb && zone.ice_edge_slow_pct < 0;
        let ice_outer = reach + rules::units(zone.ice_edge_offset + zone.ice_edge_radius);
        let ice_inner = (reach - rules::units(zone.ice_edge_radius)).max(Fixed::ZERO);
        let candidates = self.take_entity_snapshot();
        for enemy in candidates.iter().copied() {
            if !self.valid_area_enemy(zone.team, enemy, true) {
                continue;
            }
            let Some(pos) = self.pos(enemy) else {
                continue;
            };
            let hull = self.hull.get(enemy).map_or(Fixed::ZERO, |h| h.bound);
            let distance = segment_distance_squared(pos, zone.start, zone.end);
            if distance <= (reach + hull).squared_raw() {
                self.apply_macropyre_burn(zone, enemy);
            }
            if has_ice_edges
                && distance <= (ice_outer + hull).squared_raw()
                && distance >= ice_inner.squared_raw()
            {
                self.apply_macropyre_ice_slow(zone, enemy);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn apply_macropyre_burn(&mut self, zone: &MacropyreZone, enemy: Entity) {
        let since = self.modifiers.get(enemy).and_then(|mods| {
            mods.active().find_map(|held| match held.kind {
                Mk::Periodic {
                    effect: Ef::MACROPYRE_BURN,
                    since,
                    ..
                } if held.source == Some(zone.owner) => Some(since),
                _ => None,
            })
        });
        self.apply_ability_mod(
            enemy,
            Mk::Periodic {
                effect: Ef::MACROPYRE_BURN,
                interval_ticks: zone.burn_interval,
                amount: zone.tick_damage,
                kind: zone.damage_kind,
                is_heal: false,
                lethal: true,
                since: since.unwrap_or(self.tick),
                delta: dotaoss_core::PeriodicStats::ZERO,
                flags: ModFlags::NONE,
            },
            Some(zone.owner),
            Ab::MACROPYRE,
            Some(zone.linger_ticks),
        );
    }

    fn apply_macropyre_ice_slow(&mut self, zone: &MacropyreZone, enemy: Entity) {
        self.apply_ability_stat_mod(
            enemy,
            Mk::stat_mod(
                Ef::MACROPYRE_ICE_SLOW,
                StatDelta {
                    move_speed_pct: zone.ice_edge_slow_pct,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(zone.owner),
            Ab::MACROPYRE,
            Some(zone.ice_edge_linger_ticks.max(1)),
        );
    }

    #[inline(never)]
    pub(crate) fn teardown_jakiro(&mut self, entity: Entity, full: bool) {
        self.jakiro
            .double_troubles
            .retain(|s| s.attacker != entity && s.target != entity);
        if full {
            self.jakiro.ice_paths.retain(|p| p.owner != entity);
        }
    }
}

fn advance_along(pos: Vec2, dir: Vec2, dist: Fixed) -> Vec2 {
    let len = isqrt64(dir.length_squared());
    if len <= 0 {
        return pos;
    }
    let dx = (i128::from(dir.x.raw) * i128::from(dist.raw) / i128::from(len)) as i32;
    let dy = (i128::from(dir.y.raw) * i128::from(dist.raw) / i128::from(len)) as i32;
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.saturating_add(dx),
        },
        y: Fixed {
            raw: pos.y.raw.saturating_add(dy),
        },
    }
}
