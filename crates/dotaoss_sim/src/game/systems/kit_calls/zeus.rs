//! Generated `KitCalls` table and forwarders for `zeus`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Modifier, World};
use dotaoss_proto::Fixed;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_static_field_share: fn(&mut World, Entity, Entity, i32),
    pub bounce_blocked_arc_lightning: fn(&mut World, CastCx),
    pub cast_arc_lightning: fn(&mut World, CastCx) -> CastResult,
    pub cast_heavenly_jump: fn(&mut World, CastCx) -> CastResult,
    pub cast_lightning_bolt: fn(&mut World, CastCx) -> CastResult,
    pub cast_nimbus: fn(&mut World, CastCx) -> CastResult,
    pub cast_thundergods_wrath: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_zeus: fn(&mut World, Entity, Entity, Fixed),
    pub on_attack_missed_zeus: fn(&mut World, Entity, Entity),
    pub pulse_zeus: fn(&mut World, Entity, &Modifier, i32) -> bool,
    pub toggle_lightning_hands: fn(&mut World, CastCx) -> CastResult,
}

impl World {
    #[inline]
    pub fn apply_static_field_share(&mut self, a0: Entity, a1: Entity, a2: i32) {
        (self.kits.zeus.apply_static_field_share)(self, a0, a1, a2)
    }
    #[inline]
    pub fn bounce_blocked_arc_lightning(&mut self, a0: CastCx) {
        (self.kits.zeus.bounce_blocked_arc_lightning)(self, a0)
    }
    #[inline]
    pub fn cast_arc_lightning(&mut self, a0: CastCx) -> CastResult {
        (self.kits.zeus.cast_arc_lightning)(self, a0)
    }
    #[inline]
    pub fn cast_heavenly_jump(&mut self, a0: CastCx) -> CastResult {
        (self.kits.zeus.cast_heavenly_jump)(self, a0)
    }
    #[inline]
    pub fn cast_lightning_bolt(&mut self, a0: CastCx) -> CastResult {
        (self.kits.zeus.cast_lightning_bolt)(self, a0)
    }
    #[inline]
    pub fn cast_nimbus(&mut self, a0: CastCx) -> CastResult {
        (self.kits.zeus.cast_nimbus)(self, a0)
    }
    #[inline]
    pub fn cast_thundergods_wrath(&mut self, a0: CastCx) -> CastResult {
        (self.kits.zeus.cast_thundergods_wrath)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_zeus(&mut self, a0: Entity, a1: Entity, a2: Fixed) {
        (self.kits.zeus.on_attack_landed_zeus)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_missed_zeus(&mut self, a0: Entity, a1: Entity) {
        (self.kits.zeus.on_attack_missed_zeus)(self, a0, a1)
    }
    #[inline]
    pub fn pulse_zeus(&mut self, a0: Entity, a1: &Modifier, a2: i32) -> bool {
        (self.kits.zeus.pulse_zeus)(self, a0, a1, a2)
    }
    #[inline]
    pub fn toggle_lightning_hands(&mut self, a0: CastCx) -> CastResult {
        (self.kits.zeus.toggle_lightning_hands)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_static_field_share: |_: &mut World, _: Entity, _: Entity, _: i32| {
        panic!("kit call `zeus::apply_static_field_share` invoked with stub KitCalls")
    },
    bounce_blocked_arc_lightning: |_: &mut World, _: CastCx| {
        panic!("kit call `zeus::bounce_blocked_arc_lightning` invoked with stub KitCalls")
    },
    cast_arc_lightning: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `zeus::cast_arc_lightning` invoked with stub KitCalls")
    },
    cast_heavenly_jump: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `zeus::cast_heavenly_jump` invoked with stub KitCalls")
    },
    cast_lightning_bolt: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `zeus::cast_lightning_bolt` invoked with stub KitCalls")
    },
    cast_nimbus: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `zeus::cast_nimbus` invoked with stub KitCalls")
    },
    cast_thundergods_wrath: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `zeus::cast_thundergods_wrath` invoked with stub KitCalls")
    },
    on_attack_landed_zeus: |_: &mut World, _: Entity, _: Entity, _: Fixed| {
        panic!("kit call `zeus::on_attack_landed_zeus` invoked with stub KitCalls")
    },
    on_attack_missed_zeus: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `zeus::on_attack_missed_zeus` invoked with stub KitCalls")
    },
    pulse_zeus: |_: &mut World, _: Entity, _: &Modifier, _: i32| -> bool {
        panic!("kit call `zeus::pulse_zeus` invoked with stub KitCalls")
    },
    toggle_lightning_hands: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `zeus::toggle_lightning_hands` invoked with stub KitCalls")
    },
};
