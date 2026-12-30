//! Pangolier (`npc_dota_hero_pangolier`) — Dota 7.42:
//! - Q — Swashbuckle (`pangolier_swashbuckle`)
//! - W — Shield Crash (`pangolier_shield_crash`, Scepter 4-way Swashbuckle slashes)
//! - E — Lucky Shot (`pangolier_lucky_shot`, breakable PRNG armor + AS slow)
//! - D (Shard) — Roll Up (`pangolier_rollup`) + Stop (`pangolier_rollup_stop`)
//! - R — Rolling Thunder (`pangolier_gyroshell`) + Stop (`pangolier_gyroshell_stop`)
//! - Innate — Fortune Favors the Bold (`pangolier_fortune_favors_the_bold`, breakable aura)

use dotaoss_core::{Lv, Odds};
use dotaoss_proto::{AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::pangolier::data::{
    PANGOLIER_FORTUNE_FAVORS_THE_BOLD_V, PANGOLIER_GYROSHELL_V, PANGOLIER_ROLLUP_V,
};

/// What a roll reads: Gyroshell and Roll Up share a motion and carry the same numbers under
/// different rows.
pub struct RollValues {
    pub hit_radius: &'static Lv,
    pub knockback_radius: &'static Lv,
    pub stun_duration: &'static Lv,
    pub jump_recover_time: &'static Lv,
    /// Only Gyroshell ramps its speed up.
    pub ramp_up_time: Option<&'static Lv>,
    pub turn_rate_boosted: &'static Lv,
    pub turn_rate: &'static Lv,
    pub forward_move_speed: &'static Lv,
    pub bounce_duration: &'static Lv,
    pub damage_kind: Dk,
}

pub const GYROSHELL_ROLL: RollValues = RollValues {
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

pub const ROLLUP_ROLL: RollValues = RollValues {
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

pub const MAX_PANGOLIER_SWASH: usize = 16;
pub const MAX_PANGOLIER_HOPS: usize = 16;
pub const MAX_PANGOLIER_ROLLS: usize = 16;
pub const MAX_PANGOLIER_ROLLUPS: usize = 16;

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
    pub start_speed: i32,
}

impl RollMotion {
    pub fn new(facing: Angle) -> Self {
        Self::with_speed(facing, 0)
    }

    pub fn with_speed(facing: Angle, start_speed: i32) -> Self {
        Self {
            facing,
            bounce: None,
            bounce_ticks: 0,
            ramp_ticks: 0,
            start_speed,
        }
    }
}

/// Match-scoped Pangolier runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x32)]
pub struct PangolierState {
    pub swashbuckles: Vec<SwashbuckleState>,
    pub hops: Vec<ShieldCrashHop>,
    pub rolls: Vec<GyroshellState>,
    pub rollups: Vec<RollUpState>,
}

/// Whether `modifiers` holds an active Rolling Thunder (`GYROSHELL`), which locks Pangolier's
/// walk move speed to `0.001` while the motion controller drives roll movement (Dota 7.42a build 6997).
pub fn gyroshell_locks_move_speed(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::GYROSHELL))
}

impl World {
    pub fn fortune_proc_odds(&self, by: Entity, on: Entity, odds: Odds) -> Odds {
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
    pub fn pangolier_owns_movement(&self, caster: Entity) -> bool {
        self.pangolier
            .swashbuckles
            .iter()
            .any(|state| state.caster == caster)
            || self.pangolier_has_hop(caster)
            || self.is_pangolier_rolling(caster)
            || self.is_pangolier_rolled_up(caster)
    }
    pub fn pangolier_has_hop(&self, caster: Entity) -> bool {
        self.pangolier.hops.iter().any(|hop| hop.caster == caster)
    }
}
