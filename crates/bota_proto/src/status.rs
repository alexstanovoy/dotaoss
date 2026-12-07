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
    /// The conditions an effect can hold on its bearer for a time of its own, as
    /// [`EffectView::effective_controls`](crate::EffectView::effective_controls) tells them.
    pub const CONTROLS: u32 = Self::STUNNED
        | Self::FEARED
        | Self::SILENCED
        | Self::ROOTED
        | Self::DISARMED
        | Self::MUTED
        | Self::HEXED
        | Self::BROKEN
        | Self::TAUNTED
        | Self::LEASHED;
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

/// Effective public activity modifier classes on a visible unit, as a bit set of the associated
/// constants.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct ActivityFlags {
    /// The raw bits.
    pub bits: u32,
}

impl ActivityFlags {
    /// Moving under an active haste rule (unslowable haste / haste floor) or a unit's authored KV
    /// `MovementSpeedActivityModifiers` haste tier (`haste` / `run_haste`).
    pub const HASTE: u32 = 1 << 0;
    /// Injured posture. Reserved in the wire bitset; unpopulated until Dota's exact HP threshold
    /// is probed (not present in KV/model data).
    pub const INJURED: u32 = 1 << 1;
    /// Fast run posture selected by the unit's authored KV `MovementSpeedActivityModifiers`
    /// (`run_fast` / `fast_run` / `sprint`), when not `HASTE`.
    pub const RUN_FAST: u32 = 1 << 2;
    /// Walk posture selected by the unit's authored KV `MovementSpeedActivityModifiers`
    /// (`walk` / `jog` / `trot`), when not `HASTE`.
    pub const WALK: u32 = 1 << 3;
    /// Visually flying (native flyer, flying courier, or flight modifier), distinct from ground
    /// unobstructed movement (`StatusFlags::FLYING_MOVEMENT`).
    pub const FLYING: u32 = 1 << 4;
    /// Every bit currently assigned a wire meaning.
    pub const KNOWN: u32 = (1 << 5) - 1;
}

/// Effective public animation state of a visible unit: which activity modifier classes hold and
/// at what playback rate (in basis points, 10 000 = 1.0x) the active motion or action runs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActivityView {
    /// Effective activity modifier classes (haste, injured, run-fast, walk, visual flight).
    pub modifiers: ActivityFlags,
    /// Effective animation playback rate for the current locomotion or action phase, in basis
    /// points where 10 000 is 1.0x.
    pub rate_bp: u32,
}

impl ActivityView {
    /// Nominal 1.0x animation playback rate, in basis points.
    pub const NOMINAL_RATE_BP: u32 = 10_000;
}

impl Default for ActivityView {
    fn default() -> Self {
        Self {
            modifiers: ActivityFlags::default(),
            rate_bp: Self::NOMINAL_RATE_BP,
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
    Break,
    Mute,
    Hex,
    Ethereal,
}

/// Whether a map objective (Shrine of Wisdom, Outpost, Watcher, Twin Gate, or Fiend's Gate) is
/// currently ready for interaction by each side, as the simulation's own rules decide it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ObjectiveReadiness {
    pub radiant: bool,
    pub dire: bool,
}

impl ObjectiveReadiness {
    pub const NONE: Self = Self {
        radiant: false,
        dire: false,
    };

    /// Whether `team` may interact with this objective right now.
    pub const fn for_team(self, team: crate::Team) -> bool {
        match team {
            crate::Team::Radiant => self.radiant,
            crate::Team::Dire => self.dire,
            crate::Team::Neutral | crate::Team::Demo => false,
        }
    }
}

/// Who on this unit's own side may currently deny it, as the simulation's own attack rules
/// decide it.
///
/// Carried inside `Option<DenyEligibility>` on [`UnitView`](crate::UnitView): absent when no ally
/// may deny the unit right now and on every unit of an opposing side.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DenyEligibility {
    /// Any allied unit whose attack form reaches this target may deny it right now (e.g., a lane
    /// creep below 50% HP, a building below 10% HP, a ward, or a hero under an unsuppressed
    /// Doom or Shadow Strike below its deny threshold).
    AnyAlly,
    /// Only these specific allied units may deny this unit right now (e.g., Lifestealer with
    /// active Feast on an allied lane creep between 50% and 75% HP, Clockwerk on his own Power
    /// Cog, or an ethereal-attacking ally on an ethereal deniable unit).
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_DENY_ISSUERS }>")]
    Only(Vec<crate::EntityId>),
}

impl DenyEligibility {
    /// Whether `issuer` (an allied unit on the target's team) is permitted to deny the target by
    /// this rule fact.
    pub fn permits(&self, issuer: crate::EntityId) -> bool {
        match self {
            Self::AnyAlly => true,
            Self::Only(issuers) => issuers.contains(&issuer),
        }
    }
}

/// The functional role of a courier ability slot so clients can bind courier commands and icons
/// without hard-coding ability identifiers. Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CourierAbilityRole {
    /// Return to base and put carried cargo back in the owner's stash (`courier_return_to_base`).
    ReturnToBase,
    /// Move to the team's secret shop (`courier_go_to_secretshop`).
    GoToSecretShop,
    /// Put carried cargo back in the stash (`courier_return_stash_items`).
    ReturnStash,
    /// Retrieve items from the owner's stash (`courier_take_stash_items`).
    TakeStash,
    /// Deliver carried cargo to the owner (`courier_transfer_items`).
    Deliver,
    /// Speed burst (`courier_burst`).
    SpeedBurst,
    /// Invulnerability shield (`courier_shield`).
    Shield,
    /// Toggle automatic delivery (`courier_autodeliver`).
    AutoDeliver,
    /// Retrieve from stash and deliver to owner (`courier_take_stash_and_transfer_items`).
    RetrieveAndDeliver,
    /// Transfer carried items to another allied hero (`courier_transfer_items_to_other_player`).
    TransferToOther,
}
