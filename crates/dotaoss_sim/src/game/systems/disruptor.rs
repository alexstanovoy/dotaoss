//! Disruptor (`npc_dota_hero_disruptor`) abilities:
//! Thunder Strike, Glimpse, Kinetic Field, Kinetic Fence (Shard),
//! Electromagnetic Repulsion (innate), and Static Storm.

use dotaoss_core::ModifierKind as Mk;
use dotaoss_proto::{Fixed, Period, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{CastOrigin, IdleState, World};

use dotaoss_core::heroes::disruptor::data::DISRUPTOR_GLIMPSE_V;

pub const MAX_GLIMPSES: usize = 16;
pub const MAX_KINETIC_FIELDS: usize = 16;
pub const MAX_KINETIC_FENCES: usize = 16;
pub const MAX_STATIC_STORMS: usize = 16;
pub const GLIMPSE_SAMPLE_INTERVAL: u32 = 5;
pub const GLIMPSE_HISTORY_LEN: usize =
    (dotaoss_core::ticks_of_ms(DISRUPTOR_GLIMPSE_V.backtrack_time.first().0)
        / GLIMPSE_SAMPLE_INTERVAL) as usize
        + 1;
pub const KINETIC_WALL_MARGIN: i32 = 16;

pub fn closest_fence_point(pos: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let delta = b - a;
    let relative = pos - a;
    let dx = i128::from(delta.x.raw);
    let dy = i128::from(delta.y.raw);
    let length_squared = (dx * dx + dy * dy).max(1);
    let along = (i128::from(relative.x.raw) * dx + i128::from(relative.y.raw) * dy)
        .clamp(0, length_squared);
    a + Vec2 {
        x: Fixed {
            raw: (dx * along / length_squared) as i32,
        },
        y: Fixed {
            raw: (dy * along / length_squared) as i32,
        },
    }
}

pub fn tick_barrier(formation_left: &mut u16, remaining_ticks: &mut u32) -> bool {
    if *formation_left > 0 {
        *formation_left -= 1;
        return true;
    }
    *remaining_ticks = remaining_ticks.saturating_sub(1);
    *remaining_ticks > 0
}

/// Fixed-size 4-second hero position ring buffer for Glimpse (sampled every 5 ticks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct HeroPosHistory {
    pub unit: Entity,
    pub cursor: u8,
    pub count: u8,
    pub samples: [Vec2; GLIMPSE_HISTORY_LEN],
}

/// In-flight Glimpse teleport + distance-scaled Magical damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GlimpseTravel {
    pub caster: Entity,
    pub target: Entity,
    pub dest: Vec2,
    pub remaining_ticks: u16,
    pub min_damage: i32,
    pub max_damage: i32,
    pub dmg_pct: i32,
    pub origin: CastOrigin,
}

/// Active Kinetic Field circular energy barrier.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct KineticField {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: Fixed,
    pub formation_left: u16,
    pub remaining_ticks: u32,
    pub strike_on_touch: bool,
    pub trapped: Vec<Entity>,
}

/// Active Kinetic Fence straight energy wall (Shard-granted).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct KineticFence {
    pub owner: Entity,
    pub team: Team,
    pub a: Vec2,
    pub b: Vec2,
    pub normal: Vec2,
    pub half_thickness: Fixed,
    pub formation_left: u16,
    pub remaining_ticks: u32,
    pub strike_on_touch: bool,
}

/// Active Static Storm ground zone dealing ramping Magical damage and silencing (Scepter: +Muting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StaticStormZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub total_pulses: u8,
    pub pulses_done: u8,
    pub period: Period,
    pub next_pulse_in: u16,
    pub damage_max: i32,
    pub remaining_ticks: u32,
    pub scepter: bool,
    /// Creation-time zone identity for stable `GroundZoneView::id` (projection-only).
    #[state_hash(skip = "projection-only zone identity")]
    pub zone_id: u32,
}

/// Damage accumulator for Disruptor's Electromagnetic Repulsion innate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RepulsionAccum {
    pub unit: Entity,
    pub damage: Fixed,
    pub last_tick: u32,
}

/// A Thunder Strike whose target died: it goes on striking where the target fell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CorpseStrike {
    pub caster: Entity,
    pub at: Vec2,
    /// The [`Mk::ThunderStrike`] the target wore, with the strikes it has left.
    pub strikes: Mk,
    pub origin: CastOrigin,
}

/// Match-scoped Disruptor runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x8d)]
pub struct DisruptorState {
    pub pos_history: Vec<HeroPosHistory>,
    pub glimpses: Vec<GlimpseTravel>,
    pub fields: Vec<KineticField>,
    pub fences: Vec<KineticFence>,
    pub storms: Vec<StaticStormZone>,
    pub repulsion: Vec<RepulsionAccum>,
    pub corpse_strikes: Vec<CorpseStrike>,
}

#[derive(Clone, Copy)]
pub struct ThunderStrikePulse {
    pub caster: Entity,
    pub center: Vec2,
    pub radius: u16,
    pub damage: i32,
    pub slow_pct: u8,
    pub slow_ticks: u16,
}

/// Counts a tick down on `strikes`, a [`Mk::ThunderStrike`], and answers the strike that falls on it,
/// if one does, about `center`.
pub fn next_thunder_strike(
    strikes: &mut Mk,
    caster: Entity,
    center: Vec2,
) -> Option<ThunderStrikePulse> {
    let Mk::ThunderStrike {
        strikes_left,
        strike_idx,
        period,
        next_strike_in,
        damage,
        bonus_per_strike,
        radius,
        slow_pct,
        slow_ticks,
    } = strikes
    else {
        return None;
    };
    if *strikes_left == 0 {
        return None;
    }
    if *next_strike_in > 1 {
        *next_strike_in -= 1;
        return None;
    }
    let strike = ThunderStrikePulse {
        caster,
        center,
        radius: *radius,
        damage: i32::from(*damage) + i32::from(*strike_idx) * i32::from(*bonus_per_strike),
        slow_pct: *slow_pct,
        slow_ticks: *slow_ticks,
    };
    *strikes_left -= 1;
    *strike_idx = strike_idx.saturating_add(1);
    *next_strike_in = period.nearest_ticks();
    Some(strike)
}

impl World {
    /// Captures positions before forced movement, walking, and body separation.
    pub fn disruptor_barrier_starts(&self, starts: &mut Vec<(Entity, Vec2)>) {
        starts.clear();
        if !self.disruptor.fields.iter().any(|f| f.formation_left == 0)
            && !self.disruptor.fences.iter().any(|f| f.formation_left == 0)
        {
            return;
        }
        starts.extend(
            self.entities
                .iter()
                .filter_map(|unit| self.pos(unit).map(|pos| (unit, pos))),
        );
    }
    pub fn place_at_barrier(
        &mut self,
        unit: Entity,
        prev_pos: Vec2,
        clamped: Vec2,
        correct_side: impl Fn(Vec2) -> bool,
    ) {
        let landing = self.resolve_landing_for(unit, clamped);
        let at = if landing.cleared && correct_side(landing.at) {
            landing.at
        } else if correct_side(prev_pos) && self.landing_clear(unit, prev_pos) {
            prev_pos
        } else {
            return;
        };
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.step_to(at);
        }
    }
}
