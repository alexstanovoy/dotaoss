//! Generated `KitCalls` table and forwarders for `dark_willow`.

use crate::game::{CastCx, CastResult, Entity, RemovalReason, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bedlam: fn(&mut World, CastCx) -> CastResult,
    pub cast_bramble_maze: fn(&mut World, CastCx) -> CastResult,
    pub cast_cursed_crown: fn(&mut World, CastCx) -> CastResult,
    pub cast_shadow_realm: fn(&mut World, CastCx) -> CastResult,
    pub cast_terrorize: fn(&mut World, CastCx) -> CastResult,
    pub on_cursed_crown_removed: fn(&mut World, Entity, Option<Entity>, RemovalReason),
    pub take_shadow_realm_damage: fn(&mut World, Entity) -> Option<i32>,
    pub teardown_dark_willow: fn(&mut World, Entity, bool),
    pub terrorize_wisp_flies: fn(&World, Entity) -> bool,
    pub tick_dark_willow: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_bedlam(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_willow.cast_bedlam)(self, a0)
    }
    #[inline]
    pub fn cast_bramble_maze(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_willow.cast_bramble_maze)(self, a0)
    }
    #[inline]
    pub fn cast_cursed_crown(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_willow.cast_cursed_crown)(self, a0)
    }
    #[inline]
    pub fn cast_shadow_realm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_willow.cast_shadow_realm)(self, a0)
    }
    #[inline]
    pub fn cast_terrorize(&mut self, a0: CastCx) -> CastResult {
        (self.kits.dark_willow.cast_terrorize)(self, a0)
    }
    #[inline]
    pub fn on_cursed_crown_removed(&mut self, a0: Entity, a1: Option<Entity>, a2: RemovalReason) {
        (self.kits.dark_willow.on_cursed_crown_removed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn take_shadow_realm_damage(&mut self, a0: Entity) -> Option<i32> {
        (self.kits.dark_willow.take_shadow_realm_damage)(self, a0)
    }
    #[inline]
    pub fn teardown_dark_willow(&mut self, a0: Entity, a1: bool) {
        (self.kits.dark_willow.teardown_dark_willow)(self, a0, a1)
    }
    #[inline]
    pub fn terrorize_wisp_flies(&self, a0: Entity) -> bool {
        (self.kits.dark_willow.terrorize_wisp_flies)(self, a0)
    }
    #[inline]
    pub fn tick_dark_willow(&mut self) {
        (self.kits.dark_willow.tick_dark_willow)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bedlam: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_willow::cast_bedlam` invoked with stub KitCalls")
    },
    cast_bramble_maze: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_willow::cast_bramble_maze` invoked with stub KitCalls")
    },
    cast_cursed_crown: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_willow::cast_cursed_crown` invoked with stub KitCalls")
    },
    cast_shadow_realm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_willow::cast_shadow_realm` invoked with stub KitCalls")
    },
    cast_terrorize: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `dark_willow::cast_terrorize` invoked with stub KitCalls")
    },
    on_cursed_crown_removed: |_: &mut World, _: Entity, _: Option<Entity>, _: RemovalReason| {
        panic!("kit call `dark_willow::on_cursed_crown_removed` invoked with stub KitCalls")
    },
    take_shadow_realm_damage: |_: &mut World, _: Entity| -> Option<i32> {
        panic!("kit call `dark_willow::take_shadow_realm_damage` invoked with stub KitCalls")
    },
    teardown_dark_willow: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `dark_willow::teardown_dark_willow` invoked with stub KitCalls")
    },
    terrorize_wisp_flies: |_: &World, _: Entity| -> bool {
        panic!("kit call `dark_willow::terrorize_wisp_flies` invoked with stub KitCalls")
    },
    tick_dark_willow: |_: &mut World| {
        panic!("kit call `dark_willow::tick_dark_willow` invoked with stub KitCalls")
    },
};
