//! Where an entity stands and how much room it takes.

use dotaoss_proto::{Angle, Fixed, Vec2};

use crate::engine::{Specimen, StateHash};

/// Where an entity is and which way it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Transform {
    /// Position on the map, in world units.
    pub pos: Vec2,
    /// The way it faces. Turning takes time, so this does not follow from the
    /// way it is walking.
    pub facing: Angle,
}

impl Transform {
    /// A step of movement: a walk, a push, a dash or a charge advances the entity from where it
    /// stands, however long the step. The position is written nowhere else but here and in
    /// [`Transform::set_down`], which a source test enforces.
    pub fn step_to(&mut self, pos: Vec2) {
        self.pos = pos;
    }

    /// Sets the entity down at once, which `World::place_unit` tells as a jump.
    pub(crate) fn set_down(&mut self, pos: Vec2) {
        self.pos = pos;
    }
}

/// The two circles an entity's body is: the one nothing walks into, and
/// the one its reach and everything reaching it are measured to. Absent for
/// whatever has no body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Hull {
    /// Collision size: how near another body's centre may come, less that
    /// body's own, in world units.
    pub collision: Fixed,
    /// Bound radius: where its edge is for attack range, cast range and
    /// areas, in world units.
    pub bound: Fixed,
}
