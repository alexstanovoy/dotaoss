//! Generated `KitCalls` table and forwarders for `monkey_king`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, Landed, World};
use dotaoss_proto::{Target, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_boundless_strike: fn(&mut World, CastCx) -> CastResult,
    pub cast_mischief: fn(&mut World, CastCx) -> CastResult,
    pub cast_primal_spring_early: fn(&mut World, CastCx) -> CastResult,
    pub cast_transfiguration: fn(&mut World, CastCx) -> CastResult,
    pub cast_tree_dance: fn(&mut World, CastCx) -> CastResult,
    pub cast_untransform: fn(&mut World, CastCx) -> CastResult,
    pub cast_wukongs_command: fn(&mut World, CastCx) -> CastResult,
    pub cleanup_monkey_king: fn(&mut World, Entity, bool),
    pub end_mischief: fn(&mut World, Entity),
    pub finish_mk_leap: fn(&mut World, Entity, Vec2, bool),
    pub on_attack_landed_monkey_king: fn(&mut World, Entity, Entity, dotaoss_core::Damage),
    pub on_damage_monkey_king: fn(&mut World, &[Landed]),
    pub on_wukong_soldier_hit: fn(&mut World, Entity, Option<u32>, Entity),
    pub primal_spring_begins: fn(&mut World, CastCx) -> CastResult,
    pub primal_spring_ends: fn(&mut World, Entity, Target),
    pub primal_spring_holds: fn(&mut World, Entity, Target) -> bool,
    pub tick_monkey_king: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_boundless_strike(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_boundless_strike)(self, a0)
    }
    #[inline]
    pub fn cast_mischief(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_mischief)(self, a0)
    }
    #[inline]
    pub fn cast_primal_spring_early(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_primal_spring_early)(self, a0)
    }
    #[inline]
    pub fn cast_transfiguration(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_transfiguration)(self, a0)
    }
    #[inline]
    pub fn cast_tree_dance(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_tree_dance)(self, a0)
    }
    #[inline]
    pub fn cast_untransform(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_untransform)(self, a0)
    }
    #[inline]
    pub fn cast_wukongs_command(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.cast_wukongs_command)(self, a0)
    }
    #[inline]
    pub fn cleanup_monkey_king(&mut self, a0: Entity, a1: bool) {
        (self.kits.monkey_king.cleanup_monkey_king)(self, a0, a1)
    }
    #[inline]
    pub fn end_mischief(&mut self, a0: Entity) {
        (self.kits.monkey_king.end_mischief)(self, a0)
    }
    #[inline]
    pub fn finish_mk_leap(&mut self, a0: Entity, a1: Vec2, a2: bool) {
        (self.kits.monkey_king.finish_mk_leap)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_attack_landed_monkey_king(
        &mut self,
        a0: Entity,
        a1: Entity,
        a2: dotaoss_core::Damage,
    ) {
        (self.kits.monkey_king.on_attack_landed_monkey_king)(self, a0, a1, a2)
    }
    #[inline]
    pub fn on_damage_monkey_king(&mut self, a0: &[Landed]) {
        (self.kits.monkey_king.on_damage_monkey_king)(self, a0)
    }
    #[inline]
    pub fn on_wukong_soldier_hit(&mut self, a0: Entity, a1: Option<u32>, a2: Entity) {
        (self.kits.monkey_king.on_wukong_soldier_hit)(self, a0, a1, a2)
    }
    #[inline]
    pub fn primal_spring_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.monkey_king.primal_spring_begins)(self, a0)
    }
    #[inline]
    pub fn primal_spring_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.monkey_king.primal_spring_ends)(self, a0, a1)
    }
    #[inline]
    pub fn primal_spring_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.monkey_king.primal_spring_holds)(self, a0, a1)
    }
    #[inline]
    pub fn tick_monkey_king(&mut self) {
        (self.kits.monkey_king.tick_monkey_king)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_boundless_strike: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_boundless_strike` invoked with stub KitCalls")
    },
    cast_mischief: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_mischief` invoked with stub KitCalls")
    },
    cast_primal_spring_early: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_primal_spring_early` invoked with stub KitCalls")
    },
    cast_transfiguration: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_transfiguration` invoked with stub KitCalls")
    },
    cast_tree_dance: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_tree_dance` invoked with stub KitCalls")
    },
    cast_untransform: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_untransform` invoked with stub KitCalls")
    },
    cast_wukongs_command: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::cast_wukongs_command` invoked with stub KitCalls")
    },
    cleanup_monkey_king: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `monkey_king::cleanup_monkey_king` invoked with stub KitCalls")
    },
    end_mischief: |_: &mut World, _: Entity| {
        panic!("kit call `monkey_king::end_mischief` invoked with stub KitCalls")
    },
    finish_mk_leap: |_: &mut World, _: Entity, _: Vec2, _: bool| {
        panic!("kit call `monkey_king::finish_mk_leap` invoked with stub KitCalls")
    },
    on_attack_landed_monkey_king: |_: &mut World, _: Entity, _: Entity, _: dotaoss_core::Damage| {
        panic!("kit call `monkey_king::on_attack_landed_monkey_king` invoked with stub KitCalls")
    },
    on_damage_monkey_king: |_: &mut World, _: &[Landed]| {
        panic!("kit call `monkey_king::on_damage_monkey_king` invoked with stub KitCalls")
    },
    on_wukong_soldier_hit: |_: &mut World, _: Entity, _: Option<u32>, _: Entity| {
        panic!("kit call `monkey_king::on_wukong_soldier_hit` invoked with stub KitCalls")
    },
    primal_spring_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `monkey_king::primal_spring_begins` invoked with stub KitCalls")
    },
    primal_spring_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `monkey_king::primal_spring_ends` invoked with stub KitCalls")
    },
    primal_spring_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `monkey_king::primal_spring_holds` invoked with stub KitCalls")
    },
    tick_monkey_king: |_: &mut World| {
        panic!("kit call `monkey_king::tick_monkey_king` invoked with stub KitCalls")
    },
};
