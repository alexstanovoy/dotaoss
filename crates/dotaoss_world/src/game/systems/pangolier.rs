//! Pangolier (`npc_dota_hero_pangolier`) — Dota 7.42:
//! - Q — Swashbuckle (`pangolier_swashbuckle`)
//! - W — Shield Crash (`pangolier_shield_crash`, Scepter 4-way Swashbuckle slashes)
//! - E — Lucky Shot (`pangolier_lucky_shot`, breakable PRNG armor + AS slow)
//! - D (Shard) — Roll Up (`pangolier_rollup`) + Stop (`pangolier_rollup_stop`)
//! - R — Rolling Thunder (`pangolier_gyroshell`) + Stop (`pangolier_gyroshell_stop`)
//! - Innate — Fortune Favors the Bold (`pangolier_fortune_favors_the_bold`, breakable aura)

use dotaoss_core::{
    BarrierKind, Control, Dispel as CoreDispel, ItemPotency, Lv, ModFlags, ModifierKind as Mk,
    Odds, facing_towards, move_towards, point_ahead, rules as r, turn_towards,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::specialist::AttackPrd;
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, InstantAttackSpec, Landed, RemovalReason, UnitOrder, World,
};
use dotaoss_core::heroes::pangolier::data::{
    PANGOLIER_FORTUNE_FAVORS_THE_BOLD_V, PANGOLIER_GYROSHELL_V, PANGOLIER_LUCKY_SHOT_V,
    PANGOLIER_ROLLUP_V, PANGOLIER_SHIELD_CRASH_V, PANGOLIER_SWASHBUCKLE_V,
};

/// What a roll reads: Gyroshell and Roll Up share a motion and carry the same numbers under
/// different rows.
struct RollValues {
    hit_radius: &'static Lv,
    knockback_radius: &'static Lv,
    stun_duration: &'static Lv,
    jump_recover_time: &'static Lv,
    /// Only Gyroshell ramps its speed up.
    ramp_up_time: Option<&'static Lv>,
    turn_rate_boosted: &'static Lv,
    turn_rate: &'static Lv,
    forward_move_speed: &'static Lv,
    bounce_duration: &'static Lv,
    damage_kind: Dk,
}

const GYROSHELL_ROLL: RollValues = RollValues {
    hit_radius: &PANGOLIER_GYROSHELL_V.hit_radius,
    knockback_radius: &PANGOLIER_GYROSHELL_V.knockback_radius,
    stun_duration: &PANGOLIER_GYROSHELL_V.stun_duration,
    jump_recover_time: &PANGOLIER_GYROSHELL_V.jump_recover_time,
    ramp_up_time: Some(&PANGOLIER_GYROSHELL_V.move_speed_ramp_up_time),
    turn_rate_boosted: &PANGOLIER_GYROSHELL_V.turn_rate_boosted,
    turn_rate: &PANGOLIER_GYROSHELL_V.turn_rate,
    forward_move_speed: &PANGOLIER_GYROSHELL_V.forward_move_speed,
    bounce_duration: &PANGOLIER_GYROSHELL_V.bounce_duration,
    damage_kind: Dk::Physical,
};

const ROLLUP_ROLL: RollValues = RollValues {
    hit_radius: &PANGOLIER_ROLLUP_V.hit_radius,
    knockback_radius: &PANGOLIER_ROLLUP_V.knockback_radius,
    stun_duration: &PANGOLIER_ROLLUP_V.stun_duration,
    jump_recover_time: &PANGOLIER_ROLLUP_V.jump_recover_time,
    ramp_up_time: None,
    turn_rate_boosted: &PANGOLIER_ROLLUP_V.turn_rate_boosted,
    turn_rate: &PANGOLIER_ROLLUP_V.turn_rate,
    forward_move_speed: &PANGOLIER_ROLLUP_V.forward_move_speed,
    bounce_duration: &PANGOLIER_ROLLUP_V.bounce_duration,
    damage_kind: Dk::Magical,
};

const MAX_PANGOLIER_SWASH: usize = 16;
const MAX_PANGOLIER_HOPS: usize = 16;
const MAX_PANGOLIER_ROLLS: usize = 16;
const MAX_PANGOLIER_ROLLUPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct SwashbuckleState {
    pub caster: Entity,
    pub lvl: usize,
    pub dash_target: Vec2,
    pub slash_dir: Angle,
    pub dashing: bool,
    pub strikes_left: u8,
    pub next_strike_ticks: u16,
}

impl StateHash for SwashbuckleState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.dash_target.state_hash(fnv);
        self.slash_dir.state_hash(fnv);
        self.dashing.state_hash(fnv);
        self.strikes_left.state_hash(fnv);
        self.next_strike_ticks.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct ShieldCrashHop {
    pub caster: Entity,
    pub lvl: usize,
    pub start: Vec2,
    pub dest: Vec2,
    pub elapsed: u16,
    pub total: u16,
}

impl StateHash for ShieldCrashHop {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.start.state_hash(fnv);
        self.dest.state_hash(fnv);
        self.elapsed.state_hash(fnv);
        self.total.state_hash(fnv);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct GyroshellState {
    pub caster: Entity,
    pub lvl: usize,
    pub motion: RollMotion,
    pub ticks_left: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl StateHash for GyroshellState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.motion.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct RollUpState {
    pub caster: Entity,
    pub ticks_left: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
    pub rolling: Option<RollMotion>,
    pub roll_ticks: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RollMotion {
    pub facing: Angle,
    pub bounce: Option<Angle>,
    pub bounce_ticks: u16,
    pub ramp_ticks: u16,
}

impl RollMotion {
    fn new(facing: Angle) -> Self {
        Self {
            facing,
            bounce: None,
            bounce_ticks: 0,
            ramp_ticks: 0,
        }
    }
}

/// Match-scoped Pangolier runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x32)]
pub struct PangolierState {
    pub swashbuckles: Vec<SwashbuckleState>,
    pub hops: Vec<ShieldCrashHop>,
    pub rolls: Vec<GyroshellState>,
    pub rollups: Vec<RollUpState>,
}

impl PangolierState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            swashbuckles,
            hops,
            rolls,
            rollups,
        } = self;
        swashbuckles.is_empty() && hops.is_empty() && rolls.is_empty() && rollups.is_empty()
    }
}

impl World {
    pub(crate) fn is_pangolier_rolling(&self, u: Entity) -> bool {
        self.pangolier.rolls.iter().any(|r| r.caster == u)
    }

    pub(crate) fn is_pangolier_rolled_up(&self, u: Entity) -> bool {
        self.pangolier.rollups.iter().any(|r| r.caster == u)
    }

    /// Q — Swashbuckle: dashes to target point, slashing whoever stands on the way, and fires 4
    /// rapid line slashes applying instant attacks.
    pub(crate) fn cast_swashbuckle(
        &mut self,
        u: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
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
        self.apply_ability_stat_mod(u, Mk::Stunned, Some(u), Ab::SWASHBUCKLE, Some(stun_ticks));
        self.forget_walk(u);
        Some(CooldownAdjust::None)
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
            crate::game::Radius::aoe(range + radius.to_int()),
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
        let mut spec = InstantAttackSpec::with_procs(caster, enemy);
        spec.damage_override = Some(slash_dmg);
        spec.damage_scale_bp = scale_bp;
        spec.item_potency = Some(ItemPotency::from_percent(potency));
        self.perform_instant_attack(spec);
        let slow_dur = self.lv_ticks(caster, &d.slow_duration, lvl);
        let slow = self.laid_stat(Ef::SWASHBUCKLE_SLOW, caster, lvl).delta;
        if slow_dur > 0 && slow.move_speed_bp < 0 {
            let slow_mod = Mk::stat_mod(Ef::SWASHBUCKLE_SLOW, slow, ModFlags::NONE);
            self.apply_ability_mod(
                enemy,
                slow_mod,
                Some(caster),
                Ab::SWASHBUCKLE,
                Some(slow_dur),
            );
        }
    }

    /// Dota 7.42a (build 7029): a dash slashes once every enemy whose body its line runs into.
    fn slash_through(&mut self, caster: Entity, lvl: usize, from: Vec2, to: Vec2) {
        let stride = dotaoss_core::isqrt64(from.distance_squared(to)) >> Fixed::FRAC_BITS;
        let around = crate::game::Radius::fixed(stride as i32 + 1);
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
    pub(crate) fn cast_shield_crash(&mut self, u: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if let Some(index) = self
            .pangolier
            .swashbuckles
            .iter()
            .position(|state| state.caster == u)
        {
            self.end_swashbuckle(index);
        }
        let start = self.pos(u)?;
        let dist = if self.is_pangolier_rolled_up(u) {
            0
        } else {
            self.lv_int(u, &PANGOLIER_SHIELD_CRASH_V.jump_horizontal_distance, lvl)
        };
        let dest = if dist > 0 {
            point_ahead(start, self.facing_of(u), Fixed::from_int(dist))
        } else {
            start
        };
        let jump_duration = if self.is_pangolier_rolling(u) {
            &PANGOLIER_SHIELD_CRASH_V.jump_duration_gyroshell
        } else {
            &PANGOLIER_SHIELD_CRASH_V.jump_duration
        };
        let total = self.lv_ticks(u, jump_duration, lvl).max(1) as u16;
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
        self.apply_ability_mod(
            u,
            hop_mod,
            Some(u),
            Ab::SHIELD_CRASH,
            Some(u32::from(total) + 2),
        );
        self.handoff_forced_motion_to_owner(u);
        self.forget_walk(u);
        self.ensure_stats(u);
        Some(CooldownAdjust::None)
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
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::SHIELD_CRASH_JUMP
        });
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
        let enemies = self.enemy_area_targets(u, landing, crate::game::Radius::aoe(radius), true);
        let mut hero_hits = 0i32;
        for v in enemies {
            if self.is_non_illusion_hero(v) {
                hero_hits += 1;
            }
            self.push_spell_hit(Some(u), Ab::SHIELD_CRASH, v, dmg, Dk::Physical);
        }
        let total_barrier = base_shield + if hero_hits > 0 { hero_shield } else { 0 };
        if total_barrier > 0 {
            let barrier = Mk::Barrier {
                effect: Ef::SHIELD_CRASH_BUFF,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::All,
                remaining: total_barrier,
            };
            self.apply_ability_mod(u, barrier, Some(u), Ab::SHIELD_CRASH, Some(dur));
        }
        if self.has_scepter(u) {
            let swash_lvl = usize::from(self.carried_level(u, Ab::SWASHBUCKLE).max(1) - 1);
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
    pub(crate) fn on_damage_pangolier(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(source) = blow.source else { continue };
            if blow.reflected || blow.removal || !self.hostile(source, blow.target) {
                continue;
            }
            if blow.attack {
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
        let debuff = Mk::stat_mod(
            Ef::LUCKY_SHOT,
            self.laid_stat(Ef::LUCKY_SHOT, by, idx).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(on, debuff, Some(by), Ab::LUCKY_SHOT, Some(dur));
    }

    /// D (Shard) — Roll Up: curls into a stationary debuff-immune ball, pausing Rolling Thunder.
    pub(crate) fn cast_rollup(&mut self, u: Entity, _lvl: usize) -> bool {
        if self.is_pangolier_rolled_up(u) {
            return false;
        }
        let d = &PANGOLIER_ROLLUP_V;
        let dur = self.lv_ticks(u, &d.duration, 0).max(1) as u16;
        if self.pangolier.rollups.len() >= MAX_PANGOLIER_ROLLUPS {
            self.end_rollup(self.pangolier.rollups[0].caster);
        }
        self.remove_modifiers_where(u, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::GYROSHELL
        });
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
        let rollup_mod = Mk::stat_mod(
            Ef::ROLLUP,
            self.laid_stat(Ef::ROLLUP, u, 0).delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(u, rollup_mod, Some(u), Ab::ROLLUP, Some(u32::from(dur) + 2));
        self.forget_walk(u);
        self.ensure_stats(u);
        true
    }

    /// End Roll Up early.
    pub(crate) fn cast_rollup_stop(&self, u: Entity) -> bool {
        self.is_pangolier_rolled_up(u)
    }

    pub(crate) fn finish_pangolier_slot_cast(&mut self, unit: Entity, ability: Ab) {
        match ability {
            Ab::ROLLUP_STOP => self.end_rollup(unit),
            Ab::GYROSHELL_STOP => self.end_gyroshell(unit),
            _ => {}
        }
    }

    pub(crate) fn refresh_rollup_cooldown(&mut self, unit: Entity) {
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
        self.remove_modifiers_where(u, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::ROLLUP
        });
        if let Some(roll) = self.pangolier.rolls.iter().find(|roll| roll.caster == u) {
            self.apply_ability_mod(
                u,
                self.gyroshell_mod(u, roll.lvl),
                Some(u),
                Ab::GYROSHELL,
                Some(u32::from(roll.ticks_left) + 2),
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
    pub(crate) fn cast_gyroshell(&mut self, u: Entity, lvl: usize) -> Option<CooldownAdjust> {
        let d = &PANGOLIER_GYROSHELL_V;
        self.dispel(u, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.lv_ticks(u, &d.duration, lvl).max(1) as u16;
        let facing = self.facing_of(u);
        if self.is_pangolier_rolling(u) {
            self.end_gyroshell(u);
        }
        if self.pangolier.rolls.len() >= MAX_PANGOLIER_ROLLS {
            self.end_gyroshell(self.pangolier.rolls[0].caster);
        }
        self.pangolier.rolls.push(GyroshellState {
            caster: u,
            lvl,
            motion: RollMotion::new(facing),
            ticks_left: dur,
            swapped: false,
            cd_end_tick: 0,
        });
        self.apply_ability_mod(
            u,
            self.gyroshell_mod(u, lvl),
            Some(u),
            Ab::GYROSHELL,
            Some(u32::from(dur) + 2),
        );
        self.forget_walk(u);
        self.ensure_stats(u);
        Some(CooldownAdjust::None)
    }

    /// Stop Rolling Thunder immediately.
    pub(crate) fn cast_gyroshell_stop(&self, u: Entity) -> bool {
        self.is_pangolier_rolling(u)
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
        self.remove_modifiers_where(u, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::GYROSHELL
        });
        if let Some(pos) = self.pos(u) {
            self.land_forced_move(u, pos);
        }
        self.ensure_stats(u);
    }

    #[inline(never)]
    pub(crate) fn tick_pangolier(&mut self) {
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
            let enemies = self.enemy_area_targets(u, pos, crate::game::Radius::aoe(radius), true);
            for v in enemies {
                let debuff = Mk::Marker {
                    effect: Ef::FORTUNE_FAVORS_THE_BOLD,
                };
                self.apply_ability_stat_mod(
                    v,
                    debuff,
                    Some(u),
                    Ab::FORTUNE_FAVORS_THE_BOLD,
                    Some(15),
                );
            }
        }
    }

    pub(crate) fn fortune_proc_odds(&self, by: Entity, on: Entity, odds: Odds) -> Odds {
        if odds == Odds::NEVER
            || !self.hostile(by, on)
            || !self.alive(on)
            || !self.passive_active(on, Ab::FORTUNE_FAVORS_THE_BOLD)
            || self.is_out_of_world(on)
            || self.is_debuff_immune(by)
            || !self.has_ability_or_innate(on, Ab::FORTUNE_FAVORS_THE_BOLD)
        {
            return odds;
        }
        let data = &PANGOLIER_FORTUNE_FAVORS_THE_BOLD_V;
        let radius = self.ability_reach(
            on,
            Ab::FORTUNE_FAVORS_THE_BOLD,
            self.lv_int(on, &data.aura_radius, 0),
        );
        let hull = self.hull.get(by).map_or(Fixed::ZERO, |hull| hull.bound);
        if !self
            .pos(by)
            .zip(self.pos(on))
            .is_some_and(|(from, to)| from.within(to, radius + hull))
        {
            return odds;
        }
        let chance = self.lv_int(on, &data.chance_reduce, 0);
        Odds::parts((u64::from(odds.get()) * (100 + chance).clamp(0, 100) as u64 / 100) as u32)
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

    pub(crate) fn pangolier_owns_movement(&self, caster: Entity) -> bool {
        self.pangolier
            .swashbuckles
            .iter()
            .any(|state| state.caster == caster)
            || self.pangolier_has_hop(caster)
            || self.is_pangolier_rolling(caster)
            || self.is_pangolier_rolled_up(caster)
    }

    pub(crate) fn pangolier_has_hop(&self, caster: Entity) -> bool {
        self.pangolier.hops.iter().any(|hop| hop.caster == caster)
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
            let hop = &mut self.pangolier.hops[i];
            hop.elapsed = hop.elapsed.saturating_add(1);
            let cur_elapsed = hop.elapsed;
            let total = hop.total.max(1);
            let caster = hop.caster;
            let nx = hop.start.x.to_int()
                + ((hop.dest.x.to_int() - hop.start.x.to_int()) * i32::from(cur_elapsed))
                    / i32::from(total);
            let ny = hop.start.y.to_int()
                + ((hop.dest.y.to_int() - hop.start.y.to_int()) * i32::from(cur_elapsed))
                    / i32::from(total);
            if self.alive(caster)
                && let Some(tr) = self.transform.get_mut(caster)
            {
                tr.step_to(Vec2::from_ints(nx, ny));
            }
            if cur_elapsed >= total || !self.alive(caster) {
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
            if state.ticks_left == 0 || !self.alive(caster) {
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
        for victim in self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true) {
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
            self.apply_ability_mod(victim, stun, Some(caster), ability, Some(stun_ticks));
            if self.blocks_instant_effect(victim, false) {
                continue;
            }
            let knockback_ticks = self.lv_ticks(caster, values.jump_recover_time, lvl).max(1);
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
        let step = Fixed::from_ratio(
            speed * i32::from(motion.ramp_ticks),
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
            && let Some(pending @ crate::game::PendingCast::Ability { slot, .. }) =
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
            let roll = &mut self.pangolier.rolls[index];
            roll.ticks_left = roll.ticks_left.saturating_sub(1);
            if roll.ticks_left == 0 {
                done.push(caster);
                continue;
            }
            let (lvl, mut motion) = (roll.lvl, roll.motion);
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
    pub(crate) fn teardown_pangolier(&mut self, entity: Entity, _full: bool) {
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

/// Whether `modifiers` holds an active Rolling Thunder (`GYROSHELL`), which locks Pangolier's
/// walk move speed to `0.001` while the motion controller drives roll movement (Dota 7.42a build 6997).
pub(super) fn gyroshell_locks_move_speed(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::GYROSHELL))
}
