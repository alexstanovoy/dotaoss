//! Generated `KitCalls` table and forwarders for `shadow_demon`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_shadow_poison_stack: fn(&mut World, Entity, Entity, usize),
    pub cast_demonic_cleanse: fn(&mut World, CastCx) -> CastResult,
    pub cast_demonic_purge: fn(&mut World, CastCx) -> CastResult,
    pub cast_disruption: fn(&mut World, CastCx) -> CastResult,
    pub cast_disseminate: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_poison: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_poison_release: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_shadow_demon_menace: fn(&mut World, &Landed),
    pub on_damage_shadow_demon: fn(&mut World, &[Landed]),
    pub teardown_shadow_demon: fn(&mut World, Entity, bool),
    pub tick_shadow_demon: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_shadow_poison_stack(&mut self, a0: Entity, a1: Entity, a2: usize) {
        (self.kits.shadow_demon.apply_shadow_poison_stack)(self, a0, a1, a2)
    }
    #[inline]
    pub fn cast_demonic_cleanse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_demon.cast_demonic_cleanse)(self, a0)
    }
    #[inline]
    pub fn cast_demonic_purge(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_demon.cast_demonic_purge)(self, a0)
    }
    #[inline]
    pub fn cast_disruption(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_demon.cast_disruption)(self, a0)
    }
    #[inline]
    pub fn cast_disseminate(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_demon.cast_disseminate)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_poison(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_demon.cast_shadow_poison)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_poison_release(&mut self, a0: CastCx) -> CastResult {
        (self.kits.shadow_demon.cast_shadow_poison_release)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_shadow_demon_menace(&mut self, a0: &Landed) {
        (self.kits.shadow_demon.on_attack_landed_shadow_demon_menace)(self, a0)
    }
    #[inline]
    pub fn on_damage_shadow_demon(&mut self, a0: &[Landed]) {
        (self.kits.shadow_demon.on_damage_shadow_demon)(self, a0)
    }
    #[inline]
    pub fn teardown_shadow_demon(&mut self, a0: Entity, a1: bool) {
        (self.kits.shadow_demon.teardown_shadow_demon)(self, a0, a1)
    }
    #[inline]
    pub fn tick_shadow_demon(&mut self) {
        (self.kits.shadow_demon.tick_shadow_demon)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_shadow_poison_stack: |_: &mut World, _: Entity, _: Entity, _: usize| {
        panic!("kit call `shadow_demon::apply_shadow_poison_stack` invoked with stub KitCalls")
    },
    cast_demonic_cleanse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_demon::cast_demonic_cleanse` invoked with stub KitCalls")
    },
    cast_demonic_purge: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_demon::cast_demonic_purge` invoked with stub KitCalls")
    },
    cast_disruption: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_demon::cast_disruption` invoked with stub KitCalls")
    },
    cast_disseminate: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_demon::cast_disseminate` invoked with stub KitCalls")
    },
    cast_shadow_poison: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_demon::cast_shadow_poison` invoked with stub KitCalls")
    },
    cast_shadow_poison_release: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `shadow_demon::cast_shadow_poison_release` invoked with stub KitCalls")
    },
    on_attack_landed_shadow_demon_menace: |_: &mut World, _: &Landed| {
        panic!(
            "kit call `shadow_demon::on_attack_landed_shadow_demon_menace` invoked with stub KitCalls"
        )
    },
    on_damage_shadow_demon: |_: &mut World, _: &[Landed]| {
        panic!("kit call `shadow_demon::on_damage_shadow_demon` invoked with stub KitCalls")
    },
    teardown_shadow_demon: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `shadow_demon::teardown_shadow_demon` invoked with stub KitCalls")
    },
    tick_shadow_demon: |_: &mut World| {
        panic!("kit call `shadow_demon::tick_shadow_demon` invoked with stub KitCalls")
    },
};
