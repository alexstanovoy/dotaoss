use bota_proto::{Fixed, Vec2};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::Fear;

/// Flight phase of a Requiem of Souls line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequiemPhase {
    /// Flying outward from its caster; turns back at max distance when `returns` is true.
    Outward { returns: bool },
    /// Returning back toward its caster (Aghanim's Scepter), healing for `heal_pct`% of damage dealt.
    Returning { heal_pct: i32 },
}

impl StateHash for RequiemPhase {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::Outward { returns } => {
                fnv.u8(0);
                returns.state_hash(fnv);
            }
            Self::Returning { heal_pct } => {
                fnv.u8(1);
                heal_pct.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for RequiemPhase {
    fn low() -> Self {
        Self::Outward { returns: false }
    }

    fn high() -> Self {
        Self::Returning { heal_pct: 100 }
    }
}

/// A soul let go by a requiem, flying straight out of its caster (and back with
/// Aghanim's Scepter) and burning everything hostile it crosses, once per leg.
///
/// It carries a [`Transform`] for where it is and a team of its own; whoever
/// let it go may be gone by the time it has flown out.
///
/// [`Transform`]: crate::game::Transform
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiemLine {
    pub owner: Entity,
    /// Where the line was released from, used as fallback return target if the owner is gone.
    pub origin: Vec2,
    /// The spot it flies out to (or returns to).
    pub aim: Vec2,
    /// World units a second.
    pub speed: Fixed,
    pub travelled: Fixed,
    pub distance: Fixed,
    /// Damage it lands on each it crosses.
    pub damage: i32,
    /// Outgoing magical amplification captured when the line was let go.
    pub damage_amp_bp: i32,
    /// Which level of the requiem let it go, counted from zero.
    pub level: u8,
    /// Whether it frightens, slows and tears the magic resistance of each it
    /// crosses. A requiem let go on its caster's death only burns.
    pub frightens: bool,
    /// How long it holds what it frightens.
    pub fear: Fear,
    /// What it has crossed already on the current leg, never crossed twice per leg.
    pub struck: Vec<Entity>,
    /// The caster's AoE bonus as the line set out, widening how wide it catches.
    pub aoe_bonus: i32,
    /// Outward or Scepter-returning leg.
    pub phase: RequiemPhase,
    /// Accumulated heal from non-illusion hits on the returning leg, paid on arrival at owner.
    pub healed: i32,
    /// Ticks spent on the returning leg (bounded by map-wide travel ceiling).
    pub return_ticks: u32,
}

state_hash!(RequiemLine {
    owner,
    aim,
    speed,
    travelled,
    distance,
    damage,
    damage_amp_bp,
    level,
    frightens,
    fear,
    struck,
    aoe_bonus
}; 0xB6 => {
    origin: Vec2::ZERO,
    phase: RequiemPhase::Outward { returns: false },
    healed: 0,
    return_ticks: 0
});
