//! Generated `KitCalls` table and forwarders for `wraith_king`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::Vec2;

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_bone_guard: fn(&mut World, CastCx) -> CastResult,
    pub cast_reincarnation: fn(&mut World, CastCx) -> CastResult,
    pub cast_wraithfire_blast: fn(&mut World, CastCx) -> CastResult,
    pub finish_wk_reincarnation_cast: fn(&mut World, Entity, usize),
    pub has_wraith_delay: fn(&World, Entity) -> bool,
    pub on_damage_wraith_king: fn(&mut World, &[Landed]),
    pub on_mortal_strike_landed: fn(&mut World, Entity, Entity, &Landed),
    pub on_unit_death_wraith_king:
        fn(&mut World, Entity, Option<crate::game::systems::fight::Killer>),
    pub tick_wraith_king: fn(&mut World),
    pub try_skeleton_respawn_or_wraith_delay: fn(&mut World, Entity, Option<Entity>) -> bool,
    pub try_wk_reincarnation: fn(&mut World, Entity) -> bool,
    pub try_wraith_delay: fn(&mut World, Entity, Entity, Option<Entity>) -> bool,
    pub wk_reincarnation_ready: fn(&World, Entity) -> Option<(usize, Vec2, usize, u8, i32)>,
}

impl World {
    #[inline]
    pub fn cast_bone_guard(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wraith_king.cast_bone_guard)(self, a0)
    }
    #[inline]
    pub fn cast_reincarnation(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wraith_king.cast_reincarnation)(self, a0)
    }
    #[inline]
    pub fn cast_wraithfire_blast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.wraith_king.cast_wraithfire_blast)(self, a0)
    }
    #[inline]
    pub fn finish_wk_reincarnation_cast(&mut self, a0: Entity, a1: usize) {
        (self.kits.wraith_king.finish_wk_reincarnation_cast)(self, a0, a1)
    }
    #[inline]
    pub fn has_wraith_delay(&self, a0: Entity) -> bool {
        (self.kits.wraith_king.has_wraith_delay)(self, a0)
    }
    #[inline]
    pub fn on_damage_wraith_king(&mut self, a0: &[Landed]) {
        (self.kits.wraith_king.on_damage_wraith_king)(self, a0)
    }
    #[inline]
    pub fn on_mortal_strike_landed(&mut self, a0: Entity, a1: Entity, a2: &Landed) {
        (self.kits.wraith_king.on_mortal_strike_landed)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_unit_death_wraith_king(
        &mut self,
        a0: Entity,
        a1: Option<crate::game::systems::fight::Killer>,
    ) {
        (self.kits.wraith_king.on_unit_death_wraith_king)(self, a0, a1)
    }
    #[inline]
    pub fn tick_wraith_king(&mut self) {
        (self.kits.wraith_king.tick_wraith_king)(self)
    }
    #[inline]
    pub fn try_skeleton_respawn_or_wraith_delay(&mut self, a0: Entity, a1: Option<Entity>) -> bool {
        (self.kits.wraith_king.try_skeleton_respawn_or_wraith_delay)(self, a0, a1)
    }
    #[inline]
    pub fn try_wk_reincarnation(&mut self, a0: Entity) -> bool {
        (self.kits.wraith_king.try_wk_reincarnation)(self, a0)
    }
    #[inline]
    pub fn try_wraith_delay(&mut self, a0: Entity, a1: Entity, a2: Option<Entity>) -> bool {
        (self.kits.wraith_king.try_wraith_delay)(self, a0, a1, a2)
    }
    #[inline]
    pub fn wk_reincarnation_ready(&self, a0: Entity) -> Option<(usize, Vec2, usize, u8, i32)> {
        (self.kits.wraith_king.wk_reincarnation_ready)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_bone_guard: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wraith_king::cast_bone_guard` invoked with stub KitCalls")
    },
    cast_reincarnation: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wraith_king::cast_reincarnation` invoked with stub KitCalls")
    },
    cast_wraithfire_blast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `wraith_king::cast_wraithfire_blast` invoked with stub KitCalls")
    },
    finish_wk_reincarnation_cast: |_: &mut World, _: Entity, _: usize| {
        panic!("kit call `wraith_king::finish_wk_reincarnation_cast` invoked with stub KitCalls")
    },
    has_wraith_delay: |_: &World, _: Entity| -> bool {
        panic!("kit call `wraith_king::has_wraith_delay` invoked with stub KitCalls")
    },
    on_damage_wraith_king: |_: &mut World, _: &[Landed]| {
        panic!("kit call `wraith_king::on_damage_wraith_king` invoked with stub KitCalls")
    },
    on_mortal_strike_landed: |_: &mut World, _: Entity, _: Entity, _: &Landed| {
        panic!("kit call `wraith_king::on_mortal_strike_landed` invoked with stub KitCalls")
    },
    on_unit_death_wraith_king:
        |_: &mut World, _: Entity, _: Option<crate::game::systems::fight::Killer>| {
            panic!("kit call `wraith_king::on_unit_death_wraith_king` invoked with stub KitCalls")
        },
    tick_wraith_king: |_: &mut World| {
        panic!("kit call `wraith_king::tick_wraith_king` invoked with stub KitCalls")
    },
    try_skeleton_respawn_or_wraith_delay: |_: &mut World, _: Entity, _: Option<Entity>| -> bool {
        panic!(
            "kit call `wraith_king::try_skeleton_respawn_or_wraith_delay` invoked with stub KitCalls"
        )
    },
    try_wk_reincarnation: |_: &mut World, _: Entity| -> bool {
        panic!("kit call `wraith_king::try_wk_reincarnation` invoked with stub KitCalls")
    },
    try_wraith_delay: |_: &mut World, _: Entity, _: Entity, _: Option<Entity>| -> bool {
        panic!("kit call `wraith_king::try_wraith_delay` invoked with stub KitCalls")
    },
    wk_reincarnation_ready: |_: &World, _: Entity| -> Option<(usize, Vec2, usize, u8, i32)> {
        panic!("kit call `wraith_king::wk_reincarnation_ready` invoked with stub KitCalls")
    },
};
