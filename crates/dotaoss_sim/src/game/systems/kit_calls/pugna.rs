//! Generated `KitCalls` table and forwarders for `pugna`.

use crate::game::systems::pugna::LifeDrainLink;
use crate::game::{CastCx, CastResult, Entity, Event, Landed, World};
use dotaoss_proto::{AbilityId, ItemSlot, Target};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_decrepify: fn(&mut World, CastCx) -> CastResult,
    pub cast_during_oblivion_drain:
        fn(&mut World, Entity, crate::game::BookSlot, Target, &mut Vec<Event>) -> bool,
    pub cast_nether_blast: fn(&mut World, CastCx) -> CastResult,
    pub cast_nether_ward: fn(&mut World, CastCx) -> CastResult,
    pub clear_drain_markers: fn(&mut World, LifeDrainLink),
    pub consume_oblivion_savant_charge: fn(&mut World, Entity),
    pub is_allied_nether_ward: fn(&World, Entity, Entity) -> bool,
    pub life_drain_begins: fn(&mut World, CastCx) -> CastResult,
    pub life_drain_during: fn(&mut World, Entity, Target) -> bool,
    pub life_drain_ends: fn(&mut World, Entity, Target),
    pub oblivion_savant_charges: fn(&World, Entity) -> u8,
    pub on_damage_pugna: fn(&mut World, &[Landed]),
    pub on_mana_spent_nether_ward: fn(&mut World, Entity, i32),
    pub record_oblivion_cast: fn(&mut World, Entity, AbilityId),
    pub teardown_pugna: fn(&mut World, Entity, bool),
    pub tick_pugna: fn(&mut World),
    pub use_item_during_channel: fn(&mut World, Entity, ItemSlot, Target, &mut Vec<Event>) -> bool,
}

impl World {
    #[inline]
    pub fn cast_decrepify(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pugna.cast_decrepify)(self, a0)
    }
    #[inline]
    pub fn cast_during_oblivion_drain(
        &mut self,
        a0: Entity,
        a1: crate::game::BookSlot,
        a2: Target,
        a3: &mut Vec<Event>,
    ) -> bool {
        (self.kits.pugna.cast_during_oblivion_drain)(self, a0, a1, a2, a3)
    }
    #[inline]
    pub fn cast_nether_blast(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pugna.cast_nether_blast)(self, a0)
    }
    #[inline]
    pub fn cast_nether_ward(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pugna.cast_nether_ward)(self, a0)
    }
    #[inline]
    pub fn clear_drain_markers(&mut self, a0: LifeDrainLink) {
        (self.kits.pugna.clear_drain_markers)(self, a0)
    }
    #[inline]
    pub fn consume_oblivion_savant_charge(&mut self, a0: Entity) {
        (self.kits.pugna.consume_oblivion_savant_charge)(self, a0)
    }
    #[inline]
    pub fn is_allied_nether_ward(&self, a0: Entity, a1: Entity) -> bool {
        (self.kits.pugna.is_allied_nether_ward)(self, a0, a1)
    }
    #[inline]
    pub fn life_drain_begins(&mut self, a0: CastCx) -> CastResult {
        (self.kits.pugna.life_drain_begins)(self, a0)
    }
    #[inline]
    pub fn life_drain_during(&mut self, a0: Entity, a1: Target) -> bool {
        (self.kits.pugna.life_drain_during)(self, a0, a1)
    }
    #[inline]
    pub fn life_drain_ends(&mut self, a0: Entity, a1: Target) {
        (self.kits.pugna.life_drain_ends)(self, a0, a1)
    }
    #[inline]
    pub fn oblivion_savant_charges(&self, a0: Entity) -> u8 {
        (self.kits.pugna.oblivion_savant_charges)(self, a0)
    }
    #[inline]
    pub fn on_damage_pugna(&mut self, a0: &[Landed]) {
        (self.kits.pugna.on_damage_pugna)(self, a0)
    }
    #[inline]
    pub fn on_mana_spent_nether_ward(&mut self, a0: Entity, a1: i32) {
        (self.kits.pugna.on_mana_spent_nether_ward)(self, a0, a1)
    }
    #[inline]
    pub fn record_oblivion_cast(&mut self, a0: Entity, a1: AbilityId) {
        (self.kits.pugna.record_oblivion_cast)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_pugna(&mut self, a0: Entity, a1: bool) {
        (self.kits.pugna.teardown_pugna)(self, a0, a1)
    }
    #[inline]
    pub fn tick_pugna(&mut self) {
        (self.kits.pugna.tick_pugna)(self)
    }
    #[inline]
    pub fn use_item_during_channel(
        &mut self,
        a0: Entity,
        a1: ItemSlot,
        a2: Target,
        a3: &mut Vec<Event>,
    ) -> bool {
        (self.kits.pugna.use_item_during_channel)(self, a0, a1, a2, a3)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_decrepify: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pugna::cast_decrepify` invoked with stub KitCalls")
    },
    cast_during_oblivion_drain: |_: &mut World,
                                 _: Entity,
                                 _: crate::game::BookSlot,
                                 _: Target,
                                 _: &mut Vec<Event>|
     -> bool {
        panic!("kit call `pugna::cast_during_oblivion_drain` invoked with stub KitCalls")
    },
    cast_nether_blast: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pugna::cast_nether_blast` invoked with stub KitCalls")
    },
    cast_nether_ward: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pugna::cast_nether_ward` invoked with stub KitCalls")
    },
    clear_drain_markers: |_: &mut World, _: LifeDrainLink| {
        panic!("kit call `pugna::clear_drain_markers` invoked with stub KitCalls")
    },
    consume_oblivion_savant_charge: |_: &mut World, _: Entity| {
        panic!("kit call `pugna::consume_oblivion_savant_charge` invoked with stub KitCalls")
    },
    is_allied_nether_ward: |_: &World, _: Entity, _: Entity| -> bool {
        panic!("kit call `pugna::is_allied_nether_ward` invoked with stub KitCalls")
    },
    life_drain_begins: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `pugna::life_drain_begins` invoked with stub KitCalls")
    },
    life_drain_during: |_: &mut World, _: Entity, _: Target| -> bool {
        panic!("kit call `pugna::life_drain_during` invoked with stub KitCalls")
    },
    life_drain_ends: |_: &mut World, _: Entity, _: Target| {
        panic!("kit call `pugna::life_drain_ends` invoked with stub KitCalls")
    },
    oblivion_savant_charges: |_: &World, _: Entity| -> u8 {
        panic!("kit call `pugna::oblivion_savant_charges` invoked with stub KitCalls")
    },
    on_damage_pugna: |_: &mut World, _: &[Landed]| {
        panic!("kit call `pugna::on_damage_pugna` invoked with stub KitCalls")
    },
    on_mana_spent_nether_ward: |_: &mut World, _: Entity, _: i32| {
        panic!("kit call `pugna::on_mana_spent_nether_ward` invoked with stub KitCalls")
    },
    record_oblivion_cast: |_: &mut World, _: Entity, _: AbilityId| {
        panic!("kit call `pugna::record_oblivion_cast` invoked with stub KitCalls")
    },
    teardown_pugna: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `pugna::teardown_pugna` invoked with stub KitCalls")
    },
    tick_pugna: |_: &mut World| panic!("kit call `pugna::tick_pugna` invoked with stub KitCalls"),
    use_item_during_channel: |_: &mut World,
                              _: Entity,
                              _: ItemSlot,
                              _: Target,
                              _: &mut Vec<Event>|
     -> bool {
        panic!("kit call `pugna::use_item_during_channel` invoked with stub KitCalls")
    },
};
