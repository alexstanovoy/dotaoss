use dotaoss_proto::{DamageKind, Fixed, Inflictor, Vec2};

use crate::engine::Entity;
use crate::engine::{Fnv, Specimen, StateHash};

/// A chain of damage leaping from one enemy to the next, a beat apart.
///
/// It carries a [`Transform`] for the spot its last leap landed and a team of
/// its own; whoever cast it may be gone by the time it has run out.
///
/// [`Transform`]: crate::game::Transform
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Chain {
    /// Who cast it. The handle may outlive the body.
    pub source: Entity,
    /// The spell it is.
    pub inflictor: Inflictor,
    /// Where the last leap landed, kept for when its target has fallen.
    pub at: Vec2,
    /// Whom it has struck already, never struck twice.
    pub struck: Vec<Entity>,
    /// Leaps it may still make.
    pub leaps_left: u8,
    /// Damage the next leap deals. Moon Glaives store raw fixed-point damage.
    pub damage: i32,
    /// Percent of the damage the leap after keeps.
    pub keep_pct: i32,
    /// How far a leap reaches from the last spot.
    pub radius: Fixed,
    /// Ticks between two leaps.
    pub delay: u32,
    /// Ticks before the next leap.
    pub wait: u32,
    /// Whether it leaps on once its source is dead.
    pub life: ChainLife,
    /// Damage kind dealt by each leap (defaults to `DamageKind::Magical`).
    #[state_hash(ext = 0xC8, default = DamageKind::Magical)]
    pub damage_kind: DamageKind,
    /// What the copied cast that let it loose bound into every leap.
    #[state_hash(ext = 0xC8)]
    pub origin: crate::game::CastOrigin,
    /// Percent of Zeus's Static Field each leap of an Arc Lightning has.
    #[state_hash(ext = 0xC9, default = 100)]
    pub static_field_pct: i32,
}

/// How long a chain leaps with regard to its source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub enum ChainLife {
    /// It leaps on whatever becomes of its source: a neutral's Chain Lightning.
    #[default]
    Outlives,
    /// It stops as its source dies: an item's ("If the wielder dies, all their currently ongoing
    /// Chain Lightning instances stop immediately", Liquipedia, Maelstrom).
    EndsWithSource,
}

/// A chain that outlives its source hashes as one before the field was.
impl StateHash for ChainLife {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            ChainLife::Outlives => {}
            ChainLife::EndsWithSource => fnv.u8(1),
        }
    }
}
