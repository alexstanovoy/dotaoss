//! Generated `KitCalls` table and forwarders for `lone_druid`.

use crate::game::systems::lone_druid::BearShardPurchase;
use crate::game::{BearFetch, CastCx, CastResult, Drift, Entity, Event, ItemStack, Landed, World};
use dotaoss_proto::{AbilityId, TalentSlot, Talents, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub bear_has_shard: fn(&World, Entity) -> bool,
    pub bear_return_holds: fn(&mut World, Entity, Target) -> bool,
    pub bear_returns: fn(&mut World, Entity, Target),
    pub bear_talents: fn(&World, Entity) -> Option<Talents>,
    pub begin_bear_return: fn(&mut World, CastCx) -> CastResult,
    pub buy_bear_shard: fn(&mut World, BearShardPurchase, &mut Vec<Event>) -> Result<(), Drift>,
    pub cast_entangle: fn(&mut World, CastCx) -> CastResult,
    pub cast_savage_roar: fn(&mut World, CastCx) -> CastResult,
    pub cast_savage_roar_bear: fn(&mut World, CastCx) -> CastResult,
    pub cast_spirit_bear: fn(&mut World, CastCx) -> CastResult,
    pub cast_spirit_bear_fetch: fn(&mut World, CastCx) -> CastResult,
    pub cast_summon_lone_druid: fn(&mut World, CastCx) -> CastResult,
    pub cast_true_form: fn(&mut World, CastCx) -> CastResult,
    pub clear_bear_sale_marks: fn(&mut World, Entity),
    pub constrain_fetch_positions: fn(&mut World),
    pub fall_of_stored_druid: fn(&mut World, Entity) -> Option<Entity>,
    pub fetch_holds: fn(&World, &BearFetch) -> bool,
    pub settle_bear_fall: fn(&mut World, Entity),
    pub settle_lone_druid_blows: fn(&mut World, &[Landed]),
    pub share_savage_roar_cooldown: fn(&mut World, Entity, AbilityId, u32),
    pub spirit_bear_scepter: fn(&World, Entity) -> Option<&ItemStack>,
    pub stored_druid_ready: fn(&World, Entity) -> Option<Entity>,
    pub take_bear_talent: fn(&mut World, Entity, TalentSlot) -> Result<(), Drift>,
    pub teardown_lone_druid: fn(&mut World, Entity),
    pub tick_lone_druid: fn(&mut World),
    pub toggle_bear_shard: fn(&mut World, Entity),
    pub try_store_lone_druid: fn(&mut World, Entity) -> bool,
}

impl World {
    #[inline]
    pub fn bear_has_shard(&self, a0: Entity) -> bool {
        (self.kits.lone_druid.bear_has_shard)(self, a0)
    }
    #[inline]
    pub fn bear_return_holds(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.lone_druid.bear_return_holds)(self, a0, a1)
    }
    #[inline]
    pub fn bear_returns(&mut self, a0: Entity, a1: Target) {
        (self.kits.lone_druid.bear_returns)(self, a0, a1)
    }
    #[inline]
    pub fn bear_talents(&self, a0: Entity) -> Option<Talents> {
        (self.kits.lone_druid.bear_talents)(self, a0)
    }
    #[inline]
    pub fn begin_bear_return(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.begin_bear_return)(self, a0)
    }
    #[inline]
    pub fn buy_bear_shard(
        &mut self,
        a0: BearShardPurchase,
        a1: &mut Vec<Event>,
    ) -> Result<(), Drift> {
        (self.kits.lone_druid.buy_bear_shard)(self, a0, a1)
    }
    #[inline]
    pub fn cast_entangle(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_entangle)(self, a0)
    }
    #[inline]
    pub fn cast_savage_roar(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_savage_roar)(self, a0)
    }
    #[inline]
    pub fn cast_savage_roar_bear(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_savage_roar_bear)(self, a0)
    }
    #[inline]
    pub fn cast_spirit_bear(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_spirit_bear)(self, a0)
    }
    #[inline]
    pub fn cast_spirit_bear_fetch(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_spirit_bear_fetch)(self, a0)
    }
    #[inline]
    pub fn cast_summon_lone_druid(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_summon_lone_druid)(self, a0)
    }
    #[inline]
    pub fn cast_true_form(&mut self, a0: CastCx) -> CastResult {
        (self.kits.lone_druid.cast_true_form)(self, a0)
    }
    #[inline]
    pub fn clear_bear_sale_marks(&mut self, a0: Entity) {
        (self.kits.lone_druid.clear_bear_sale_marks)(self, a0)
    }
    #[inline]
    pub fn constrain_fetch_positions(&mut self) {
        (self.kits.lone_druid.constrain_fetch_positions)(self)
    }
    #[inline]
    pub fn fall_of_stored_druid(&mut self, a0: Entity) -> Option<Entity> {
        (self.kits.lone_druid.fall_of_stored_druid)(self, a0)
    }
    #[inline]
    pub fn fetch_holds(&self, a0: &BearFetch) -> bool {
        (self.kits.lone_druid.fetch_holds)(self, a0)
    }
    #[inline]
    pub fn settle_bear_fall(&mut self, a0: Entity) {
        (self.kits.lone_druid.settle_bear_fall)(self, a0)
    }
    #[inline]
    pub fn settle_lone_druid_blows(&mut self, a0: &[Landed]) {
        (self.kits.lone_druid.settle_lone_druid_blows)(self, a0)
    }
    #[inline]
    pub fn share_savage_roar_cooldown(&mut self, a0: Entity, a1: AbilityId, a2: u32) {
        (self.kits.lone_druid.share_savage_roar_cooldown)(self, a0, a1, a2)
    }
    #[inline]
    pub fn spirit_bear_scepter(&self, a0: Entity) -> Option<&ItemStack> {
        (self.kits.lone_druid.spirit_bear_scepter)(self, a0)
    }
    #[inline]
    pub fn stored_druid_ready(&self, a0: Entity) -> Option<Entity> {
        (self.kits.lone_druid.stored_druid_ready)(self, a0)
    }
    #[inline]
    pub fn take_bear_talent(&mut self, a0: Entity, a1: TalentSlot) -> Result<(), Drift> {
        (self.kits.lone_druid.take_bear_talent)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_lone_druid(&mut self, a0: Entity) {
        (self.kits.lone_druid.teardown_lone_druid)(self, a0)
    }
    #[inline]
    pub fn tick_lone_druid(&mut self) {
        (self.kits.lone_druid.tick_lone_druid)(self)
    }
    #[inline]
    pub fn toggle_bear_shard(&mut self, a0: Entity) {
        (self.kits.lone_druid.toggle_bear_shard)(self, a0)
    }
    #[inline]
    pub fn try_store_lone_druid(&mut self, a0: Entity) -> bool {
        (self.kits.lone_druid.try_store_lone_druid)(self, a0)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    bear_has_shard: |_: &World, _: Entity| -> bool {
        panic!("kit call `lone_druid::bear_has_shard` invoked with stub KitCalls")
    },
    bear_return_holds: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `lone_druid::bear_return_holds` invoked with stub KitCalls")
    },
    bear_returns: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `lone_druid::bear_returns` invoked with stub KitCalls")
    },
    bear_talents: |_: &World, _: Entity| -> Option<Talents> {
        panic!("kit call `lone_druid::bear_talents` invoked with stub KitCalls")
    },
    begin_bear_return: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::begin_bear_return` invoked with stub KitCalls")
    },
    buy_bear_shard: |_: &mut World,
                     _: BearShardPurchase,
                     _: &mut Vec<Event>|
     -> Result<(), Drift> {
        panic!("kit call `lone_druid::buy_bear_shard` invoked with stub KitCalls")
    },
    cast_entangle: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_entangle` invoked with stub KitCalls")
    },
    cast_savage_roar: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_savage_roar` invoked with stub KitCalls")
    },
    cast_savage_roar_bear: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_savage_roar_bear` invoked with stub KitCalls")
    },
    cast_spirit_bear: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_spirit_bear` invoked with stub KitCalls")
    },
    cast_spirit_bear_fetch: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_spirit_bear_fetch` invoked with stub KitCalls")
    },
    cast_summon_lone_druid: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_summon_lone_druid` invoked with stub KitCalls")
    },
    cast_true_form: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `lone_druid::cast_true_form` invoked with stub KitCalls")
    },
    clear_bear_sale_marks: |_: &mut World, _: Entity| {
        panic!("kit call `lone_druid::clear_bear_sale_marks` invoked with stub KitCalls")
    },
    constrain_fetch_positions: |_: &mut World| {
        panic!("kit call `lone_druid::constrain_fetch_positions` invoked with stub KitCalls")
    },
    fall_of_stored_druid: |_: &mut World, _: Entity| -> Option<Entity> {
        panic!("kit call `lone_druid::fall_of_stored_druid` invoked with stub KitCalls")
    },
    fetch_holds: |_: &World, _: &BearFetch| -> bool {
        panic!("kit call `lone_druid::fetch_holds` invoked with stub KitCalls")
    },
    settle_bear_fall: |_: &mut World, _: Entity| {
        panic!("kit call `lone_druid::settle_bear_fall` invoked with stub KitCalls")
    },
    settle_lone_druid_blows: |_: &mut World, _: &[Landed]| {
        panic!("kit call `lone_druid::settle_lone_druid_blows` invoked with stub KitCalls")
    },
    share_savage_roar_cooldown: |_: &mut World, _: Entity, _: AbilityId, _: u32| {
        panic!("kit call `lone_druid::share_savage_roar_cooldown` invoked with stub KitCalls")
    },
    spirit_bear_scepter: |_: &World, _: Entity| -> Option<&ItemStack> {
        panic!("kit call `lone_druid::spirit_bear_scepter` invoked with stub KitCalls")
    },
    stored_druid_ready: |_: &World, _: Entity| -> Option<Entity> {
        panic!("kit call `lone_druid::stored_druid_ready` invoked with stub KitCalls")
    },
    take_bear_talent: |_: &mut World, _: Entity, _: TalentSlot| -> Result<(), Drift> {
        panic!("kit call `lone_druid::take_bear_talent` invoked with stub KitCalls")
    },
    teardown_lone_druid: |_: &mut World, _: Entity| {
        panic!("kit call `lone_druid::teardown_lone_druid` invoked with stub KitCalls")
    },
    tick_lone_druid: |_: &mut World| {
        panic!("kit call `lone_druid::tick_lone_druid` invoked with stub KitCalls")
    },
    toggle_bear_shard: |_: &mut World, _: Entity| {
        panic!("kit call `lone_druid::toggle_bear_shard` invoked with stub KitCalls")
    },
    try_store_lone_druid: |_: &mut World, _: Entity| -> bool {
        panic!("kit call `lone_druid::try_store_lone_druid` invoked with stub KitCalls")
    },
};
