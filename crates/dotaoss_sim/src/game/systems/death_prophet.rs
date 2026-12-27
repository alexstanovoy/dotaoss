//! Death Prophet's abilities: Crypt Swarm, Silence, Spirit Siphon, Exorcism, and Witchcraft.

use dotaoss_core::{ModifierKind as Mk, kind_def, rules as r};
use dotaoss_proto::{Fixed, UnitKind};

use crate::engine::Entity;
use crate::game::World;

pub const HIT_DIST: Fixed = r::units(48);
pub const RETURN_DIST: Fixed = r::units(32);

pub fn is_spirit_kind(k: UnitKind) -> bool {
    let d = kind_def(k);
    (d.struck_by_area_spells || (d.structure && k != UnitKind::Fountain)) && k != UnitKind::Courier
}

impl World {
    pub fn dp_clear(&mut self, e: Entity, pred: impl Fn(&Mk) -> bool) {
        self.remove_modifiers_where(e, crate::game::RemovalReason::Replaced, |h| pred(&h.kind));
    }
}
