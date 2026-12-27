//! The Primal Split Brewlings' spells: Earth's Hurl Boulder, Demolish and Earth Element;
//! Storm's Dispel Magic, Cyclone and Wind Walk; Fire's Cinder Dash, Permanent Immolation and
//! Permanent Phase; and the Scepter's Cancel every Brewling carries.

use dotaoss_proto::AbilityId;

use crate::game::World;

impl World {
    /// Storm Brewling's Wind Walk grants invisibility itself, so completing the cast must not
    /// trigger the generic post-cast reveal in `systems/actions.rs`.
    pub fn preserves_invisibility_brewling(id: AbilityId) -> bool {
        id == AbilityId::WIND_WALK
    }
}
