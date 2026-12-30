//! Dazzle's abilities: Poison Touch, Shallow Grave, Shadow Wave, Through the Realm
//! (Aghanim's Shard), Weave (`dazzle_innate_weave` innate), and Nothl Projection /
//! End Projection.

use dotaoss_proto::{AbilityId, EffectId, ItemId, RejectReason, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

pub const POISON_TOUCH_HEX_MOVESPEED: i32 = 140;
/// Bounded DoS cap on concurrent Nothl Projections across a match.
pub const MAX_NOTHL_PROJECTIONS: usize = 16;
/// Bounded per-unit cap on independent Innate Weave stack rows.
pub const MAX_WEAVE_STACKS_PER_UNIT: usize = 64;

/// A Dazzle in Nothl Projection. His hero is the `body` that stays behind, stunned and open to
/// harm; the `soul` is a second body of his under the player's command.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NothlProjectionLink {
    pub soul: Entity,
    pub body: Entity,
    /// `0` = active projection, `> 0` = soul returning to body (`ticks_left`),
    /// `< 0` = body pulling toward soul at `-phase_code` speed per tick (Fixed raw).
    pub phase_code: i32,
    /// Remaining outbound launch destination while traveling at `initial_travel_speed`.
    pub launch_dest: Option<Vec2>,
    /// What the soul has added to the charges of an item, or taken off them, that its body has not:
    /// the uses it made of its copy and what it gathered by itself.
    pub charges: Vec<(ItemId, i16)>,
}

/// Match-scoped Dazzle runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0xa4)]
pub struct DazzleState {
    pub projections: Vec<NothlProjectionLink>,
}

impl World {
    pub fn is_in_nothl_projection(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::NOTHL_PROJECTION_SOUL)
        })
    }
    /// Why `unit` does not cast `ability` as a soul. Dota 7.42a (build 7029): the Spell Steal of a
    /// Rubick's soul never goes off, so the spell that calls it home cannot be stolen over.
    pub fn nothl_soul_refusal(&self, unit: Entity, ability: AbilityId) -> Option<RejectReason> {
        (ability == AbilityId::SPELL_STEAL && self.is_in_nothl_projection(unit))
            .then_some(RejectReason::NotCastable)
    }
    /// The other of the two bodies of a hero out in Nothl Projection: a soul's body, a body's soul.
    pub fn nothl_counterpart(&self, unit: Entity) -> Option<Entity> {
        self.dazzle.projections.iter().find_map(|link| {
            if link.soul == unit {
                Some(link.body)
            } else {
                (link.body == unit).then_some(link.soul)
            }
        })
    }
}
