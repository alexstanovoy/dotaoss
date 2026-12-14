//! Contact cooldowns are controller state, independent of the bounded, evictable buff store.
use crate::engine::{Specimen, StateHash};
use crate::game::Entity;
use dotaoss_proto::{AbilityId, EffectId};

pub const MAX_CONTACT_SOURCES: usize = 16;
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ContactClock {
    pub source: Entity,
    pub ability: AbilityId,
    pub effect: EffectId,
    pub until: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct Contacts(pub Vec<ContactClock>);
