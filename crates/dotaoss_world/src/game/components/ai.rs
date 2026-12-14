//! What a creep keeps about the fight it is in and the ground it holds.

use dotaoss_proto::{SlotId, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// What a lane creep keeps while it is chasing or coming back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LaneAi {
    /// Where what it is set on stood when it last saw it: kept up while it
    /// holds a target, and walked to after losing one. Absent once reached,
    /// and before it ever held one.
    pub last_seen: Option<Vec2>,
    /// The tick until which its target is kept whatever else turns up. What
    /// an attack order puts on it.
    pub keep_until: u32,
    /// Whoever last roused it with an attack order, until the choosing has
    /// taken account of it.
    pub roused_by: Option<Entity>,
    /// Whether that order was aimed at one of the orderer's own, which puts
    /// the orderer last rather than first.
    pub roused_at_own: bool,
    /// Whether this creep spawned in wave 1 (ignores hero aggro near T1 until meeting creeps).
    pub first_wave: bool,
    /// Latch: once unlocked for early aggro, stays aggroable.
    pub aggro_unlocked: bool,
}

/// Which camp a neutral belongs to and where in it it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CampHome {
    pub camp: Option<u8>,
    /// The spot it walks back to.
    pub home: Vec2,
    /// Whether this neutral spawned as part of a stacked camp (-20% killer gold/XP).
    pub stacked: bool,
    /// Player seat that stacked this camp (+25% bonus gold/XP when an ally clears it).
    pub stacked_by: Option<SlotId>,
}

/// What a neutral keeps about being drawn away from its camp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NeutralAi {
    /// Ticks it may still be led before it turns for home.
    pub leash_left: u32,
    /// Ticks before it will take a target again.
    pub reaggro_block: u32,
    /// Whether it is walking home and taking nothing on.
    pub going_home: bool,
    /// Who struck the camp last, until the mind takes it up.
    pub roused_by: Option<Entity>,
    /// Destination and deadline of a retreat from a smoked attacker.
    pub fleeing: Option<(Vec2, u32)>,
    /// Whether it is awake. Asleep it takes nothing on, however near.
    pub awake: bool,
}
