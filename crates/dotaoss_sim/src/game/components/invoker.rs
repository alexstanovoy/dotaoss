//! World-level deterministic state for Invoker: each carrier's three active orbs and the spells
//! still running after their cast (delayed blasts, rolling meteors, walls, tornadoes, waves and
//! Cold Snap freezes). Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Active orbs a carrier keeps: a fourth replaces the oldest.
pub const MAX_ORBS: usize = 3;

/// Bodies whose orbs are tracked at once (every hero of a match, with room for drafted copies).
pub const MAX_ORB_RINGS: usize = 32;

/// Delayed Sun Strike and E.M.P. blasts waiting at once across a match.
pub const MAX_INVOKER_BLASTS: usize = 64;

/// Moving Tornado, Chaos Meteor and Deafening Blast fronts across a match.
pub const MAX_INVOKER_FRONTS: usize = 48;

/// Ice Walls standing at once across a match.
pub const MAX_ICE_WALLS: usize = 16;
/// Units chilled by Ice Walls at once across a match.
pub const MAX_WALL_CHILLS: usize = 128;
/// Units a Deafening Blast is knocking back at once across a match.
pub const MAX_BLAST_KNOCKBACKS: usize = 128;

/// Cold Snapped units tracked at once across a match.
pub const MAX_COLD_SNAPS: usize = 32;

/// Units one front hits, at most: each is struck once.
pub const MAX_FRONT_HITS: usize = 64;

/// Bodies whose numbered Scepter and Shard options are kept at once: as many as orb rings.
pub const MAX_UPGRADE_CHOICES: usize = MAX_ORB_RINGS;

/// The numbered Aghanim's Scepter and Shard options (`ScepterUpgradeID`, `ShardUpgradeID`) one
/// body chose, each once for good; 0 is one not chosen yet, which leaves that upgrade without
/// effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UpgradeChoice {
    pub owner: Entity,
    pub scepter: u8,
    pub shard: u8,
}

/// One body's active orbs, oldest first. An orb is its index in
/// [`dotaoss_core::heroes::invoker::ORBS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OrbRing {
    pub owner: Entity,
    pub orbs: [Option<u8>; MAX_ORBS],
}

impl OrbRing {
    /// How many of each orb are active, in [`dotaoss_core::heroes::invoker::ORBS`] order.
    pub fn counts(&self) -> [u8; MAX_ORBS] {
        let mut counts = [0; MAX_ORBS];
        for orb in self.orbs.iter().flatten() {
            counts[usize::from(*orb)] += 1;
        }
        counts
    }

    /// Adds `orb`, dropping the oldest when all three are active.
    pub fn push(&mut self, orb: u8) {
        if self.orbs.iter().all(Option::is_some) {
            self.orbs.rotate_left(1);
            self.orbs[MAX_ORBS - 1] = None;
        }
        if let Some(free) = self.orbs.iter_mut().find(|held| held.is_none()) {
            *free = Some(orb);
        }
    }
}

/// What a delayed blast does when it lands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = SunStrike, high = Emp)]
pub enum BlastKind {
    /// Pure damage split among the enemies in the area.
    #[state_hash(tag = 0)]
    #[default]
    SunStrike,
    /// Burns mana and deals a share of it as damage, restoring the caster's mana.
    #[state_hash(tag = 1)]
    Emp,
}

/// A Sun Strike or E.M.P. waiting to land at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DelayedBlast {
    pub owner: Entity,
    pub kind: BlastKind,
    pub at: Vec2,
    pub land_in: u32,
    pub radius: i32,
    /// Sun Strike damage, or E.M.P. mana burned.
    pub amount: i32,
    /// Percent of the burned mana an E.M.P. deals as damage.
    pub damage_pct: i32,
    /// Shard E.M.P. pull speed per tick toward its centre while it waits, zero without one.
    pub drag_per_tick: Fixed,
}

/// What a moving front does to the units it reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = Tornado, high = DeafeningBlast)]
pub enum FrontKind {
    /// Lifts each enemy, dispels it, and drops it for damage.
    #[state_hash(tag = 0)]
    #[default]
    Tornado,
    /// Rolls on, burning each enemy near it on an interval.
    #[state_hash(tag = 1)]
    ChaosMeteor,
    /// Knocks each enemy back and disarms it.
    #[state_hash(tag = 2)]
    DeafeningBlast,
}

impl FrontKind {
    pub const fn ability(self) -> dotaoss_proto::AbilityId {
        match self {
            Self::Tornado => dotaoss_proto::AbilityId::TORNADO,
            Self::ChaosMeteor => dotaoss_proto::AbilityId::CHAOS_METEOR,
            Self::DeafeningBlast => dotaoss_proto::AbilityId::DEAFENING_BLAST,
        }
    }
}

/// A Tornado, Chaos Meteor or Deafening Blast moving along a line.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Front {
    pub owner: Entity,
    pub kind: FrontKind,
    pub pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub total_distance: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    /// Ticks before it starts moving (Chaos Meteor's landing).
    pub wait: u32,
    /// Ticks to the next burn (Chaos Meteor), else zero.
    pub next_pulse: u32,
    pub damage: i32,
    /// Lift (Tornado), knockback (Deafening Blast) or burn (Chaos Meteor) ticks.
    pub effect_ticks: u32,
    /// Disarm (Deafening Blast) ticks or burn DPS (Chaos Meteor).
    pub secondary: i32,
    pub hit: Vec<Entity>,
    #[state_hash(ext = 0x94)]
    pub cast_group: Option<u32>,
    /// How far it shows the ground around it to its caster's side once it moves, zero for nothing.
    #[state_hash(ext = 0x95)]
    pub sight: i32,
    /// Ticks the place it ends at stays shown.
    #[state_hash(ext = 0x96)]
    pub sight_ticks: u32,
    /// Creation-time identity for stable projectile projection (projection-only).
    #[state_hash(skip = "projection-only projectile identity")]
    pub wire_id: u32,
}

/// What an Ice Wall goes on dealing a unit for as long as its slow is on it, in the wall or out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WallChill {
    pub owner: Entity,
    pub target: Entity,
    pub damage: i32,
    pub interval: u32,
    pub next_in: u32,
}

/// A unit a Deafening Blast is knocking back, the ticks before it begins to slow down, and those
/// before it is let go wherever it has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BlastKnockback {
    pub target: Entity,
    pub steady_ticks: u32,
    pub ticks_left: u32,
}

/// An Ice Wall standing as a segment across the caster's facing.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IceWall {
    pub owner: Entity,
    pub start: Vec2,
    pub end: Vec2,
    pub half_width: i32,
    pub remaining: u32,
    pub next_pulse: u32,
    /// Damage of one pulse.
    pub damage: i32,
    pub slow_pct: i32,
    pub slow_ticks: u32,
    /// Aghanim's Scepter: ticks a unit must stay in the wall to be rooted, zero without one.
    pub root_delay: u32,
    pub root_ticks: u32,
    pub root_damage: i32,
    /// Units inside with the ticks they have stayed, or `u32::MAX` once rooted.
    pub inside: Vec<(Entity, u32)>,
}

/// A unit under Cold Snap: damage freezes it again once its freeze cooldown is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ColdSnap {
    pub owner: Entity,
    pub target: Entity,
    pub ready_at: u32,
    pub freeze_ticks: u32,
    pub cooldown_ticks: u32,
    pub damage: i32,
    pub trigger: i32,
}

/// A unit a Tornado lifted, taking its damage as it lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TornadoLanding {
    pub owner: Entity,
    pub target: Entity,
    pub land_in: u32,
    pub damage: i32,
}

/// Match-scoped Invoker runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x82)]
pub struct InvokerState {
    #[idle_state(skip = "orb rings change only when an orb is cast")]
    pub rings: Vec<OrbRing>,
    pub blasts: Vec<DelayedBlast>,
    pub fronts: Vec<Front>,
    pub walls: Vec<IceWall>,
    pub chills: Vec<WallChill>,
    pub knockbacks: Vec<BlastKnockback>,
    pub cold_snaps: Vec<ColdSnap>,
    pub landings: Vec<TornadoLanding>,
    #[idle_state(skip = "upgrade choices change only when one is made")]
    pub choices: Vec<UpgradeChoice>,
    pub ghost_walkers: Vec<Entity>,
}

impl InvokerState {
    pub fn ring(&self, owner: Entity) -> Option<&OrbRing> {
        self.rings.iter().find(|ring| ring.owner == owner)
    }
}
