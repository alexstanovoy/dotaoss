use dotaoss_core::heroes::pangolier::data::{
    PANGOLIER_FORTUNE_FAVORS_THE_BOLD_V, PANGOLIER_GYROSHELL_V, PANGOLIER_LUCKY_SHOT_V,
    PANGOLIER_ROLLUP_V, PANGOLIER_SHIELD_CRASH_V, PANGOLIER_SWASHBUCKLE_V,
};
use dotaoss_core::{
    BarrierKind, Control, Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, Odds,
    facing_towards, move_towards, point_ahead, rules as r, turn_towards,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::specialist::AttackPrd;
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::pangolier::{
    GYROSHELL_ROLL, GyroshellState, MAX_PANGOLIER_HOPS, MAX_PANGOLIER_ROLLS, MAX_PANGOLIER_ROLLUPS,
    MAX_PANGOLIER_SWASH, ROLLUP_ROLL, RollMotion, RollUpState, RollValues, ShieldCrashHop,
    SwashbuckleState,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Dispel, DispelPower, InstantAttackSpec, Landed, RemovalReason, UnitOrder,
    WENT_OFF, World, plain,
};

#[dotaoss_derive::kit(PangolierKit)]
impl World {
    pub fn is_pangolier_rolling(&self, u: Entity) -> bool {
        self.pangolier.rolls.iter().any(|r| r.caster == u)
    }

    pub fn is_pangolier_rolled_up(&self, u: Entity) -> bool {
        self.pangolier.rollups.iter().any(|r| r.caster == u)
    }

    /// Q — Swashbuckle: dashes to target point, slashing whoever stands on the way, and fires 4
    /// rapid line slashes applying instant attacks.
    pub fn cast_swashbuckle(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl, target) = (cast.caster, cast.level, cast.target);
        if self.pangolier_has_hop(u) {
            return None;
        }
        let (point, slash_dir) = match target {
            Target::Vector { start, end } => (Target::Pos(start), Some(facing_towards(start, end))),
            Target::Pos(_) => (target, None),
            _ => return None,
        };
        let (from, dash_target, _) = self.validate_point_cast(u, Ab::SWASHBUCKLE, point, None)?;
        let slash_dir = slash_dir.unwrap_or_else(|| {
            if from == dash_target {
                self.facing_of(u)
            } else {
                facing_towards(from, dash_target)
            }
        });
        let d = &PANGOLIER_SWASHBUCKLE_V;
        let strikes = self.lv_int(u, &d.strikes, lvl).clamp(1, 10) as u8;
        if self.is_pangolier_rolling(u) {
            self.end_gyroshell(u);
        }
        if self.is_pangolier_rolled_up(u) {
            self.end_rollup(u);
        }
        if let Some(index) = self
            .pangolier
            .swashbuckles
            .iter()
            .position(|state| state.caster == u)
        {
            self.end_swashbuckle(index);
        }
        if self.pangolier.swashbuckles.len() >= MAX_PANGOLIER_SWASH {
            self.end_swashbuckle(0);
        }
        let dash_speed = self.lv_int(u, &d.dash_speed, lvl).max(1);
        let dash_dist =
            dotaoss_core::isqrt64(from.distance_squared(dash_target)) >> Fixed::FRAC_BITS;
        let dash_ticks =
            ((dash_dist * i64::from(r::TICKS_PER_SECOND)) / i64::from(dash_speed)).max(1) as u32;
        let interval = self.lv_ticks(u, &d.attack_interval, lvl).max(1);
        let stun_ticks = dash_ticks + u32::from(strikes) * interval + 4;
        self.pangolier.swashbuckles.push(SwashbuckleState {
            caster: u,
            lvl,
            dash_target,
            slash_dir,
            dashing: true,
            strikes_left: strikes,
            next_strike_ticks: 0,
        });
        // Dota 7.42a build 6997: Swashbuckle stuns Pangolier throughout its dash and slashes.
        self.lay_stat_mod(u, Mk::Stunned, u, Ab::SWASHBUCKLE, stun_ticks);
        self.forget_walk(u);
        WENT_OFF
    }

    fn fire_swashbuckle_slash(&mut self, caster: Entity, lvl: usize, dir: Angle, scale_bp: u16) {
        let Some(origin) = self.pos(caster) else {
            return;
        };
        let d = &PANGOLIER_SWASHBUCKLE_V;
        let range = self.lv_int(caster, &d.range, lvl);
        let radius = self.ability_reach(
            caster,
            Ab::SWASHBUCKLE,
            self.lv_int(caster, &d.start_radius, lvl),
        );
        let end = point_ahead(origin, dir, Fixed::from_int(range));
        let targets = self.enemy_area_targets(
            caster,
            origin,
            dotaoss_sim::game::Radius::aoe(range + radius.to_int()),
            true,
        );
        for enemy in targets {
            if !self.pos(enemy).is_some_and(|point| {
                dotaoss_core::segment_distance_squared(point, origin, end) <= radius.squared_raw()
            }) {
                continue;
            }
            self.slash(caster, enemy, lvl, scale_bp);
        }
    }

    fn slash(&mut self, caster: Entity, enemy: Entity, lvl: usize, scale_bp: u16) {
        let d = &PANGOLIER_SWASHBUCKLE_V;
        let base_dmg = self.lv_int(caster, &d.damage, lvl);
        let atk_pct = self.lv_int(caster, &d.attack_damage, lvl);
        let hero_atk = self.stats.get(caster).map_or(0, |s| s.damage);
        let slash_dmg = (base_dmg + (hero_atk * atk_pct) / 100).max(1);
        let potency = self.lv_int(caster, &d.potency, lvl).clamp(0, 100) as u8;
        let mut spec = InstantAttackSpec::with_procs(caster, enemy, dotaoss_core::Credit::Attack);
        spec.damage_override = Some(slash_dmg);
        spec.damage_scale_bp = scale_bp;
        spec.item_potency = Some(ItemPotency::from_percent(potency));
        self.perform_instant_attack(spec);
        let slow_dur = self.lv_ticks(caster, &d.slow_duration, lvl);
        let slow = self.laid_stat(Ef::SWASHBUCKLE_SLOW, caster, lvl).delta;
        if slow_dur > 0 && slow.move_speed_bp < 0 {
            let slow_mod = Mk::stat_mod(Ef::SWASHBUCKLE_SLOW, slow, ModFlags::NONE);
            self.lay_mod(enemy, slow_mod, caster, Ab::SWASHBUCKLE, slow_dur);
        }
    }

    /// Dota 7.42a (build 7029): a dash slashes once every enemy whose body its line runs into.
    fn slash_through(&mut self, caster: Entity, lvl: usize, from: Vec2, to: Vec2) {
        let stride = dotaoss_core::isqrt64(from.distance_squared(to)) >> Fixed::FRAC_BITS;
        let around = dotaoss_sim::game::Radius::fixed(stride as i32 + 1);
        for enemy in self.enemy_area_targets(caster, from, around, true) {
            let body = self.hull.get(enemy).map_or(Fixed::ZERO, |hull| hull.bound);
            // One it already stands in was slashed as it ran in.
            let runs_into = self.pos(enemy).is_some_and(|at| {
                !at.within(from, body)
                    && dotaoss_core::segment_distance_squared(at, from, to) <= body.squared_raw()
            });
            if runs_into {
                self.slash(caster, enemy, lvl, r::NOMINAL_BP as u16);
            }
        }
    }

    /// W — Shield Crash: forward hop dealing AoE Physical damage and granting an all-damage barrier.
    pub fn cast_shield_crash(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        if let Some(index) = self
            .pangolier
            .swashbuckles
            .iter()
            .position(|state| state.caster == u)
        {
            self.end_swashbuckle(index);
        }
        let start = self.pos(u)?;
        let jump_duration = if self.is_pangolier_rolling(u) {
            &PANGOLIER_SHIELD_CRASH_V.jump_duration_gyroshell
        } else {
            &PANGOLIER_SHIELD_CRASH_V.jump_duration
        };
        let total = self.lv_ticks(u, jump_duration, lvl).max(1) as u16;
        let dest = if self.is_pangolier_rolled_up(u) || self.rooted_or_leashed(u) {
            start
        } else if let Some(roll) = self.pangolier.rolls.iter().find(|r| r.caster == u) {
            let roll_speed = self
                .lv_int(u, &PANGOLIER_GYROSHELL_V.forward_move_speed, roll.lvl)
                .max(1);
            let travel =
                Fixed::from_ratio(roll_speed * i32::from(total), r::TICKS_PER_SECOND as i32);
            point_ahead(start, self.facing_of(u), travel)
        } else {
            let dist = self.lv_int(u, &PANGOLIER_SHIELD_CRASH_V.jump_horizontal_distance, lvl);
            if dist > 0 {
                point_ahead(start, self.facing_of(u), Fixed::from_int(dist))
            } else {
                start
            }
        };
        if let Some(index) = self.pangolier.hops.iter().position(|hop| hop.caster == u) {
            self.cancel_shield_crash(index);
        }
        if self.pangolier.hops.len() >= MAX_PANGOLIER_HOPS {
            self.cancel_shield_crash(0);
        }
        self.pangolier.hops.push(ShieldCrashHop {
            caster: u,
            lvl,
            start,
            dest,
            elapsed: 0,
            total,
        });
        let hop_mod = Mk::Marker {
            effect: Ef::SHIELD_CRASH_JUMP,
        };
        self.lay_mod(u, hop_mod, u, Ab::SHIELD_CRASH, u32::from(total) + 2);
        self.handoff_forced_motion_to_owner(u);
        self.forget_walk(u);
        self.ensure_stats(u);
        WENT_OFF
    }

    fn cancel_shield_crash(&mut self, index: usize) {
        let caster = self.pangolier.hops.remove(index).caster;
        self.clear_shield_crash_jump(caster);
        self.ensure_stats(caster);
        if let Some(at) = self.pos(caster) {
            self.land_forced_move(caster, at);
        }
    }

    fn clear_shield_crash_jump(&mut self, caster: Entity) {
        self.remove_effect(caster, RemovalReason::Replaced, Ef::SHIELD_CRASH_JUMP);
    }

    fn land_shield_crash(&mut self, hop: ShieldCrashHop) {
        let u = hop.caster;
        self.clear_shield_crash_jump(u);
        if !self.alive(u) {
            return;
        }
        self.ensure_stats(u);
        let landing = self.land_forced_move(u, hop.dest);
        let d = &PANGOLIER_SHIELD_CRASH_V;
        let radius = self.lv_int(u, &d.radius, hop.lvl);
        let dmg = self.lv_int(u, &d.damage, hop.lvl);
        let base_shield = self.lv_int(u, &d.base_shield, hop.lvl);
        let hero_shield = self.lv_int(u, &d.hero_shield, hop.lvl);
        let dur = self.lv_ticks(u, &d.duration, hop.lvl);
        let enemies =
            self.enemy_area_targets(u, landing, dotaoss_sim::game::Radius::aoe(radius), true);
        let mut hero_hits = 0i32;
        for v in enemies {
            if self.is_non_illusion_hero(v) {
                hero_hits += 1;
            }
            self.push_spell_hit(Some(u), Ab::SHIELD_CRASH, v, dmg, Dk::Physical);
        }
        let total_barrier = base_shield + if hero_hits > 0 { hero_shield } else { 0 };
        if total_barrier > 0 {
            let existing: i32 = self.modifiers.get(u).map_or(0, |mods| {
                mods.active()
                    .filter_map(|held| match held.kind {
                        Mk::Barrier {
                            effect: Ef::SHIELD_CRASH_BUFF,
                            remaining,
                            ..
                        } => Some(remaining),
                        _ => None,
                    })
                    .sum()
            });
            let barrier = Mk::Barrier {
                effect: Ef::SHIELD_CRASH_BUFF,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::All,
                remaining: existing.saturating_add(total_barrier),
            };
            self.lay_mod(u, barrier, u, Ab::SHIELD_CRASH, dur);
        }
        if self.has_scepter(u)
            && let Some(swash_lvl) = self.learned_rank(u, Ab::SWASHBUCKLE)
        {
            let out_pct = self.lv_int(u, &d.scepter_damage_outgoing_tooltip, hop.lvl);
            let scale_bp = ((out_pct.clamp(1, 200) as u32) * 100) as u16;
            let base_facing = self.facing_of(u);
            for q in 0..4u16 {
                let dir = Angle {
                    brads: base_facing.brads.wrapping_add(q.wrapping_mul(16384)),
                };
                self.fire_swashbuckle_slash(u, swash_lvl, dir, scale_bp);
                self.fire_swashbuckle_slash(u, swash_lvl, dir, scale_bp);
            }
        }
        self.ensure_stats(u);
    }

    #[inline(never)]
    pub fn on_damage_pangolier(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(source) = blow.source else { continue };
            if blow.reflected || blow.removal || !self.hostile(source, blow.target) {
                continue;
            }
            if blow.attack && self.is_hero(source) {
                self.trigger_rollup_roll_away(blow.target, source);
            }
            if blow.amount > 0
                && self.alive(blow.target)
                && (blow.attack
                    || (blow.spell
                        && matches!(blow.inflictor, Some(dotaoss_proto::Inflictor::Ability(_)))))
            {
                self.try_lucky_shot(source, blow.target);
            }
        }
    }

    fn try_lucky_shot(&mut self, by: Entity, on: Entity) {
        if !self.passive_active(by, Ab::LUCKY_SHOT) || self.wears_illusion(by) {
            return;
        }
        let lvl = self.carried_level(by, Ab::LUCKY_SHOT);
        if lvl == 0 {
            return;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return;
        };
        if dotaoss_core::kind_def(kind).structure
            || matches!(kind, UnitKind::Ward | UnitKind::Courier)
        {
            return;
        }
        let idx = usize::from(lvl - 1);
        let d = &PANGOLIER_LUCKY_SHOT_V;
        let chance = self.lv_int(by, &d.chance_pct, idx).clamp(0, 100) as u8;
        if !self.roll_attack_prd(by, on, AttackPrd::LuckyShot, Odds::percent(chance)) {
            return;
        }
        let dur = self.lv_ticks(by, &d.duration, idx);
        let debuff = self.laid_mod(Ef::LUCKY_SHOT, by, idx);
        self.lay_stat_mod(on, debuff, by, Ab::LUCKY_SHOT, dur);
    }

    /// D (Shard) — Roll Up: curls into a stationary debuff-immune ball, pausing Rolling Thunder.
    pub fn cast_rollup(&mut self, cast: CastCx) -> CastResult {
        let u = cast.caster;
        if self.is_pangolier_rolled_up(u) {
            return None;
        }
        let d = &PANGOLIER_ROLLUP_V;
        let dur = self.lv_ticks(u, &d.duration, 0).max(1) as u16;
        if self.pangolier.rollups.len() >= MAX_PANGOLIER_ROLLUPS {
            self.end_rollup(self.pangolier.rollups[0].caster);
        }
        self.remove_effect(u, RemovalReason::Replaced, Ef::GYROSHELL);
        self.pangolier.rollups.push(RollUpState {
            caster: u,
            ticks_left: dur,
            swapped: false,
            cd_end_tick: 0,
            rolling: None,
            roll_ticks: 0,
        });
        // Roll Up holds Pangolier still on its own (see [`World::pangolier_owns_movement`]),
        // not as a hostile root: Rolling Thunder and Shield Crash stay castable in it.
        let rollup_mod = self.laid_mod(Ef::ROLLUP, u, 0);
        self.lay_mod(u, rollup_mod, u, Ab::ROLLUP, u32::from(dur));
        self.forget_walk(u);
        self.ensure_stats(u);
        WENT_OFF
    }

    /// End Roll Up early.
    pub fn cast_rollup_stop(&mut self, cast: CastCx) -> CastResult {
        let u = cast.caster;
        plain(self.is_pangolier_rolled_up(u))
    }

    pub fn finish_pangolier_slot_cast(&mut self, unit: Entity, ability: Ab) {
        match ability {
            Ab::ROLLUP_STOP => self.end_rollup(unit),
            Ab::GYROSHELL_STOP => self.end_gyroshell(unit),
            _ => {}
        }
    }

    pub fn refresh_rollup_cooldown(&mut self, unit: Entity) {
        if let Some(state) = self
            .pangolier
            .rollups
            .iter_mut()
            .find(|state| state.caster == unit)
        {
            state.cd_end_tick = 0;
        }
    }

    fn end_rollup(&mut self, u: Entity) {
        let Some(index) = self
            .pangolier
            .rollups
            .iter()
            .position(|state| state.caster == u)
        else {
            return;
        };
        let state = self.pangolier.rollups.remove(index);
        self.swap_ability_slot_out(u, Ab::ROLLUP_STOP, Ab::ROLLUP, state.cd_end_tick);
        if state.rolling.is_some()
            && let Some(pos) = self.pos(u)
        {
            self.land_forced_move(u, pos);
        }
        self.remove_effect(u, RemovalReason::Replaced, Ef::ROLLUP);
        if let Some(roll) = self.pangolier.rolls.iter().find(|roll| roll.caster == u) {
            self.lay_mod(
                u,
                self.gyroshell_mod(u, roll.lvl),
                u,
                Ab::GYROSHELL,
                u32::from(roll.ticks_left).max(1),
            );
        }
        self.ensure_stats(u);
    }

    fn gyroshell_mod(&self, caster: Entity, lvl: usize) -> dotaoss_core::DeltaModifier {
        Mk::stat_mod(
            Ef::GYROSHELL,
            self.laid_stat(Ef::GYROSHELL, caster, lvl).delta,
            ModFlags::UNSLOWABLE,
        )
    }

    /// R — Rolling Thunder: basic dispel, debuff immunity, and steerable knockback/stun roll.
    pub fn cast_gyroshell(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        let d = &PANGOLIER_GYROSHELL_V;
        self.dispel(u, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.lv_ticks(u, &d.duration, lvl).max(1) as u16;
        let facing = self.facing_of(u);
        let start_speed = self
            .stats
            .get(u)
            .map_or(0, |s| s.shown_move_speed().to_int());
        if self.is_pangolier_rolling(u) {
            self.end_gyroshell(u);
        }
        if self.pangolier.rolls.len() >= MAX_PANGOLIER_ROLLS {
            self.end_gyroshell(self.pangolier.rolls[0].caster);
        }
        self.pangolier.rolls.push(GyroshellState {
            caster: u,
            lvl,
            motion: RollMotion::with_speed(facing, start_speed),
            ticks_left: dur,
            swapped: false,
            cd_end_tick: 0,
        });
        self.lay_mod(
            u,
            self.gyroshell_mod(u, lvl),
            u,
            Ab::GYROSHELL,
            u32::from(dur),
        );
        self.forget_walk(u);
        self.ensure_stats(u);
        WENT_OFF
    }

    /// Stop Rolling Thunder immediately.
    pub fn cast_gyroshell_stop(&mut self, cast: CastCx) -> CastResult {
        let u = cast.caster;
        plain(self.is_pangolier_rolling(u))
    }

    fn end_gyroshell(&mut self, u: Entity) {
        let cd_end = self
            .pangolier
            .rolls
            .iter()
            .find(|r| r.caster == u)
            .map(|r| r.cd_end_tick);
        self.pangolier.rolls.retain(|r| r.caster != u);
        if let Some(cd) = cd_end {
            self.swap_ability_slot_out(u, Ab::GYROSHELL_STOP, Ab::GYROSHELL, cd);
        }
        self.remove_effect(u, RemovalReason::Replaced, Ef::GYROSHELL);
        if let Some(pos) = self.pos(u) {
            self.land_forced_move(u, pos);
        }
        self.ensure_stats(u);
    }

    #[inline(never)]
    pub fn tick_pangolier(&mut self) {
        self.tick_pangolier_fortune_aura();
        self.tick_pangolier_swashbuckles();
        self.tick_pangolier_rollups();
        self.tick_pangolier_rolls();
        self.tick_pangolier_hops();
    }

    fn tick_pangolier_fortune_aura(&mut self) {
        if !beats(self.tick, period_of(6_u32)) {
            return;
        }
        let d = &PANGOLIER_FORTUNE_FAVORS_THE_BOLD_V;
        let bearers: Vec<(Entity, Vec2, i32)> = self
            .seats
            .iter()
            .filter_map(|seat| {
                let u = seat.unit?;
                if !self.alive(u)
                    || !self.passive_active(u, Ab::FORTUNE_FAVORS_THE_BOLD)
                    || self.is_out_of_world(u)
                    || !self.has_ability_or_innate(u, Ab::FORTUNE_FAVORS_THE_BOLD)
                {
                    return None;
                }
                let pos = self.pos(u)?;
                let radius = self.lv_int(u, &d.aura_radius, 0);
                Some((u, pos, radius))
            })
            .collect();
        for (u, pos, radius) in bearers {
            let enemies =
                self.enemy_area_targets(u, pos, dotaoss_sim::game::Radius::aoe(radius), true);
            for v in enemies {
                let debuff = Mk::Marker {
                    effect: Ef::FORTUNE_FAVORS_THE_BOLD,
                };
                self.lay_stat_mod(v, debuff, u, Ab::FORTUNE_FAVORS_THE_BOLD, 15);
            }
        }
    }

    fn clear_swashbuckle_stun(&mut self, caster: Entity) {
        self.remove_stat_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind == Mk::Stunned
                && h.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::SWASHBUCKLE))
                && h.source == Some(caster)
        });
    }

    fn externally_stunned_during_swashbuckle(&self, caster: Entity) -> bool {
        let immune = self.is_debuff_immune(caster);
        self.modifiers.get(caster).is_some_and(|mods| {
            mods.active().any(|h| {
                let own_swash = h.kind == Mk::Stunned
                    && h.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::SWASHBUCKLE))
                    && h.source == Some(caster);
                !own_swash
                    && !(immune && h.is_hostile() && !h.pierces_immunity())
                    && h.kind.controls(Control::Stun)
            })
        })
    }

    fn end_swashbuckle(&mut self, index: usize) {
        let state = self.pangolier.swashbuckles.remove(index);
        self.clear_swashbuckle_stun(state.caster);
        if state.dashing
            && let Some(at) = self.pos(state.caster)
        {
            self.land_forced_move(state.caster, at);
        }
    }

    fn tick_pangolier_swashbuckles(&mut self) {
        if self.pangolier.swashbuckles.is_empty() {
            return;
        }
        let d = &PANGOLIER_SWASHBUCKLE_V;
        let mut i = 0;
        while i < self.pangolier.swashbuckles.len() {
            let s = self.pangolier.swashbuckles[i];
            if !self.alive(s.caster)
                || self.externally_stunned_during_swashbuckle(s.caster)
                || self.is_cycloned(s.caster)
                || self.is_out_of_world(s.caster)
                || self.pangolier_has_hop(s.caster)
            {
                self.end_swashbuckle(i);
                continue;
            }
            if s.dashing {
                let speed = self.lv_int(s.caster, &d.dash_speed, s.lvl).max(1);
                let step = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
                let cur = self.pos(s.caster).unwrap_or(s.dash_target);
                let next = move_towards(cur, s.dash_target, step);
                self.slash_through(s.caster, s.lvl, cur, next);
                if let Some(tr) = self.transform.get_mut(s.caster) {
                    tr.step_to(next);
                    tr.facing = s.slash_dir;
                }
                if next == s.dash_target {
                    self.land_forced_move(s.caster, s.dash_target);
                    self.pangolier.swashbuckles[i].dashing = false;
                    self.pangolier.swashbuckles[i].next_strike_ticks = 0;
                }
                i += 1;
                continue;
            }
            if self.pangolier.swashbuckles[i].next_strike_ticks > 0 {
                self.pangolier.swashbuckles[i].next_strike_ticks -= 1;
                i += 1;
                continue;
            }
            self.fire_swashbuckle_slash(s.caster, s.lvl, s.slash_dir, r::NOMINAL_BP as u16);
            let interval = self.lv_ticks(s.caster, &d.attack_interval, s.lvl).max(1) as u16;
            self.pangolier.swashbuckles[i].strikes_left = s.strikes_left.saturating_sub(1);
            self.pangolier.swashbuckles[i].next_strike_ticks = interval;
            if self.pangolier.swashbuckles[i].strikes_left == 0 {
                self.end_swashbuckle(i);
            } else {
                i += 1;
            }
        }
    }

    fn tick_pangolier_hops(&mut self) {
        if self.pangolier.hops.is_empty() {
            return;
        }
        let mut landed = Vec::new();
        let mut i = 0;
        while i < self.pangolier.hops.len() {
            let caster = self.pangolier.hops[i].caster;
            if !self.alive(caster)
                || self.has_effect(caster, Ef::ENIGMA_BLACK_HOLE)
                || self.is_cycloned(caster)
                || self.is_out_of_world(caster)
                || self.held_by_hook(caster)
            {
                self.pangolier.hops.remove(i);
                self.clear_shield_crash_jump(caster);
                self.ensure_stats(caster);
                continue;
            }
            if self.rooted_or_leashed(caster)
                && let Some(cur) = self.pos(caster)
            {
                let hop = &mut self.pangolier.hops[i];
                hop.start = cur;
                hop.dest = cur;
            }
            let hop = &mut self.pangolier.hops[i];
            hop.elapsed = hop.elapsed.saturating_add(1);
            let cur_elapsed = hop.elapsed;
            let total = hop.total.max(1);
            let next = Vec2 {
                x: Fixed {
                    raw: hop.start.x.raw
                        + ((i64::from(hop.dest.x.raw) - i64::from(hop.start.x.raw))
                            * i64::from(cur_elapsed)
                            / i64::from(total)) as i32,
                },
                y: Fixed {
                    raw: hop.start.y.raw
                        + ((i64::from(hop.dest.y.raw) - i64::from(hop.start.y.raw))
                            * i64::from(cur_elapsed)
                            / i64::from(total)) as i32,
                },
            };
            if let Some(tr) = self.transform.get_mut(caster) {
                tr.step_to(next);
            }
            if cur_elapsed >= total {
                landed.push(self.pangolier.hops.remove(i));
            } else {
                i += 1;
            }
        }
        for hop in landed {
            self.land_shield_crash(hop);
        }
    }

    fn trigger_rollup_roll_away(&mut self, caster: Entity, attacker: Entity) {
        let Some(index) = self
            .pangolier
            .rollups
            .iter()
            .position(|state| state.caster == caster && state.rolling.is_none())
        else {
            return;
        };
        if !self.alive(caster) || self.is_out_of_world(caster) || self.pangolier_has_hop(caster) {
            return;
        }
        let Some((from, at)) = self.pos(attacker).zip(self.pos(caster)) else {
            return;
        };
        let facing = if from == at {
            self.facing_of(caster)
        } else {
            facing_towards(from, at)
        };
        let duration = self.lv_ticks(caster, &PANGOLIER_ROLLUP_V.rollup_bounce_duration, 0);
        let state = &mut self.pangolier.rollups[index];
        state.rolling = Some(RollMotion::new(facing));
        state.roll_ticks = duration.max(1) as u16;
    }

    fn tick_pangolier_rollups(&mut self) {
        let mut done = Vec::new();
        for index in 0..self.pangolier.rollups.len() {
            let caster = self.pangolier.rollups[index].caster;
            if !self.pangolier.rollups[index].swapped {
                let cooldown = self.swap_ability_slot_in(caster, Ab::ROLLUP, Ab::ROLLUP_STOP);
                let state = &mut self.pangolier.rollups[index];
                state.swapped = true;
                state.cd_end_tick = cooldown;
            }
            let state = &mut self.pangolier.rollups[index];
            state.ticks_left = state.ticks_left.saturating_sub(1);
            if state.ticks_left == 0 || !self.alive(caster) || !self.has_effect(caster, Ef::ROLLUP)
            {
                done.push(caster);
                continue;
            }
            self.advance_rollup(index, caster);
        }
        for caster in done {
            self.end_rollup(caster);
        }
    }

    fn advance_rollup(&mut self, index: usize, caster: Entity) {
        if self.pangolier_has_hop(caster) || self.is_out_of_world(caster) {
            return;
        }
        let Some(mut motion) = self.pangolier.rollups[index].rolling else {
            return;
        };
        self.advance_roll(caster, Ab::ROLLUP, &ROLLUP_ROLL, 0, &mut motion);
        let state = &mut self.pangolier.rollups[index];
        state.roll_ticks = state.roll_ticks.saturating_sub(1);
        state.rolling = (state.roll_ticks > 0).then_some(motion);
        if state.rolling.is_none()
            && let Some(at) = self.pos(caster)
        {
            self.land_forced_move(caster, at);
        }
    }

    fn apply_roll_hits(
        &mut self,
        caster: Entity,
        ability: Ab,
        values: &RollValues,
        lvl: usize,
        pos: Vec2,
    ) {
        let radius = self.lv_int(caster, values.hit_radius, lvl);
        let knockback = self.lv_int(caster, values.knockback_radius, lvl);
        let roll_level = self
            .carried_level(caster, Ab::GYROSHELL)
            .max(self.carried_level(caster, Ab::GYROSHELL_STOP));
        let stun_level = if ability == Ab::ROLLUP {
            usize::from(roll_level.saturating_sub(1))
        } else {
            lvl
        };
        let stun_ticks = self.lv_ticks(caster, values.stun_duration, stun_level);
        let damage = self.roll_collision_damage(caster, roll_level, ability == Ab::GYROSHELL);
        for victim in
            self.enemy_area_targets(caster, pos, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            let still_stunned = self.modifiers.get(victim).is_some_and(|modifiers| {
                modifiers.active().any(|held| {
                    held.source == Some(caster) && held.kind.effect_id() == Ef::GYROSHELL_STUNNED
                })
            });
            if still_stunned {
                continue;
            }
            if damage > 0 {
                self.push_spell_hit(Some(caster), ability, victim, damage, values.damage_kind);
            }
            let stun = Mk::Marker {
                effect: Ef::GYROSHELL_STUNNED,
            };
            self.lay_mod(victim, stun, caster, ability, stun_ticks);
            if self.blocks_instant_effect(victim, false) {
                continue;
            }
            let knockback_ticks = if ability == Ab::GYROSHELL {
                dotaoss_data::measured::GYROSHELL_KNOCKBACK_TICKS
            } else {
                self.lv_ticks(caster, values.jump_recover_time, lvl).max(1)
            };
            self.push_unit_away(caster, victim, ability, pos, knockback, knockback_ticks);
        }
    }

    fn roll_collision_damage(&self, caster: Entity, roll_level: u8, include_attack: bool) -> i32 {
        let Some(level) = roll_level.checked_sub(1).map(usize::from) else {
            return 0;
        };
        let data = &PANGOLIER_GYROSHELL_V;
        let base = self.lv_int(caster, &data.ability_damage, level);
        if !include_attack {
            return base;
        }
        let attack = self.stats.get(caster).map_or(0, |stats| stats.damage);
        base + attack * self.lv_int(caster, &data.damage_pct, level) / 100
    }

    fn advance_roll(
        &mut self,
        caster: Entity,
        ability: Ab,
        values: &RollValues,
        lvl: usize,
        motion: &mut RollMotion,
    ) {
        let Some(at) = self.pos(caster) else { return };
        if motion.bounce_ticks > 0 {
            self.advance_roll_bounce(caster, motion);
            return;
        }
        let ramp = values.ramp_up_time.map_or(1, |ramp_up_time| {
            self.lv_ticks(caster, ramp_up_time, lvl).max(1) as u16
        });
        motion.ramp_ticks = motion.ramp_ticks.saturating_add(1).min(ramp);
        let boosted = motion.ramp_ticks < ramp;
        if let Some(aim) = self
            .roll_steering_target(caster, ability)
            .filter(|&aim| aim != at)
        {
            let turn_rate = if boosted {
                values.turn_rate_boosted
            } else {
                values.turn_rate
            };
            let rate = self.lv_int(caster, turn_rate, lvl).max(1);
            let brads = ((rate * 65_536) / (360 * r::TICKS_PER_SECOND as i32)).max(1) as u16;
            motion.facing = turn_towards(motion.facing, facing_towards(at, aim), brads);
        }
        let speed = self.lv_int(caster, values.forward_move_speed, lvl).max(1);
        let start_speed = if values.ramp_up_time.is_some() {
            motion.start_speed.clamp(0, speed)
        } else {
            speed
        };
        let speed_num = i64::from(start_speed) * i64::from(ramp)
            + i64::from(speed - start_speed) * i64::from(motion.ramp_ticks);
        let step = Fixed::from_ratio(
            speed_num as i32,
            r::TICKS_PER_SECOND as i32 * i32::from(ramp),
        );
        let next = point_ahead(at, motion.facing, step);
        if self.roll_path_clear(caster, at, next) {
            if let Some(transform) = self.transform.get_mut(caster) {
                transform.step_to(next);
                transform.facing = motion.facing;
            }
            let radius = self.lv_int(caster, values.hit_radius, lvl);
            self.fell_trees_along(at, next, radius, caster);
            self.apply_roll_hits(caster, ability, values, lvl, next);
        } else {
            motion.bounce = Some(self.roll_bounce_direction(caster, at, next, motion.facing));
            motion.bounce_ticks = self.lv_ticks(caster, values.bounce_duration, lvl).max(1) as u16;
        }
    }

    fn roll_steering_target(&self, caster: Entity, ability: Ab) -> Option<Vec2> {
        if let Some(UnitOrder::Move { pos }) = self.orders.get(caster).map(|orders| orders.current)
        {
            return Some(pos);
        }
        if ability == Ab::GYROSHELL
            && let Some(pending @ dotaoss_sim::game::PendingCast::Ability { slot, .. }) =
                self.pending_cast(caster)
            && self.ability_in(caster, slot) == Ab::SWASHBUCKLE
        {
            return self.cast_spot(caster, pending);
        }
        None
    }

    fn roll_path_clear(&self, caster: Entity, from: Vec2, to: Vec2) -> bool {
        let mut obstacles = self.walking_obstacles(caster, &[]);
        obstacles.field = &self.tree_clearance;
        self.tree_clearance.walkable(to) && obstacles.map_clear(from, to, Fixed::ZERO)
    }

    fn roll_bounce_direction(&self, caster: Entity, at: Vec2, next: Vec2, facing: Angle) -> Angle {
        let x_clear = self.roll_path_clear(caster, at, Vec2 { x: next.x, y: at.y });
        let y_clear = self.roll_path_clear(caster, at, Vec2 { x: at.x, y: next.y });
        let brads = match (x_clear, y_clear) {
            (true, false) => facing.brads.wrapping_neg(),
            (false, true) => 32_768u16.wrapping_sub(facing.brads),
            _ => facing.brads.wrapping_add(32_768),
        };
        Angle { brads }
    }

    fn advance_roll_bounce(&mut self, caster: Entity, motion: &mut RollMotion) {
        let Some(target) = motion.bounce else { return };
        let rate = dotaoss_core::facing_gap(motion.facing, target).div_ceil(motion.bounce_ticks);
        motion.facing = turn_towards(motion.facing, target, rate);
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.facing = motion.facing;
        }
        motion.bounce_ticks -= 1;
        if motion.bounce_ticks == 0 {
            motion.bounce = None;
            motion.ramp_ticks = 0;
        }
    }

    fn tick_pangolier_rolls(&mut self) {
        let mut done = Vec::new();
        for index in 0..self.pangolier.rolls.len() {
            let caster = self.pangolier.rolls[index].caster;
            if !self.pangolier.rolls[index].swapped {
                let cooldown = self.swap_ability_slot_in(caster, Ab::GYROSHELL, Ab::GYROSHELL_STOP);
                let roll = &mut self.pangolier.rolls[index];
                roll.swapped = true;
                roll.cd_end_tick = cooldown;
            }
            if !self.alive(caster) {
                done.push(caster);
                continue;
            }
            if self.is_pangolier_rolled_up(caster) {
                continue;
            }
            let (ticks_left, lvl, mut motion) = {
                let roll = &mut self.pangolier.rolls[index];
                roll.ticks_left = roll.ticks_left.saturating_sub(1);
                (roll.ticks_left, roll.lvl, roll.motion)
            };
            if ticks_left == 0 || !self.has_effect(caster, Ef::GYROSHELL) {
                done.push(caster);
                continue;
            }
            if !self.pangolier_has_hop(caster) && !self.is_out_of_world(caster) {
                self.advance_roll(caster, Ab::GYROSHELL, &GYROSHELL_ROLL, lvl, &mut motion);
                self.pangolier.rolls[index].motion = motion;
            }
        }
        for caster in done {
            self.end_gyroshell(caster);
        }
    }

    /// Cleans up all Pangolier runtime state for `entity` on death, reincarnation, or `ResetHero`.
    #[inline(never)]
    pub fn teardown_pangolier(&mut self, entity: Entity, _full: bool) {
        if let Some(r) = self.pangolier.rolls.iter().find(|r| r.caster == entity) {
            let cd = r.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::GYROSHELL_STOP, Ab::GYROSHELL, cd);
        }
        if let Some(r) = self.pangolier.rollups.iter().find(|r| r.caster == entity) {
            let cd = r.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::ROLLUP_STOP, Ab::ROLLUP, cd);
        }
        self.clear_swashbuckle_stun(entity);
        self.pangolier.swashbuckles.retain(|s| s.caster != entity);
        self.pangolier.hops.retain(|h| h.caster != entity);
        self.pangolier.rolls.retain(|r| r.caster != entity);
        self.pangolier.rollups.retain(|r| r.caster != entity);
    }
}
