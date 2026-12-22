//! World-level state for Rubick's spells: Telekinesis lifts, bouncing Fade Bolts, Spell Steal
//! flights, the last stealable spell of every hero, and Curiosity gathered from enemy casts.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{AbilityId, Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{CastOrigin, Entity};

/// Lifted units at once across a match.
pub const MAX_TELEKINESIS_LIFTS: usize = 16;
/// Fade Bolts bouncing at once across a match.
pub const MAX_FADE_BOLTS: usize = 16;
/// Units one Fade Bolt may strike: each is struck once.
pub const MAX_FADE_BOLT_HITS: usize = 32;
/// Spell Steal essences flying at once across a match.
pub const MAX_STEAL_FLIGHTS: usize = 16;
/// Heroes and hero bodies whose last spell is remembered.
pub const MAX_STEAL_SOURCES: usize = 64;
/// Curiosity charges held at once across a match.
pub const MAX_CURIOSITY_CHARGES: usize = 128;
/// Spells a thief keeps the cooldown of after letting them go: 6997's five hidden handles.
pub const MAX_STOLEN_HISTORY_PER_THIEF: usize = 5;
/// Let-go stolen cooldowns remembered across a match.
pub const MAX_STOLEN_HISTORY: usize = 64;
/// Holders whose permanent Curiosity from kills is remembered.
pub const MAX_CURIOSITY_HOLDERS: usize = 32;

/// A unit held aloft by Telekinesis until `lands_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TelekinesisLift {
    pub caster: Entity,
    pub target: Entity,
    pub side: Team,
    pub origin: Vec2,
    pub land: Vec2,
    pub max_land: i32,
    pub radius: i32,
    pub stun_ticks: u32,
    pub landing_damage: i32,
    pub cast_origin: CastOrigin,
    /// An ally or the caster thrown with Aghanim's Shard: held, not stunned.
    pub friendly: bool,
}

/// A Fade Bolt waiting `next_at` to jump on from the unit it struck last.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FadeBoltChain {
    pub caster: Entity,
    pub side: Team,
    pub last: Entity,
    pub at: Vec2,
    pub hit: Vec<Entity>,
    pub next_at: u32,
    pub jump_ticks: u32,
    pub damage: i32,
    pub jump_cut_pct: i32,
    pub radius: i32,
    pub reduction_pct: i16,
    pub debuff_ticks: u32,
    pub cast_origin: CastOrigin,
}

/// A stolen spell's essence flying from its donor back to the thief.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpellStealFlight {
    pub thief: Entity,
    pub donor: Entity,
    pub pos: Vec2,
    pub speed_per_tick: Fixed,
    pub ability: AbilityId,
    pub level: u8,
    /// The donor's Quas, Wex and Exort levels, for an invoked spell.
    pub donor_orbs: [u8; 3],
}

/// The last spell a hero body cast that Spell Steal could take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StealSource {
    pub caster: Entity,
    pub ability: AbilityId,
    pub level: u8,
}

/// Curiosity a holder gathered by watching an enemy hero cast, until `expires_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CuriosityCharge {
    pub holder: Entity,
    pub from: Entity,
    pub stacks: u16,
    pub expires_at: u32,
    /// The last tick the holder was seen damaging `from`, for the kill grace period.
    pub damaged_at: Option<u32>,
}

/// Spent charges and recharge schedule remembered across a temporary spell grant leaving
/// and returning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RememberedCharges {
    pub spent: u8,
    pub next_ready_at: u32,
    pub period: u32,
}

impl RememberedCharges {
    /// Tick when all remembered spent charges will have finished restoring.
    pub fn fully_ready_at(self) -> u32 {
        if self.spent == 0 {
            return 0;
        }
        let extra = u32::from(self.spent.saturating_sub(1)).saturating_mul(self.period.max(1));
        self.next_ready_at.saturating_add(extra)
    }
}

/// A stolen spell a thief let go, and the tick its cooldown and charges would have finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StolenCooldown {
    pub thief: Entity,
    pub ability: AbilityId,
    pub ready_at: u32,
    #[state_hash(ext = 0xd8)]
    pub charges: Option<RememberedCharges>,
}

impl StolenCooldown {
    /// Latest tick until which either the spell cooldown or its remembered charges remain active.
    pub fn active_until(self) -> u32 {
        self.ready_at
            .max(self.charges.map_or(0, RememberedCharges::fully_ready_at))
    }
}

/// Curiosity a holder keeps for good from enemy heroes it helped kill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CuriosityKills {
    pub holder: Entity,
    pub stacks: u16,
}

/// Match-scoped Rubick runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xd7)]
pub struct RubickState {
    pub lifts: Vec<TelekinesisLift>,
    pub fade_bolts: Vec<FadeBoltChain>,
    pub flights: Vec<SpellStealFlight>,
    pub sources: Vec<StealSource>,
    pub curiosity: Vec<CuriosityCharge>,
    pub history: Vec<StolenCooldown>,
    pub kills: Vec<CuriosityKills>,
    /// The id of the last stolen grant: every grant takes the next, so two steals landing on
    /// one tick (the Scepter's) never share one.
    pub last_grant_id: u32,
}

impl RubickState {
    pub fn is_idle(&self) -> bool {
        let Self {
            lifts,
            fade_bolts,
            flights,
            sources,
            curiosity,
            history,
            kills,
            last_grant_id: _,
        } = self;
        lifts.is_empty()
            && fade_bolts.is_empty()
            && flights.is_empty()
            && sources.is_empty()
            && curiosity.is_empty()
            && history.is_empty()
            && kills.is_empty()
    }

    /// A grant id no grant of this match held before: never 0, which no grant holds.
    pub fn next_grant_id(&mut self) -> u32 {
        self.last_grant_id = self.last_grant_id.checked_add(1).unwrap_or(1);
        self.last_grant_id
    }

    /// Remembers the cooldown left on a stolen spell its thief lets go, keeping the newest five.
    pub fn remember_cooldown(&mut self, held: StolenCooldown) {
        let history = &mut self.history;
        history.retain(|old| (old.thief, old.ability) != (held.thief, held.ability));
        let thief = |old: &&StolenCooldown| old.thief == held.thief;
        if history.iter().filter(thief).count() >= MAX_STOLEN_HISTORY_PER_THIEF
            && let Some(oldest) = history.iter().position(|old| old.thief == held.thief)
        {
            history.remove(oldest);
        }
        if history.len() >= MAX_STOLEN_HISTORY {
            history.remove(0);
        }
        history.push(held);
    }

    /// The tick a re-stolen spell's remembered cooldown ends, if any is remembered.
    pub fn remembered_ready_at(&self, thief: Entity, ability: AbilityId) -> Option<u32> {
        self.history
            .iter()
            .find(|held| (held.thief, held.ability) == (thief, ability))
            .map(|held| held.ready_at)
    }

    /// The spent charge schedule remembered for a re-stolen spell, if any.
    pub fn remembered_charges(
        &self,
        thief: Entity,
        ability: AbilityId,
    ) -> Option<RememberedCharges> {
        self.history
            .iter()
            .find(|held| (held.thief, held.ability) == (thief, ability))
            .and_then(|held| held.charges)
    }

    /// The last stealable spell `caster` cast, if it is remembered.
    pub fn source_of(&self, caster: Entity) -> Option<StealSource> {
        self.sources
            .iter()
            .copied()
            .find(|source| source.caster == caster)
    }
}
