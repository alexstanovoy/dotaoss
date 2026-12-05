//! Conditions used by simulation rules and exposed in unit views.

use serde::{Deserialize, Serialize};

use crate::{Team, UnitView};

/// Conditions currently affecting a unit, as a bit set of the associated
/// constants.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct StatusFlags {
    /// The raw bits.
    pub bits: u32,
}

impl StatusFlags {
    /// Cannot act, move or turn.
    pub const STUNNED: u32 = 1 << 0;
    /// Movement speed is reduced.
    pub const SLOWED: u32 = 1 << 4;
    /// Losing health over time.
    pub const DOT: u32 = 1 << 5;
    /// Seen by the other team only through true sight.
    pub const INVISIBLE: u32 = 1 << 6;
    /// Immune to magical damage and most disables.
    pub const MAGIC_IMMUNE: u32 = 1 << 7;
    /// Cannot be attacked or damaged at all.
    pub const INVULNERABLE: u32 = 1 << 9;
    /// Song of the Siren is the only source of invulnerability.
    pub const SONG_SLEEP_ONLY: u32 = 1 << 8;
    /// Performing a channelled ability or item action.
    pub const CHANNELLING: u32 = 1 << 10;
    /// Running from whoever put the fear on; cannot attack or cast.
    pub const FEARED: u32 = 1 << 11;
    /// In the cast point of an ability or an item: a new order to the body
    /// breaks the cast off before anything is spent.
    pub const CASTING: u32 = 1 << 12;
    /// Cannot cast abilities because a silence control is active.
    pub const SILENCED: u32 = 1 << 13;
    /// Cannot move because a root control is active.
    pub const ROOTED: u32 = 1 << 14;
    /// Cannot attack, including while ethereal.
    pub const DISARMED: u32 = 1 << 15;
    /// Items cannot be used.
    pub const MUTED: u32 = 1 << 16;
    /// Polymorphed.
    pub const HEXED: u32 = 1 << 17;
    /// Passives are disabled.
    pub const BROKEN: u32 = 1 << 18;
    /// Forced to attack.
    pub const TAUNTED: u32 = 1 << 19;
    /// Mobility abilities are restricted.
    pub const LEASHED: u32 = 1 << 20;
    /// Ethereal and immune to ordinary attacks.
    pub const ETHEREAL: u32 = 1 << 21;
    /// Resists non-piercing debuffs.
    pub const DEBUFF_IMMUNE: u32 = 1 << 22;
    /// Moves through other units.
    pub const PHASED: u32 = 1 << 23;
    /// Moves over terrain and obstacles.
    pub const FLYING_MOVEMENT: u32 = 1 << 24;
    /// Sees over terrain and obstacles. Own side and full views only.
    pub const FLYING_VISION: u32 = 1 << 25;
    /// Cannot be targeted by unit-targeted actions.
    pub const UNTARGETABLE: u32 = 1 << 26;
    /// Temporarily removed from play.
    pub const OUT_OF_GAME: u32 = 1 << 27;
    /// Cannot be revealed by true sight. Own side and full views only.
    pub const TRUESIGHT_IMMUNE: u32 = 1 << 28;
    /// This unit has no visible world model. Its own side can still hold its unit sheet.
    pub const HIDDEN_BODY: u32 = 1 << 29;
    /// A converted lane creep still has the model of its spawning side.
    pub const OPPOSITE_CREEP_MODEL: u32 = 1 << 30;
    /// Conditions restricted to the body's side and full views.
    pub const PRIVATE: u32 = Self::FLYING_VISION | Self::TRUESIGHT_IMMUNE;
    /// Every bit currently assigned a wire meaning.
    pub const KNOWN: u32 = ((1 << 31) - 1) & !0b1110;
}

impl UnitView {
    /// Whether the model can be drawn and picked in the scene.
    pub const fn has_world_body(&self) -> bool {
        self.statuses.bits & StatusFlags::HIDDEN_BODY == 0
    }

    /// The faction of the model, which a lane creep retains when it changes allegiance.
    pub const fn model_team(&self) -> Team {
        if let Some(team) = self.model_team_override {
            team
        } else if self.statuses.bits & StatusFlags::OPPOSITE_CREEP_MODEL != 0 {
            self.team.enemy()
        } else {
            self.team
        }
    }
}

/// A bounded control applied by the simulator's test/demo cheat, through normal modifier rules.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlKind {
    Stun,
    Root,
    Disarm,
    Silence,
}
