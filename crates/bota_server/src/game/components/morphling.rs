//! World-level deterministic state for Morphling: Waveform dashes, Adaptive Strikes in
//! flight, Attribute Shift points and Morph forms. Contributes zero bytes to `World`'s state
//! hash when empty.

use bota_proto::{Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, HudSlots};

/// Waveforms at once across a match.
pub const MAX_WAVEFORMS: usize = 16;

/// Adaptive Strikes in flight at once across a match.
pub const MAX_ADAPTIVE_STRIKES: usize = 32;

/// Bodies whose shifted attributes or Morph forms are tracked at once.
pub const MAX_MORPHLINGS: usize = 16;

/// Units one Waveform hits, at most.
pub const MAX_WAVEFORM_HITS: usize = 64;

/// A Waveform dash: an invulnerable Morphling surging to a point, hitting what it passes.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Waveform {
    pub owner: Entity,
    pub to: Vec2,
    pub step: Fixed,
    pub radius: i32,
    pub damage: i32,
    /// Whether it also attacks what it passes, without on-hit effects (`process_procs`).
    pub attacks: bool,
    pub hit: Vec<Entity>,
}

/// An Adaptive Strike flying at its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AdaptiveStrike {
    pub owner: Entity,
    pub target: Entity,
    pub land_in: u32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub knockback: i32,
    pub knockback_ticks: u32,
}

/// The points one body's Attribute Shift has moved from Strength into Agility (negative: the
/// other way), and the shift's progress toward its next point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShiftedPoints {
    pub owner: Entity,
    pub agility: i16,
    /// Points a second added each tick: a point moves each time it reaches a second's ticks.
    pub progress: u32,
}

/// A Morph: the form it copied, whether it is worn, and the HUD to go back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MorphForm {
    pub owner: Entity,
    pub expires_at: u32,
    pub worn: bool,
    /// The body's own HUD before Morph, with Morph at its slot.
    pub own_hud: HudSlots,
    /// The copied form's HUD.
    pub form_hud: HudSlots,
}

/// Match-scoped Morphling runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x84)]
pub struct MorphlingState {
    pub waveforms: Vec<Waveform>,
    pub strikes: Vec<AdaptiveStrike>,
    pub shifted: Vec<ShiftedPoints>,
    pub forms: Vec<MorphForm>,
}

impl MorphlingState {
    /// Whether a Morphling tick would change nothing. Shifted points move only while a shift
    /// toggle is on, which its own carrier gates.
    pub fn is_idle(&self) -> bool {
        let Self {
            waveforms,
            strikes,
            shifted: _,
            forms,
        } = self;
        waveforms.is_empty() && strikes.is_empty() && forms.is_empty()
    }
}
