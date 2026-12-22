//! World-level deterministic state for Morphling: Waveform dashes, Adaptive Strikes in
//! flight, Attribute Shift points and Morph forms. Contributes zero bytes to `World`'s state
//! hash when empty.

use dotaoss_proto::{Fixed, Vec2};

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
    pub steps_left: u16,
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
    pub agility: Fixed,
    /// Points a second added each tick: a point moves each time it reaches a second's ticks.
    pub progress: u32,
}

/// Bound on remembered charge schedules for reverted Morph forms.
pub const MAX_MORPH_CHARGE_HISTORY_PER_OWNER: usize = 8;
pub const MAX_MORPH_CHARGE_HISTORY: usize = 64;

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
    pub primary_attribute: Option<u8>,
    pub projectile_speed: Option<dotaoss_proto::Fixed>,
    pub attack_range: dotaoss_proto::Fixed,
    pub move_speed: dotaoss_proto::Fixed,
}

/// Spent charges remembered for a copied ability across Morph revert and recast.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MorphedChargeHistory {
    pub owner: Entity,
    pub ability: dotaoss_proto::AbilityId,
    pub charges: crate::game::RememberedCharges,
}

/// What a cast is a copy of, bound into everything it leaves: the blows it deals at once, the
/// missile it throws, the burn it lays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = Primary, high = Echo)]
pub enum CastOrigin {
    #[default]
    #[state_hash(tag = 0)]
    Primary,
    /// Morphling's Scepter repeats a copied spell at a share of its strength.
    #[state_hash(tag = 1)]
    Echo { potency_pct: u8 },
    /// Soulbind repeats a spell on the bound partner, its damage raised by Grimstroke's talent.
    #[state_hash(tag = 2)]
    Soulbound { bonus_pct: u8 },
}

impl CastOrigin {
    pub fn scale(self, value: i64) -> i64 {
        match self {
            Self::Primary | Self::Soulbound { .. } => value,
            Self::Echo { potency_pct } => value * i64::from(potency_pct) / 100,
        }
    }

    /// What it makes of its caster's spell amplification, in basis points.
    pub fn amplification(self, bp: i32) -> i32 {
        match self {
            Self::Primary => bp,
            Self::Echo { .. } => self.scale(i64::from(bp)) as i32,
            Self::Soulbound { bonus_pct } => bp.saturating_add(i32::from(bonus_pct) * 100),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MorphEcho {
    pub caster: Entity,
    pub target: Entity,
    pub ability: dotaoss_proto::AbilityId,
    pub due_at: u32,
    pub origin: CastOrigin,
    pub retarget_radius: dotaoss_proto::Fixed,
    pub center: dotaoss_proto::Vec2,
    pub side: dotaoss_proto::Team,
}

/// Match-scoped Morphling runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x84)]
pub struct MorphlingState {
    pub waveforms: Vec<Waveform>,
    pub strikes: Vec<AdaptiveStrike>,
    pub shifted: Vec<ShiftedPoints>,
    pub forms: Vec<MorphForm>,
    pub charge_history: Vec<MorphedChargeHistory>,
    pub echoes: Vec<MorphEcho>,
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
            charge_history,
            echoes,
        } = self;
        waveforms.is_empty()
            && strikes.is_empty()
            && forms.is_empty()
            && charge_history.is_empty()
            && echoes.is_empty()
    }

    pub fn remember_charges(&mut self, held: MorphedChargeHistory) {
        let history = &mut self.charge_history;
        history.retain(|old| (old.owner, old.ability) != (held.owner, held.ability));
        if history.iter().filter(|old| old.owner == held.owner).count()
            >= MAX_MORPH_CHARGE_HISTORY_PER_OWNER
            && let Some(oldest) = history.iter().position(|old| old.owner == held.owner)
        {
            history.remove(oldest);
        }
        if history.len() >= MAX_MORPH_CHARGE_HISTORY {
            history.remove(0);
        }
        history.push(held);
    }

    pub fn remembered_charges(
        &self,
        owner: Entity,
        ability: dotaoss_proto::AbilityId,
    ) -> Option<crate::game::RememberedCharges> {
        self.charge_history
            .iter()
            .find(|held| (held.owner, held.ability) == (owner, ability))
            .map(|held| held.charges)
    }
}
