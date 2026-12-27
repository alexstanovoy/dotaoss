//! Generated `KitCalls` table and forwarders for `kez`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, StatOverlay, World};
use dotaoss_proto::{AbilityId as Ab, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub adopt_kez_stance: fn(&mut World, Entity, Entity),
    pub apply_discipline: fn(&mut World, Entity, bool),
    pub begin_raptor_dance_windup: fn(&mut World, Entity, Target),
    pub break_ravens_veil: fn(&mut World, Entity),
    pub cancel_raptor_dance_windup: fn(&mut World, Entity, Target),
    pub cast_echo_slash: fn(&mut World, CastCx) -> CastResult,
    pub cast_falcon_rush: fn(&mut World, CastCx) -> CastResult,
    pub cast_grappling_claw: fn(&mut World, CastCx) -> CastResult,
    pub cast_kazurai_katana: fn(&mut World, CastCx) -> CastResult,
    pub cast_parry_cancel: fn(&mut World, CastCx) -> CastResult,
    pub cast_ravens_veil: fn(&mut World, CastCx) -> CastResult,
    pub cast_shodo_sai: fn(&mut World, CastCx) -> CastResult,
    pub cast_switch_discipline: fn(&mut World, CastCx) -> CastResult,
    pub cast_talon_toss: fn(&mut World, CastCx) -> CastResult,
    pub drop_kez_stance: fn(&mut World, Entity),
    pub gather_discipline_overlays:
        fn(&mut World, Option<&[Entity]>, &mut Vec<(Entity, StatOverlay)>),
    pub grappling_claw_impact: fn(&mut World, Entity, crate::game::TrackingProjectile, u8, bool),
    pub impaled: fn(&World, Entity) -> bool,
    pub on_cast_raptor_dance: fn(&mut World, CastCx) -> CastResult,
    pub share_discipline_cooldown: fn(&mut World, Entity, Ab, usize, u32),
    pub teardown_kez: fn(&mut World, Entity),
}

impl World {
    #[inline]
    pub fn adopt_kez_stance(&mut self, a0: Entity, a1: Entity) {
        (self.kits.kez.adopt_kez_stance)(self, a0, a1)
    }
    #[inline]
    pub fn apply_discipline(&mut self, a0: Entity, a1: bool) {
        (self.kits.kez.apply_discipline)(self, a0, a1)
    }
    #[inline]
    pub fn begin_raptor_dance_windup(&mut self, a0: Entity, a1: Target) {
        (self.kits.kez.begin_raptor_dance_windup)(self, a0, a1)
    }
    #[inline]
    pub fn break_ravens_veil(&mut self, a0: Entity) {
        (self.kits.kez.break_ravens_veil)(self, a0)
    }
    #[inline]
    pub fn cancel_raptor_dance_windup(&mut self, a0: Entity, a1: Target) {
        (self.kits.kez.cancel_raptor_dance_windup)(self, a0, a1)
    }
    #[inline]
    pub fn cast_echo_slash(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_echo_slash)(self, a0)
    }
    #[inline]
    pub fn cast_falcon_rush(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_falcon_rush)(self, a0)
    }
    #[inline]
    pub fn cast_grappling_claw(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_grappling_claw)(self, a0)
    }
    #[inline]
    pub fn cast_kazurai_katana(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_kazurai_katana)(self, a0)
    }
    #[inline]
    pub fn cast_parry_cancel(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_parry_cancel)(self, a0)
    }
    #[inline]
    pub fn cast_ravens_veil(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_ravens_veil)(self, a0)
    }
    #[inline]
    pub fn cast_shodo_sai(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_shodo_sai)(self, a0)
    }
    #[inline]
    pub fn cast_switch_discipline(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_switch_discipline)(self, a0)
    }
    #[inline]
    pub fn cast_talon_toss(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.cast_talon_toss)(self, a0)
    }
    #[inline]
    pub fn drop_kez_stance(&mut self, a0: Entity) {
        (self.kits.kez.drop_kez_stance)(self, a0)
    }
    #[inline]
    pub fn gather_discipline_overlays(
        &mut self,
        a0: Option<&[Entity]>,
        a1: &mut Vec<(Entity, StatOverlay)>,
    ) {
        (self.kits.kez.gather_discipline_overlays)(self, a0, a1)
    }
    #[inline]
    pub fn grappling_claw_impact(
        &mut self,
        a0: Entity,
        a1: crate::game::TrackingProjectile,
        a2: u8,
        a3: bool,
    ) {
        (self.kits.kez.grappling_claw_impact)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn impaled(&self, a0: Entity) -> bool {
        (self.kits.kez.impaled)(self, a0)
    }
    #[inline]
    pub fn on_cast_raptor_dance(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kez.on_cast_raptor_dance)(self, a0)
    }
    #[inline]
    pub fn share_discipline_cooldown(&mut self, a0: Entity, a1: Ab, a2: usize, a3: u32) {
        (self.kits.kez.share_discipline_cooldown)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn teardown_kez(&mut self, a0: Entity) {
        (self.kits.kez.teardown_kez)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    adopt_kez_stance: |_: &mut World, _: Entity, _: Entity| {
        panic!("kit call `kez::adopt_kez_stance` invoked with stub KitCalls")
    },
    apply_discipline: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `kez::apply_discipline` invoked with stub KitCalls")
    },
    begin_raptor_dance_windup: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `kez::begin_raptor_dance_windup` invoked with stub KitCalls")
    },
    break_ravens_veil: |_: &mut World, _: Entity| {
        panic!("kit call `kez::break_ravens_veil` invoked with stub KitCalls")
    },
    cancel_raptor_dance_windup: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `kez::cancel_raptor_dance_windup` invoked with stub KitCalls")
    },
    cast_echo_slash: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_echo_slash` invoked with stub KitCalls")
    },
    cast_falcon_rush: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_falcon_rush` invoked with stub KitCalls")
    },
    cast_grappling_claw: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_grappling_claw` invoked with stub KitCalls")
    },
    cast_kazurai_katana: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_kazurai_katana` invoked with stub KitCalls")
    },
    cast_parry_cancel: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_parry_cancel` invoked with stub KitCalls")
    },
    cast_ravens_veil: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_ravens_veil` invoked with stub KitCalls")
    },
    cast_shodo_sai: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_shodo_sai` invoked with stub KitCalls")
    },
    cast_switch_discipline: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_switch_discipline` invoked with stub KitCalls")
    },
    cast_talon_toss: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::cast_talon_toss` invoked with stub KitCalls")
    },
    drop_kez_stance: |_: &mut World, _: Entity| {
        panic!("kit call `kez::drop_kez_stance` invoked with stub KitCalls")
    },
    gather_discipline_overlays:
        |_: &mut World, _: Option<&[Entity]>, _: &mut Vec<(Entity, StatOverlay)>| {
            panic!("kit call `kez::gather_discipline_overlays` invoked with stub KitCalls")
        },
    grappling_claw_impact: |_: &mut World,
                            _: Entity,
                            _: crate::game::TrackingProjectile,
                            _: u8,
                            _: bool| {
        panic!("kit call `kez::grappling_claw_impact` invoked with stub KitCalls")
    },
    impaled: |_: &World, _: Entity| -> bool {
        panic!("kit call `kez::impaled` invoked with stub KitCalls")
    },
    on_cast_raptor_dance: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kez::on_cast_raptor_dance` invoked with stub KitCalls")
    },
    share_discipline_cooldown: |_: &mut World, _: Entity, _: Ab, _: usize, _: u32| {
        panic!("kit call `kez::share_discipline_cooldown` invoked with stub KitCalls")
    },
    teardown_kez: |_: &mut World, _: Entity| {
        panic!("kit call `kez::teardown_kez` invoked with stub KitCalls")
    },
};
