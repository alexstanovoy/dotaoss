//! Generated `KitCalls` table and forwarders for `nyx_assassin`.

use crate::engine::Entity;
use crate::game::systems::nyx_assassin::CarapaceTrigger;
use crate::game::{CastCx, CastResult, Landed, VendettaStrike, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub break_vendetta: fn(&mut World, Entity),
    pub cast_burrow: fn(&mut World, CastCx) -> CastResult,
    pub cast_mind_flare: fn(&mut World, CastCx) -> CastResult,
    pub cast_nyx_impale: fn(&mut World, CastCx) -> CastResult,
    pub cast_spiked_carapace: fn(&mut World, CastCx) -> CastResult,
    pub cast_unburrow: fn(&mut World, CastCx) -> CastResult,
    pub cast_vendetta: fn(&mut World, CastCx) -> CastResult,
    pub consume_vendetta_on_attack: fn(&mut World, Entity) -> Option<VendettaStrike>,
    pub has_vendetta: fn(&World, Entity) -> bool,
    pub on_damage_nyx_assassin: fn(&mut World, &[Landed]),
    pub on_vendetta_attack_landed: fn(&mut World, Entity, Entity, VendettaStrike),
    pub teardown_nyx_assassin: fn(&mut World, Entity, bool),
    pub tick_nyx_assassin: fn(&mut World),
    pub trigger_spiked_carapace: fn(&mut World, CarapaceTrigger),
}

impl World {
    #[inline]
    pub fn break_vendetta(&mut self, a0: Entity) {
        (self.kits.nyx_assassin.break_vendetta)(self, a0)
    }
    #[inline]
    pub fn cast_burrow(&mut self, a0: CastCx) -> CastResult {
        (self.kits.nyx_assassin.cast_burrow)(self, a0)
    }
    #[inline]
    pub fn cast_mind_flare(&mut self, a0: CastCx) -> CastResult {
        (self.kits.nyx_assassin.cast_mind_flare)(self, a0)
    }
    #[inline]
    pub fn cast_nyx_impale(&mut self, a0: CastCx) -> CastResult {
        (self.kits.nyx_assassin.cast_nyx_impale)(self, a0)
    }
    #[inline]
    pub fn cast_spiked_carapace(&mut self, a0: CastCx) -> CastResult {
        (self.kits.nyx_assassin.cast_spiked_carapace)(self, a0)
    }
    #[inline]
    pub fn cast_unburrow(&mut self, a0: CastCx) -> CastResult {
        (self.kits.nyx_assassin.cast_unburrow)(self, a0)
    }
    #[inline]
    pub fn cast_vendetta(&mut self, a0: CastCx) -> CastResult {
        (self.kits.nyx_assassin.cast_vendetta)(self, a0)
    }
    #[inline]
    pub fn consume_vendetta_on_attack(&mut self, a0: Entity) -> Option<VendettaStrike> {
        (self.kits.nyx_assassin.consume_vendetta_on_attack)(self, a0)
    }
    #[inline]
    pub fn has_vendetta(&self, a0: Entity) -> bool {
        (self.kits.nyx_assassin.has_vendetta)(self, a0)
    }
    #[inline]
    pub fn on_damage_nyx_assassin(&mut self, a0: &[Landed]) {
        (self.kits.nyx_assassin.on_damage_nyx_assassin)(self, a0)
    }
    #[inline]
    pub fn on_vendetta_attack_landed(&mut self, a0: Entity, a1: Entity, a2: VendettaStrike) {
        (self.kits.nyx_assassin.on_vendetta_attack_landed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn teardown_nyx_assassin(&mut self, a0: Entity, a1: bool) {
        (self.kits.nyx_assassin.teardown_nyx_assassin)(self, a0, a1)
    }
    #[inline]
    pub fn tick_nyx_assassin(&mut self) {
        (self.kits.nyx_assassin.tick_nyx_assassin)(self)
    }
    #[inline]
    pub fn trigger_spiked_carapace(&mut self, a0: CarapaceTrigger) {
        (self.kits.nyx_assassin.trigger_spiked_carapace)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    break_vendetta: |_: &mut World, _: Entity| {
        panic!("kit call `nyx_assassin::break_vendetta` invoked with stub KitCalls")
    },
    cast_burrow: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `nyx_assassin::cast_burrow` invoked with stub KitCalls")
    },
    cast_mind_flare: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `nyx_assassin::cast_mind_flare` invoked with stub KitCalls")
    },
    cast_nyx_impale: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `nyx_assassin::cast_nyx_impale` invoked with stub KitCalls")
    },
    cast_spiked_carapace: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `nyx_assassin::cast_spiked_carapace` invoked with stub KitCalls")
    },
    cast_unburrow: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `nyx_assassin::cast_unburrow` invoked with stub KitCalls")
    },
    cast_vendetta: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `nyx_assassin::cast_vendetta` invoked with stub KitCalls")
    },
    consume_vendetta_on_attack: |_: &mut World, _: Entity| -> Option<VendettaStrike> {
        panic!("kit call `nyx_assassin::consume_vendetta_on_attack` invoked with stub KitCalls")
    },
    has_vendetta: |_: &World, _: Entity| -> bool {
        panic!("kit call `nyx_assassin::has_vendetta` invoked with stub KitCalls")
    },
    on_damage_nyx_assassin: |_: &mut World, _: &[Landed]| {
        panic!("kit call `nyx_assassin::on_damage_nyx_assassin` invoked with stub KitCalls")
    },
    on_vendetta_attack_landed: |_: &mut World, _: Entity, _: Entity, _: VendettaStrike| {
        panic!("kit call `nyx_assassin::on_vendetta_attack_landed` invoked with stub KitCalls")
    },
    teardown_nyx_assassin: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `nyx_assassin::teardown_nyx_assassin` invoked with stub KitCalls")
    },
    tick_nyx_assassin: |_: &mut World| {
        panic!("kit call `nyx_assassin::tick_nyx_assassin` invoked with stub KitCalls")
    },
    trigger_spiked_carapace: |_: &mut World, _: CarapaceTrigger| {
        panic!("kit call `nyx_assassin::trigger_spiked_carapace` invoked with stub KitCalls")
    },
};
