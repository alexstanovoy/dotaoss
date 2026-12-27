//! A map boss's life, held across the entities each respawn stands up.
use crate::{
    engine::{Specimen, StateHash},
    game::Entity,
};
use dotaoss_proto::Vec2;
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Lair {
    pub unit: Option<Entity>,
    pub falls: u32,
    pub last_killer: Option<dotaoss_proto::Team>,
    pub respawn_at: u32,
    pub home: Vec2,
    /// A natural pit change is under way; damage never calls it off.
    pub travelling: bool,
    pub journey: Option<Journey>,
    pub fell_at: Option<u32>,
    pub known_alive: [bool; 2],
}
/// Authoritative movement state is independent of the bounded effect store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Journey {
    pub ability: dotaoss_core::NeutralAbility,
    pub stops: u8,
    pub throws: u8,
}
impl crate::engine::StateHash for Journey {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        let Self {
            ability,
            stops,
            throws,
        } = self;
        ability.id().0.state_hash(fnv);
        stops.state_hash(fnv);
        throws.state_hash(fnv);
    }
}
impl Journey {
    pub fn modifier(self, unit: Entity) -> crate::game::Modifier {
        crate::game::Modifier::new(
            dotaoss_core::ModifierKind::Journey {
                ability: self.ability,
                stops: self.stops,
                throws: self.throws,
            },
            Some(unit),
            Some(dotaoss_proto::Inflictor::Ability(self.ability.id())),
            None,
        )
    }
}
#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for Journey {
    fn low() -> Self {
        Self {
            ability: dotaoss_core::NeutralAbility::StrengthOfTheImmortal,
            stops: 0,
            throws: 0,
        }
    }
    fn high() -> Self {
        Self {
            ability: dotaoss_core::NeutralAbility::GrabAndThrow,
            stops: 5,
            throws: 5,
        }
    }
}
