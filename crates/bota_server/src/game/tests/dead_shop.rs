//! The shop while a seat's hero lies dead, as in Dota: buying goes to the
//! inventory, with what the body carried counting towards a build; only what
//! was bought since the fall sells back; and what the body carried sells at
//! the full price no more.

use bota_core::item_def;
use bota_proto::{EventKind, ItemId, ItemSlot, Order, RejectReason, SlotId, Target};

use crate::game::{BAG_SLOTS, Entity, World};

use super::support::*;

/// A match whose one hero carries boots and has just fallen, with gold to
/// spend.
fn fallen_with_boots() -> World {
    let (mut world, hero) = match_hero();
    world.seats[0].gold = 5000;
    world.inventory.get_mut(hero).expect("a bag").slots[0] = Some(fresh_stack(ItemId::BOOTS, 0));
    let mut events = Vec::new();
    world.bury(vec![(hero, None)], &mut events);
    world.step();
    assert!(world.seats[0].dead(), "the hero lies dead");
    world
}

fn stash_items(world: &World) -> Vec<ItemId> {
    world.seats[0]
        .stash
        .slots
        .iter()
        .flatten()
        .map(|stack| stack.id)
        .collect()
}

#[test]
fn a_dead_heros_purchases_enter_its_inventory_with_carried_parts_counting() {
    let mut world = fallen_with_boots();
    let walk = Order::Move {
        target: Target::Pos(bota_proto::Vec2::from_ints(5000, 5000)),
    };
    assert_eq!(
        world.validate_order(SlotId(0), None, &walk),
        Err(RejectReason::HeroDead),
        "a body's orders wait for the body"
    );
    let treads = Order::Buy {
        item: ItemId::POWER_TREADS,
    };
    assert_eq!(world.validate_order(SlotId(0), None, &treads), Ok(()));
    let gold = world.seats[0].gold;
    let events = seat_order(&mut world, treads);
    assert!(events.iter().any(|event| event.kind()
        == EventKind::ItemBought {
            slot: SlotId(0),
            item: ItemId::POWER_TREADS,
        }));
    let boots = item_def(ItemId::BOOTS).expect("boots").cost;
    let treads = item_def(ItemId::POWER_TREADS).expect("treads").cost;
    assert_eq!(
        gold - world.seats[0].gold,
        treads - boots,
        "the carried boots are not bought again"
    );
    // The parts bought build with the body's boots at once (Dota: the stash
    // combines with the inventory of a hero lying dead).
    let hero = world.seats[0]
        .unit
        .expect("the dead hero is still its seat's");
    let carried: Vec<ItemId> = world
        .inventory
        .get(hero)
        .expect("the dead hero's bag")
        .held()
        .map(|stack| stack.id)
        .collect();
    assert!(carried.contains(&ItemId::POWER_TREADS), "{carried:?}");
    assert!(!carried.contains(&ItemId::BOOTS));
    // Quick-buy is buying: a single item whole, too.
    seat_order(
        &mut world,
        Order::Buy {
            item: ItemId::TANGO,
        },
    );
    assert!(
        world
            .inventory
            .get(hero)
            .expect("dead inventory")
            .held()
            .any(|stack| stack.id == ItemId::TANGO)
    );
    assert!(!stash_items(&world).contains(&ItemId::TANGO));
}

#[test]
fn while_the_hero_lies_dead_only_what_was_bought_since_it_fell_sells_back() {
    let cfg = config_on(bota_proto::MapId(0));
    let mut world = World::for_match(&cfg, cfg.rng());
    let hero = world.seats[0].unit.expect("hero");
    world.seats[0].gold = 1000;
    world.seats[0].earn_gold(200, crate::game::GoldPool::Reliable);
    world.seats[0].stash.slots[0] = Some(fresh_stack(ItemId::CIRCLET, 0));
    world.inventory.get_mut(hero).expect("a bag").slots[0] = Some(fresh_stack(ItemId::BOOTS, 0));
    run(&mut world, 10);
    let mut events = Vec::new();
    world.bury(vec![(hero, None)], &mut events);
    world.step();
    let sell = |at: usize| Order::Sell {
        slot: ItemSlot(at as u8),
    };
    assert_eq!(
        world.validate_order(SlotId(0), None, &sell(BAG_SLOTS)),
        Err(RejectReason::HeroDead),
        "the stash held it before the fall"
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &sell(0)),
        Err(RejectReason::HeroDead),
        "an inventory item held before the fall cannot be sold for buyback"
    );
    let before = world.seats[0].gold;
    seat_order(
        &mut world,
        Order::Buy {
            item: ItemId::TANGO,
        },
    );
    let paid = before - world.seats[0].gold;
    assert!(paid > 0);
    let at = world
        .inventory
        .get(hero)
        .expect("dead inventory")
        .slots
        .iter()
        .position(|slot| slot.is_some_and(|stack| stack.id == ItemId::TANGO))
        .expect("bought into the dead hero's inventory");
    let gold = world.seats[0].gold;
    let unreliable = world.seats[0].unreliable_gold();
    assert_eq!(world.validate_order(SlotId(0), None, &sell(at)), Ok(()));
    seat_order(&mut world, sell(at));
    assert_eq!(
        world.seats[0].gold - gold,
        paid,
        "untouched and fresh: the whole price back"
    );
    // Sell proceeds go to the unreliable purse.
    assert_eq!(world.seats[0].unreliable_gold() - unreliable, paid);
    assert!(!stash_items(&world).contains(&ItemId::TANGO));
    assert!(
        stash_items(&world).contains(&ItemId::CIRCLET),
        "the older stack stays"
    );
}

#[test]
fn what_a_body_carried_when_it_fell_sells_back_at_the_full_price_no_more() {
    let (mut world, hero) = match_hero();
    world.inventory.get_mut(hero).expect("a bag").slots[0] = Some(fresh_stack(ItemId::BOOTS, 0));
    let mut events = Vec::new();
    world.bury(vec![(hero, None)], &mut events);
    let bag = world.inventory.get(hero).expect("the fallen hero's bag");
    let boots = bag.slots[0].expect("the boots it carried");
    assert!(
        boots.touched,
        "Dota: the sellback timer ends when the carrier dies"
    );
    assert_eq!(world.seats[0].fell, world.tick);
}

/// Normal respawn keeps inventory and stash accessible (Valve's 6.81 Grab All
/// change); moving by seat or by hero handle preserves the layout on respawn.
#[test]
fn a_dead_hero_swaps_inventory_and_stash_and_keeps_its_layout_on_respawn() {
    let mut world = fallen_with_boots();
    let to_backpack = Order::Swap {
        from: ItemSlot(0),
        to: ItemSlot(6),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &to_backpack), Ok(()));
    seat_order(&mut world, to_backpack);
    let carried = |world: &World, at: usize| {
        world.seats[0]
            .unit
            .and_then(|hero| world.inventory.get(hero))
            .and_then(|bag| bag.slots[at])
            .map(|stack| stack.id)
    };
    assert_eq!(
        carried(&world, 6),
        Some(ItemId::BOOTS),
        "moved to the backpack"
    );
    assert_eq!(carried(&world, 0), None);
    let to_stash = Order::Swap {
        from: ItemSlot(6),
        to: ItemSlot(BAG_SLOTS as u8),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &to_stash), Ok(()));
    seat_order(&mut world, to_stash);
    assert_eq!(carried(&world, 6), None);
    assert_eq!(
        world.seats[0].stash.slots[0].map(|stack| stack.id),
        Some(ItemId::BOOTS)
    );
    let back = Order::Swap {
        from: ItemSlot(BAG_SLOTS as u8),
        to: ItemSlot(2),
    };
    let named = world.seats[0].unit.map(crate::game::wire_id);
    assert_eq!(world.validate_order(SlotId(0), named, &back), Ok(()));
    world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: named,
        order: back,
        seq: 0,
        queue: false,
    }]);
    assert_eq!(carried(&world, 2), Some(ItemId::BOOTS));
    assert!(world.seats[0].stash.slots[0].is_none());
    let hero = back_on_its_feet(&mut world);
    assert_eq!(
        slot_of(&world, hero, 2).map(|stack| stack.id),
        Some(ItemId::BOOTS),
        "it stands up with its boots where it put them"
    );
}

/// A match whose hero has just fallen with gold to spend, a circlet bought
/// before the fall in its stash, boots in its bag and gauntlets on its
/// courier, which stands at the home shop: the courier's sales are sales.
fn fallen_beside_a_courier_at_the_shop() -> (World, Entity) {
    let (mut world, hero) = match_hero();
    world.seats[0].gold = 1000;
    world.seats[0].stash.slots[0] = Some(fresh_stack(ItemId::CIRCLET, 0));
    world.inventory.get_mut(hero).expect("a bag").slots[0] = Some(fresh_stack(ItemId::BOOTS, 0));
    let courier = the_courier(&world);
    world
        .inventory
        .get_mut(courier)
        .expect("a courier's bag")
        .slots[0] = Some(fresh_stack(ItemId::GAUNTLETS, 0));
    run(&mut world, 10);
    world.bury(vec![(hero, None)], &mut Vec::new());
    world.step();
    assert!(world.seats[0].dead(), "the hero lies dead");
    assert!(world.at_any_shop(courier), "the courier stands at the shop");
    (world, courier)
}

fn sell(at: usize) -> Order {
    Order::Sell {
        slot: ItemSlot(at as u8),
    }
}

/// Seat 0 orders its courier, and the world advances one tick.
fn courier_order(world: &mut World, courier: Entity, order: Order) {
    world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: Some(crate::game::wire_id(courier)),
        order,
        seq: 0,
        queue: false,
    }]);
}

/// The courier's sale of `at` is refused as the hero's would be, and a
/// trusted one changes neither the purse nor the slot.
fn assert_courier_cannot_sell(world: &mut World, courier: Entity, at: usize, item: ItemId) {
    let named = Some(crate::game::wire_id(courier));
    assert_eq!(
        world.validate_order(SlotId(0), named, &sell(at)),
        Err(RejectReason::HeroDead),
        "bought before the fall: no sale while the hero lies dead, whoever sells"
    );
    let gold = world.seats[0].gold;
    courier_order(world, courier, sell(at));
    assert_eq!(world.seats[0].gold, gold, "nothing was paid for it");
    let held = if at >= BAG_SLOTS {
        world.seats[0].stash.slots[at - BAG_SLOTS]
    } else {
        slot_of(world, courier, at)
    };
    assert_eq!(held.map(|stack| stack.id), Some(item), "it stays unsold");
}

#[test]
fn a_dead_seat_cannot_sell_its_stash_from_before_the_fall_through_its_courier() {
    let (mut world, courier) = fallen_beside_a_courier_at_the_shop();
    assert_courier_cannot_sell(&mut world, courier, BAG_SLOTS, ItemId::CIRCLET);
}

#[test]
fn a_dead_seat_cannot_sell_what_its_courier_carried_from_before_the_fall_at_the_shop() {
    let (mut world, courier) = fallen_beside_a_courier_at_the_shop();
    assert_courier_cannot_sell(&mut world, courier, 0, ItemId::GAUNTLETS);
}

#[test]
fn a_dead_seat_cannot_sell_a_stack_it_swapped_into_the_stash_through_its_courier() {
    let (mut world, courier) = fallen_beside_a_courier_at_the_shop();
    let to_stash = Order::Swap {
        from: ItemSlot(0),
        to: ItemSlot(BAG_SLOTS as u8 + 1),
    };
    assert_eq!(world.validate_order(SlotId(0), None, &to_stash), Ok(()));
    seat_order(&mut world, to_stash);
    assert_eq!(
        world.seats[0].stash.slots[1].map(|stack| stack.id),
        Some(ItemId::BOOTS),
        "the dead hero's boots went into the stash"
    );
    assert_courier_cannot_sell(&mut world, courier, BAG_SLOTS + 1, ItemId::BOOTS);
}

#[test]
fn a_courier_sells_for_a_dead_seat_once_its_hero_stands_again() {
    let (mut world, courier) = fallen_beside_a_courier_at_the_shop();
    back_on_its_feet(&mut world);
    let named = Some(crate::game::wire_id(courier));
    assert_eq!(
        world.validate_order(SlotId(0), named, &sell(BAG_SLOTS)),
        Ok(())
    );
    let gold = world.seats[0].gold;
    courier_order(&mut world, courier, sell(BAG_SLOTS));
    assert!(world.seats[0].gold > gold, "a living seat's courier sells");
    assert!(world.seats[0].stash.slots[0].is_none());
}

/// A lockstep match whose hero fell with a circlet bought before the fall
/// in its stash and gold to spend, its courier standing at the home shop:
/// the match, the fallen hero and the seat's name for its courier.
fn a_local_match_fallen_beside_its_courier_at_the_shop()
-> (crate::local::LocalMatch, Entity, bota_proto::EntityId) {
    let cfg = super::local::mid_config();
    let (mut local, _) =
        crate::local::LocalMatch::new(&cfg, &[crate::game::OrderDelay::NONE]).expect("a match");
    let world = local.world_mut();
    let hero = world.seats[0].unit.expect("standing");
    world.seats[0].gold = 1000;
    world.seats[0].stash.slots[0] = Some(fresh_stack(ItemId::CIRCLET, 0));
    for _ in 0..10 {
        local.step(&[&[], &[]]).expect("a step");
    }
    let world = local.world_mut();
    world.bury(vec![(hero, None)], &mut Vec::new());
    let courier = world.seats[0].courier.expect("a courier");
    let shop = bota_core::fountain_pos(world.map, bota_proto::Team::Radiant);
    world.transform.get_mut(courier).expect("standing").pos = shop;
    world.settle();
    local.step(&[&[], &[]]).expect("a step");
    let world = local.world();
    assert!(world.seats[0].dead(), "the hero lies dead");
    assert!(world.at_any_shop(courier), "the courier stands at the shop");
    let named = local.handle_of(0, courier).expect("its own courier");
    (local, hero, named)
}

/// Seat 0 gives one order on the view of this tick, and the match steps:
/// what the order was refused for, if it was.
fn local_order(
    local: &mut crate::local::LocalMatch,
    seq: u32,
    unit: Option<bota_proto::EntityId>,
    order: Order,
) -> Option<RejectReason> {
    use bota_proto::{OutgoingOrder, ServerMsg};
    let given = OutgoingOrder {
        seq,
        unit,
        order,
        seen: local.tick(),
        queue: false,
    };
    let streams = local.step(&[&[given], &[]]).expect("a step");
    streams[0].iter().find_map(|msg| match msg {
        ServerMsg::OrderRejected { seq: at, reason } if *at == seq => Some(*reason),
        _ => None,
    })
}

/// The lockstep path end to end: a dead seat's courier sells what the seat
/// bought during the death, and its sale of a stack from before the fall is
/// answered with `HeroDead`.
#[test]
fn a_local_matchs_dead_seat_sells_through_its_courier_only_what_it_bought_since_the_fall() {
    let (mut local, hero, courier) = a_local_match_fallen_beside_its_courier_at_the_shop();
    let buy = Order::Buy {
        item: ItemId::TANGO,
    };
    assert_eq!(local_order(&mut local, 1, None, buy), None);
    let bag = local.world().inventory.get(hero).expect("dead inventory");
    let bought = bag
        .slots
        .iter()
        .position(|slot| slot.is_some_and(|stack| stack.id == ItemId::TANGO))
        .expect("bought into the dead hero's inventory");
    let to_stash = Order::Swap {
        from: ItemSlot(bought as u8),
        to: ItemSlot(BAG_SLOTS as u8 + 1),
    };
    assert_eq!(local_order(&mut local, 2, None, to_stash), None);
    let gold = local.world().seats[0].gold;
    let fresh = sell(BAG_SLOTS + 1);
    assert_eq!(
        local_order(&mut local, 3, Some(courier), fresh),
        None,
        "bought during the death"
    );
    assert!(local.world().seats[0].stash.slots[1].is_none(), "sold");
    assert!(local.world().seats[0].gold > gold, "and paid for");
    let gold = local.world().seats[0].gold;
    assert_eq!(
        local_order(&mut local, 4, Some(courier), sell(BAG_SLOTS)),
        Some(RejectReason::HeroDead)
    );
    assert_eq!(local.world().seats[0].gold, gold);
    assert_eq!(
        local.world().seats[0].stash.slots[0].map(|stack| stack.id),
        Some(ItemId::CIRCLET),
        "bought before the fall: it stays"
    );
}

#[test]
fn a_courier_unmarks_pre_fall_cargo_on_arrival_and_a_second_death_protects_new_cargo() {
    let (mut world, courier) = fallen_beside_a_courier_at_the_shop();
    let shop = world.pos(courier).expect("courier at shop");
    assert!(world.move_item(SlotId(0), courier, BAG_SLOTS, 1));
    assert_courier_cannot_sell(&mut world, courier, 1, ItemId::CIRCLET);

    world.transform.get_mut(courier).expect("courier").pos = bota_proto::Vec2::from_ints(0, 0);
    let named = Some(crate::game::wire_id(courier));
    assert!(!world.at_any_shop(courier));
    for marked in [true, false, true] {
        assert_eq!(world.validate_order(SlotId(0), named, &sell(1)), Ok(()));
        courier_order(&mut world, courier, sell(1));
        assert_eq!(slot_of(&world, courier, 1).unwrap().for_sale, marked);
    }
    world.transform.get_mut(courier).expect("courier").pos = shop;
    let gold = world.seats[0].gold;
    world.settle_sales();
    assert_eq!(world.seats[0].gold, gold);
    assert!(!slot_of(&world, courier, 1).unwrap().for_sale);

    let hero = world.seats[0].unit.expect("hero");
    seat_order(
        &mut world,
        Order::Buy {
            item: ItemId::TANGO,
        },
    );
    seat_order(&mut world, Order::Buyback);
    assert!(!world.seats[0].dead());
    let bought = world
        .inventory
        .get(hero)
        .expect("bag")
        .slots
        .iter()
        .position(|slot| slot.is_some_and(|stack| stack.id == ItemId::TANGO))
        .expect("Tango bought during first death");
    assert!(world.move_item(SlotId(0), hero, bought, BAG_SLOTS));
    assert!(world.move_item(SlotId(0), courier, BAG_SLOTS, 2));
    assert_eq!(world.validate_order(SlotId(0), named, &sell(2)), Ok(()));

    world.bury(vec![(hero, None)], &mut Vec::new());
    world.step();
    assert!(world.seats[0].dead());
    assert_courier_cannot_sell(&mut world, courier, 2, ItemId::TANGO);
}
