use dotaoss_core::rules;
use dotaoss_proto::{Fixed, Vec2};

use crate::engine::Entity;
use crate::engine::{Specimen, StateHash};

/// A hook thrown out and on its way somewhere.
///
/// It flies out until it catches something or runs out of reach, then comes
/// back to where it was thrown from, dragging what it caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Hook {
    pub owner: Entity,
    /// Where it was thrown from, which it comes back to.
    pub from: Vec2,
    /// The spot it flies out at.
    pub aim: Vec2,
    /// World units a second.
    pub speed: Fixed,
    /// How far it may still fly out.
    pub reach_left: Fixed,
    /// How wide it catches.
    pub radius: Fixed,
    /// Damage it deals to an enemy it catches.
    pub damage: i32,
    /// Outgoing pure-damage amplification captured when it was thrown.
    pub damage_amp_bp: i32,
    /// The mana it cost, given back when it latches onto a rune.
    pub mana: i32,
    /// What the hook struck, even if the impact left nothing to drag.
    pub impact: Option<Entity>,
    /// What it caught, while it is dragging it.
    pub caught: Option<Entity>,
    /// Whether it is on its way back.
    pub returning: bool,
    /// True on the first return tick after latching a dragged target so the drag starts from the
    /// latch point without a jump (Dota 7.42a build 6997).
    pub latch_wait: bool,
    /// The marks its chain is laid out with, evenly between the thrower and
    /// the hook.
    pub links: [Entity; rules::HOOK_LINKS],
}
