//! The gold a sale of an item would pay, as the views tell its own side: the whole price while
//! it is untouched and young, half after, nothing for what no shop buys.

use bota_core::rules;
use bota_proto::{ItemId, ItemView, SlotId, Team};

use super::support::*;
use crate::game::{Entity, ItemStack, World, wire_id};

/// The item in a hero's first bag slot, as its own side is told it.
fn told(world: &World, hero: Entity) -> ItemView {
    let view = world.view(Team::Radiant);
    let unit = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(hero))
        .expect("the hero is in its own view");
    unit.items[0].expect("the item is in the first slot")
}

/// A match hero with the pregame's thirty seconds of full refunds behind it, so that only an
/// item's own ten seconds are left to refund it.
fn hero_past_the_pregame_grace() -> (World, Entity) {
    let (mut world, hero) = match_hero();
    run(&mut world, rules::PREGAME_SELL_REFUND_TICKS + 1);
    (world, hero)
}

/// A stack bought now, untouched.
fn bought_now(world: &World, item: ItemId) -> ItemStack {
    ItemStack {
        bought_tick: world.tick,
        ..fresh_stack(item, 0)
    }
}

fn hold(world: &mut World, hero: Entity, stack: ItemStack) {
    world.inventory.get_mut(hero).expect("a bag").slots[0] = Some(stack);
}

#[test]
fn an_untouched_item_tells_its_full_price_through_the_tenth_second_and_half_after() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let stack = bought_now(&world, ItemId::BOOTS);
    hold(&mut world, hero, stack);
    assert_eq!(price_of(ItemId::BOOTS), 500);
    assert_eq!(told(&world, hero).sell_price, Some(500), "new");
    run(&mut world, rules::SELL_REFUND_TICKS);
    assert_eq!(
        told(&world, hero).sell_price,
        Some(500),
        "ten seconds old, as a sale is still paid in full"
    );
    run(&mut world, 1);
    assert_eq!(
        told(&world, hero).sell_price,
        Some(250),
        "one tick older, half"
    );
}

#[test]
fn what_a_sale_pays_matches_the_price_the_view_told() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    for (item, young) in [(ItemId::SAGES_MASK, true), (ItemId::SAGES_MASK, false)] {
        let stack = bought_now(&world, item);
        hold(&mut world, hero, stack);
        if !young {
            run(&mut world, rules::SELL_REFUND_TICKS + 1);
        }
        let price = told(&world, hero).sell_price.expect("it can be sold");
        let before = world.seats[0].gold;
        assert!(world.sell_item(SlotId(0), hero, 0), "sold at its shop");
        assert_eq!(world.seats[0].gold - before, price, "young: {young}");
    }
}

#[test]
fn a_price_that_is_odd_is_halved_down() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let stack = bought_now(&world, ItemId::SAGES_MASK);
    hold(&mut world, hero, stack);
    run(&mut world, rules::SELL_REFUND_TICKS + 1);
    assert_eq!(price_of(ItemId::SAGES_MASK), 175);
    assert_eq!(told(&world, hero).sell_price, Some(87));
}

#[test]
fn a_touched_item_tells_half_though_it_is_new() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let mut stack = bought_now(&world, ItemId::BOOTS);
    stack.touched = true;
    hold(&mut world, hero, stack);
    assert_eq!(told(&world, hero).sell_price, Some(250));
}

#[test]
fn an_item_that_no_shop_buys_tells_no_price() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let stack = bought_now(&world, ItemId::RAPIER);
    hold(&mut world, hero, stack);
    assert_eq!(told(&world, hero).sell_price, None, "a Divine Rapier");
}

#[test]
fn a_gem_is_bought_back_in_full_while_it_is_new_and_not_after() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let stack = bought_now(&world, ItemId::GEM_OF_TRUE_SIGHT);
    hold(&mut world, hero, stack);
    assert_eq!(
        told(&world, hero).sell_price,
        Some(900),
        "within the window"
    );
    run(&mut world, rules::SELL_REFUND_TICKS + 1);
    assert_eq!(told(&world, hero).sell_price, None, "after it");
}

#[test]
fn a_scroll_that_came_for_nothing_tells_no_price() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let scroll = ItemStack::free_scroll(SlotId(0), world.tick);
    hold(&mut world, hero, scroll);
    assert_eq!(told(&world, hero).sell_price, None);
}

#[test]
fn the_stash_the_scroll_slot_and_a_fallen_hero_tell_their_prices_too() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let boots = bought_now(&world, ItemId::BOOTS);
    world.seats[0].stash.slots[0] = Some(boots);
    let scroll = ItemStack {
        charges: 1,
        ..bought_now(&world, ItemId::TOWN_PORTAL_SCROLL)
    };
    world.inventory.get_mut(hero).expect("a bag").town_portal = Some(Some(scroll));
    let mask = bought_now(&world, ItemId::SAGES_MASK);
    hold(&mut world, hero, mask);
    let own = world.view(Team::Radiant);
    let stash = own
        .player(SlotId(0))
        .and_then(|player| player.stash.as_ref())
        .expect("its own stash");
    assert_eq!(stash[0].and_then(|item| item.sell_price), Some(500));
    let portal = own
        .units
        .iter()
        .find(|unit| unit.id == wire_id(hero))
        .and_then(|unit| unit.town_portal)
        .expect("the scroll slot");
    assert_eq!(
        portal.sell_price,
        Some(price_of(ItemId::TOWN_PORTAL_SCROLL))
    );

    world.push_hit(None, hero, 100_000, bota_proto::DamageKind::Pure, None);
    world.step();
    assert!(world.seats[0].dead(), "the hero fell");
    let down = world.view(Team::Radiant);
    let kit = down
        .player(SlotId(0))
        .and_then(|player| player.kit.as_ref())
        .expect("its kit while dead");
    assert_eq!(
        kit.items[0].and_then(|item| item.sell_price),
        Some(87),
        "what a body carried when it fell sells back at the full price no more"
    );
    assert_eq!(
        kit.town_portal.and_then(|item| item.sell_price),
        Some(price_of(ItemId::TOWN_PORTAL_SCROLL)),
        "the fall touches the bag, not the scroll slot"
    );
}

#[test]
fn the_other_side_is_told_no_price_of_what_a_hero_carries() {
    let (mut world, hero) = hero_past_the_pregame_grace();
    let boots = bought_now(&world, ItemId::BOOTS);
    hold(&mut world, hero, boots);
    let at = world.transform.get(hero).expect("it stands").pos;
    seat_hero(&mut world, 1, Team::Dire, at);
    world.settle();
    world.step();
    let view = world.view(Team::Dire);
    let seen = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(hero))
        .expect("the enemy hero stands in sight");
    let boots = seen.items[0].expect("an enemy's items are in sight");
    assert_eq!(boots.id, ItemId::BOOTS);
    assert_eq!(boots.sell_price, None);
}

#[test]
fn a_purchase_of_the_pregame_is_told_in_full_until_thirty_seconds_into_it() {
    let (mut world, hero) = match_hero();
    let stack = bought_now(&world, ItemId::BOOTS);
    hold(&mut world, hero, stack);
    run(&mut world, rules::SELL_REFUND_TICKS * 2);
    assert_eq!(
        told(&world, hero).sell_price,
        Some(500),
        "twenty seconds old, in the pregame's thirty"
    );
    run(&mut world, rules::PREGAME_SELL_REFUND_TICKS);
    assert_eq!(told(&world, hero).sell_price, Some(250), "past them");
}
