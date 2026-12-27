//! Generated `KitCalls` table and forwarders for `tusk`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, HitEffect, Landed, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub board_snowball: fn(&mut World, Entity, Entity) -> bool,
    pub cast_drinking_buddies: fn(&mut World, CastCx) -> CastResult,
    pub cast_ice_shards: fn(&mut World, CastCx) -> CastResult,
    pub cast_launch_snowball: fn(&mut World, CastCx) -> CastResult,
    pub cast_snowball: fn(&mut World, CastCx) -> CastResult,
    pub cast_tag_team: fn(&mut World, CastCx) -> CastResult,
    pub cast_walrus_kick: fn(&mut World, CastCx) -> CastResult,
    pub cast_walrus_punch: fn(&mut World, CastCx) -> CastResult,
    pub maybe_trigger_walrus_punch: fn(&mut World, Entity, Entity) -> Option<(i32, i32, u32)>,
    pub on_attack_landed_tag_team: fn(&mut World, &Landed),
    pub on_attack_landed_tusk: fn(&mut World, Entity, Entity, HitEffect),
    pub tag_team_bonus_damage: fn(&World, Entity, Entity) -> i32,
    pub teardown_tusk: fn(&mut World, Entity, bool),
    pub tick_tusk: fn(&mut World),
    pub walrus_punch_autocast_ready: fn(&World, Entity) -> Option<crate::game::AbilityState>,
    pub walrus_punch_crit: fn(&World, Entity, u8) -> i32,
    pub walrus_punch_level: fn(&World, Entity, Entity) -> Option<u8>,
}

impl World {
    #[inline]
    pub fn board_snowball(&mut self, a0: Entity, a1: Entity) -> bool {
        (self.kits.tusk.board_snowball)(self, a0, a1)
    }
    #[inline]
    pub fn cast_drinking_buddies(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_drinking_buddies)(self, a0)
    }
    #[inline]
    pub fn cast_ice_shards(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_ice_shards)(self, a0)
    }
    #[inline]
    pub fn cast_launch_snowball(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_launch_snowball)(self, a0)
    }
    #[inline]
    pub fn cast_snowball(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_snowball)(self, a0)
    }
    #[inline]
    pub fn cast_tag_team(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_tag_team)(self, a0)
    }
    #[inline]
    pub fn cast_walrus_kick(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_walrus_kick)(self, a0)
    }
    #[inline]
    pub fn cast_walrus_punch(&mut self, a0: CastCx) -> CastResult {
        (self.kits.tusk.cast_walrus_punch)(self, a0)
    }
    #[inline]
    pub fn maybe_trigger_walrus_punch(
        &mut self,
        a0: Entity,
        a1: Entity,
    ) -> Option<(i32, i32, u32)> {
        (self.kits.tusk.maybe_trigger_walrus_punch)(self, a0, a1)
    }
    #[inline]
    pub fn on_attack_landed_tag_team(&mut self, a0: &Landed) {
        (self.kits.tusk.on_attack_landed_tag_team)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_tusk(&mut self, a0: Entity, a1: Entity, a2: HitEffect) {
        (self.kits.tusk.on_attack_landed_tusk)(self, a0, a1, a2)
    }
    #[inline]
    pub fn tag_team_bonus_damage(&self, a0: Entity, a1: Entity) -> i32 {
        (self.kits.tusk.tag_team_bonus_damage)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_tusk(&mut self, a0: Entity, a1: bool) {
        (self.kits.tusk.teardown_tusk)(self, a0, a1)
    }
    #[inline]
    pub fn tick_tusk(&mut self) {
        (self.kits.tusk.tick_tusk)(self)
    }
    #[inline]
    pub fn walrus_punch_autocast_ready(&self, a0: Entity) -> Option<crate::game::AbilityState> {
        (self.kits.tusk.walrus_punch_autocast_ready)(self, a0)
    }
    #[inline]
    pub fn walrus_punch_crit(&self, a0: Entity, a1: u8) -> i32 {
        (self.kits.tusk.walrus_punch_crit)(self, a0, a1)
    }
    #[inline]
    pub fn walrus_punch_level(&self, a0: Entity, a1: Entity) -> Option<u8> {
        (self.kits.tusk.walrus_punch_level)(self, a0, a1)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    board_snowball: |_: &mut World, _: Entity, _: Entity| -> bool {
        panic!("kit call `tusk::board_snowball` invoked with stub KitCalls")
    },
    cast_drinking_buddies: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_drinking_buddies` invoked with stub KitCalls")
    },
    cast_ice_shards: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_ice_shards` invoked with stub KitCalls")
    },
    cast_launch_snowball: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_launch_snowball` invoked with stub KitCalls")
    },
    cast_snowball: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_snowball` invoked with stub KitCalls")
    },
    cast_tag_team: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_tag_team` invoked with stub KitCalls")
    },
    cast_walrus_kick: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_walrus_kick` invoked with stub KitCalls")
    },
    cast_walrus_punch: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `tusk::cast_walrus_punch` invoked with stub KitCalls")
    },
    maybe_trigger_walrus_punch: |_: &mut World, _: Entity, _: Entity| -> Option<(i32, i32, u32)> {
        panic!("kit call `tusk::maybe_trigger_walrus_punch` invoked with stub KitCalls")
    },
    on_attack_landed_tag_team: |_: &mut World, _: &Landed| {
        panic!("kit call `tusk::on_attack_landed_tag_team` invoked with stub KitCalls")
    },
    on_attack_landed_tusk: |_: &mut World, _: Entity, _: Entity, _: HitEffect| {
        panic!("kit call `tusk::on_attack_landed_tusk` invoked with stub KitCalls")
    },
    tag_team_bonus_damage: |_: &World, _: Entity, _: Entity| -> i32 {
        panic!("kit call `tusk::tag_team_bonus_damage` invoked with stub KitCalls")
    },
    teardown_tusk: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `tusk::teardown_tusk` invoked with stub KitCalls")
    },
    tick_tusk: |_: &mut World| panic!("kit call `tusk::tick_tusk` invoked with stub KitCalls"),
    walrus_punch_autocast_ready: |_: &World, _: Entity| -> Option<crate::game::AbilityState> {
        panic!("kit call `tusk::walrus_punch_autocast_ready` invoked with stub KitCalls")
    },
    walrus_punch_crit: |_: &World, _: Entity, _: u8| -> i32 {
        panic!("kit call `tusk::walrus_punch_crit` invoked with stub KitCalls")
    },
    walrus_punch_level: |_: &World, _: Entity, _: Entity| -> Option<u8> {
        panic!("kit call `tusk::walrus_punch_level` invoked with stub KitCalls")
    },
};
