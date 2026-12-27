//! Generated `KitCalls` table and forwarders for `faceless_void`.

use crate::game::{CastCx, CastResult, Entity, GroundZone, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub active_distortion_fields:
        fn(&mut World) -> Vec<crate::game::systems::missile::DistortionField>,
    pub apply_chronosphere: fn(&mut World, &GroundZone),
    pub cast_chronosphere: fn(&mut World, CastCx) -> CastResult,
    pub cast_time_dilation: fn(&mut World, CastCx) -> CastResult,
    pub cast_time_walk: fn(&mut World, CastCx) -> CastResult,
    pub cast_time_walk_reverse: fn(&mut World, CastCx) -> CastResult,
    pub drop_reverse_time_walk: fn(&mut World, Entity),
    pub on_attack_landed_faceless_void: fn(&mut World, Entity, Entity, u8),
    pub on_damage_faceless_void: fn(&mut World, &[Landed]),
    pub teardown_faceless_void: fn(&mut World, Entity),
    pub tick_faceless_void: fn(&mut World),
    pub time_dilation_allows_cd_tick: fn(&mut World, Entity) -> bool,
    pub update_time_dilation: fn(&mut World),
    pub within_chronosphere: fn(&World, Entity, &GroundZone) -> bool,
}

impl World {
    #[inline]
    pub fn active_distortion_fields(
        &mut self,
    ) -> Vec<crate::game::systems::missile::DistortionField> {
        (self.kits.faceless_void.active_distortion_fields)(self)
    }
    #[inline]
    pub fn apply_chronosphere(&mut self, a0: &GroundZone) {
        (self.kits.faceless_void.apply_chronosphere)(self, a0)
    }
    #[inline]
    pub fn cast_chronosphere(&mut self, a0: CastCx) -> CastResult {
        (self.kits.faceless_void.cast_chronosphere)(self, a0)
    }
    #[inline]
    pub fn cast_time_dilation(&mut self, a0: CastCx) -> CastResult {
        (self.kits.faceless_void.cast_time_dilation)(self, a0)
    }
    #[inline]
    pub fn cast_time_walk(&mut self, a0: CastCx) -> CastResult {
        (self.kits.faceless_void.cast_time_walk)(self, a0)
    }
    #[inline]
    pub fn cast_time_walk_reverse(&mut self, a0: CastCx) -> CastResult {
        (self.kits.faceless_void.cast_time_walk_reverse)(self, a0)
    }
    #[inline]
    pub fn drop_reverse_time_walk(&mut self, a0: Entity) {
        (self.kits.faceless_void.drop_reverse_time_walk)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_faceless_void(&mut self, a0: Entity, a1: Entity, a2: u8) {
        (self.kits.faceless_void.on_attack_landed_faceless_void)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_faceless_void(&mut self, a0: &[Landed]) {
        (self.kits.faceless_void.on_damage_faceless_void)(self, a0)
    }
    #[inline]
    pub fn teardown_faceless_void(&mut self, a0: Entity) {
        (self.kits.faceless_void.teardown_faceless_void)(self, a0)
    }
    #[inline]
    pub fn tick_faceless_void(&mut self) {
        (self.kits.faceless_void.tick_faceless_void)(self)
    }
    #[inline]
    pub fn time_dilation_allows_cd_tick(&mut self, a0: Entity) -> bool {
        (self.kits.faceless_void.time_dilation_allows_cd_tick)(self, a0)
    }
    #[inline]
    pub fn update_time_dilation(&mut self) {
        (self.kits.faceless_void.update_time_dilation)(self)
    }
    #[inline]
    pub fn within_chronosphere(&self, a0: Entity, a1: &GroundZone) -> bool {
        (self.kits.faceless_void.within_chronosphere)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    active_distortion_fields:
        |_: &mut World| -> Vec<crate::game::systems::missile::DistortionField> {
            panic!("kit call `faceless_void::active_distortion_fields` invoked with stub KitCalls")
        },
    apply_chronosphere: |_: &mut World, _: &GroundZone| {
        panic!("kit call `faceless_void::apply_chronosphere` invoked with stub KitCalls")
    },
    cast_chronosphere: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `faceless_void::cast_chronosphere` invoked with stub KitCalls")
    },
    cast_time_dilation: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `faceless_void::cast_time_dilation` invoked with stub KitCalls")
    },
    cast_time_walk: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `faceless_void::cast_time_walk` invoked with stub KitCalls")
    },
    cast_time_walk_reverse: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `faceless_void::cast_time_walk_reverse` invoked with stub KitCalls")
    },
    drop_reverse_time_walk: |_: &mut World, _: Entity| {
        panic!("kit call `faceless_void::drop_reverse_time_walk` invoked with stub KitCalls")
    },
    on_attack_landed_faceless_void: |_: &mut World, _: Entity, _: Entity, _: u8| {
        panic!(
            "kit call `faceless_void::on_attack_landed_faceless_void` invoked with stub KitCalls"
        )
    },
    on_damage_faceless_void: |_: &mut World, _: &[Landed]| {
        panic!("kit call `faceless_void::on_damage_faceless_void` invoked with stub KitCalls")
    },
    teardown_faceless_void: |_: &mut World, _: Entity| {
        panic!("kit call `faceless_void::teardown_faceless_void` invoked with stub KitCalls")
    },
    tick_faceless_void: |_: &mut World| {
        panic!("kit call `faceless_void::tick_faceless_void` invoked with stub KitCalls")
    },
    time_dilation_allows_cd_tick: |_: &mut World, _: Entity| -> bool {
        panic!("kit call `faceless_void::time_dilation_allows_cd_tick` invoked with stub KitCalls")
    },
    update_time_dilation: |_: &mut World| {
        panic!("kit call `faceless_void::update_time_dilation` invoked with stub KitCalls")
    },
    within_chronosphere: |_: &World, _: Entity, _: &GroundZone| -> bool {
        panic!("kit call `faceless_void::within_chronosphere` invoked with stub KitCalls")
    },
};
