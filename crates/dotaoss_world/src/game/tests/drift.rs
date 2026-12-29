//! What a released server does when carrying an order out finds what its check ruled out: the action is given up, the
//! drift counted, and the match goes on. The last test gives a match orders no player would, and none drifts.

use crate::kits::LoneDruidKit2 as _;
use dotaoss_core::rules::{MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK};
use dotaoss_core::{Berth, GoldRange, rules};
use dotaoss_proto::{
    AbilityId, Cheat, EntityId, HeroId, ItemId, ModifierSpec, ModifierTicks, NavTarget, NeutralId,
    Order, QueueMode, RejectReason, SeatOrder, SlotId, TalentSlot, Target, Team, UnitKind, Vec2,
};
use serde::de::DeserializeOwned;

use super::support::{
    HeroTestFixture, config, fresh_stack, full_mana, give_item, hand_item, match_hero, picks,
    spawn_creep,
};
use crate::game::CastCx;
use crate::game::{
    AppliedModifier, AppliedModifiers, AppliedOrigin, Command, DelayLine, Entity, HeroBodyRole,
    Inventory, InventoryRole, ModifierDuration, OrderDelay, OrderQueue, OrderTag, Queued,
    ResolvedOrder, Seat, SolarDay, SpawnModifier, SpawnSelector, Teleport, World, wire_id,
};
use crate::{Match, MatchCommand, Side};

const SEAT: SlotId = SlotId::of::<0>();

/// A match and its hero as a released server runs them: a drift is counted, and stops nothing.
fn released() -> (World, Entity) {
    let (mut world, hero) = match_hero();
    world.drifts.as_released();
    (world, hero)
}

fn unit_order(seq: u32, order: Order) -> Command {
    Command::unit(SEAT, None, order, QueueMode::Now, seq)
}

fn walk() -> Order {
    Order::Move {
        target: NavTarget::Pos(Vec2::from_ints(6000, 6000)),
    }
}

/// A purse whose protected part exceeds the whole, which no payment can be taken from.
fn break_purse(world: &mut World, gold: i32) {
    let seat = &mut world.seats[0];
    seat.gold = rules::MAX_HELD_GOLD;
    seat.adjust_gold(-rules::MAX_HELD_GOLD);
    seat.adjust_reliable_gold(gold + 1);
    seat.gold = gold;
}

// ------------------------------------------------------------------------------------------------------------ the boundary

#[test]
#[should_panic(
    expected = "drift at tick 0, seat Some(0), order Some(7): a gold debit does not fit the purse"
)]
fn a_drift_stops_a_test_build_and_names_the_order() {
    let (mut world, _) = match_hero();
    let tag = OrderTag {
        giver: SEAT,
        seq: 7,
        label: "buyback",
    };
    world.with_order_in_hand(tag, |world| {
        let paid = world.seats[0].spend_gold(i32::MAX);
        world.heed(paid);
    });
}

#[test]
fn a_released_server_counts_every_drift_and_a_drift_moves_no_fingerprint() {
    let (mut world, _) = released();
    let sound = world.hash();
    for count in 1..=200 {
        let paid = world.seats[0].spend_gold(-1);
        assert_eq!(world.heed(paid), None);
        assert_eq!(world.drifts.count(), count);
    }
    assert_eq!(world.hash(), sound);
    assert_eq!(world.heed(Ok(3)), Some(3));
    assert_eq!(world.drifts.count(), 200);
}

// ------------------------------------------------------------------------------------------------------ the delay line, queues

#[test]
fn an_order_that_outlived_its_tick_is_refused_and_those_after_it_take_effect() {
    let cfg = config();
    let (mut world, hero) = released();
    world.level.insert(hero, crate::game::Level(30));
    let mut line = DelayLine::new(&cfg, &[]).expect("no delays");
    for seq in [1, 2] {
        let learn = unit_order(seq, Order::LearnAttributeBonus);
        assert_eq!(line.give(&world, learn, None), Ok(()));
    }
    world.tick += 5;
    assert_eq!(line.give(&world, unit_order(3, walk()), None), Ok(()));

    let mut refused = Vec::new();
    let (taken, _) = line.advance(&mut world, &mut refused);

    let refused: Vec<_> = refused.iter().map(|r| (r.seq, r.reason)).collect();
    assert_eq!(refused, [1, 2].map(|seq| (seq, RejectReason::NotReady)));
    assert_eq!(taken.len(), 1);
    assert_eq!(world.drifts.count(), 2, "every one of them drifted");
    assert!(!world.order_done(hero), "the third walk is under way");
}

#[test]
#[should_panic(expected = "seat Some(0), order Some(41): an order outlived its tick")]
fn an_order_that_outlived_its_tick_is_told_by_its_seat_and_number() {
    let (mut world, _) = match_hero();
    let mut line = DelayLine::new(&config(), &[]).expect("no delays");
    assert_eq!(line.give(&world, unit_order(41, walk()), None), Ok(()));
    world.tick += 5;
    let (taken, _) = line.advance(&mut world, &mut Vec::new());
    assert!(taken.is_empty());
}

#[test]
fn a_seat_whose_every_tick_in_flight_is_full_is_refused_another_order() {
    let cfg = config();
    let (mut world, _) = match_hero();
    let delay = OrderDelay {
        base: MAX_ORDER_DELAY_TICKS,
        jitter: 0,
    };
    let mut line = DelayLine::new(&cfg, &[delay]).expect("the longest delay");
    let talent = Order::LearnAttributeBonus;
    world
        .level
        .insert(world.seats[0].unit.expect("a hero"), crate::game::Level(30));
    let mut seq = 0;
    for _ in 0..=MAX_ORDER_DELAY_TICKS {
        for _ in 0..MAX_ORDERS_PER_TICK {
            seq += 1;
            assert_eq!(line.give(&world, unit_order(seq, talent), None), Ok(()));
        }
        assert_eq!(
            line.give(&world, unit_order(0, talent), None),
            Err(RejectReason::QueueFull)
        );
        world.tick += 1;
    }
    // Nothing was released, so the line is as full as it gets, whatever tick another would be due on.
    assert_eq!(
        line.give(&world, unit_order(0, talent), None),
        Err(RejectReason::QueueFull)
    );
}

#[test]
fn a_full_queue_turns_an_order_away_and_an_empty_one_gives_none() {
    let mut queue = OrderQueue::default();
    let queued = |seq| Queued {
        order: ResolvedOrder::Move {
            target: NavTarget::None,
        },
        seq,
        giver: None,
        layout_epoch: 0,
        resumed: false,
    };
    for seq in 0..rules::MAX_QUEUED_ORDERS as u32 {
        assert!(queue.push(queued(seq)));
    }
    assert!(!queue.push(queued(99)));
    assert_eq!(queue.iter().count(), rules::MAX_QUEUED_ORDERS);
    assert_eq!(queue.pop().map(|next| next.seq), Some(0));
    assert_eq!(OrderQueue::default().pop(), None);
}

// ------------------------------------------------------------------------------------------------------------------- the seat

/// Scans when the side may, as an order does.
fn scan(world: &mut World, at: Vec2) {
    if let Ok(permit) = world.scan_permit(SEAT) {
        world.use_scan(permit, at);
    }
}

#[test]
fn a_scan_without_a_charge_or_with_every_radar_looking_changes_nothing() {
    let (mut world, _) = match_hero();
    let at = Vec2::from_ints(7000, 7000);
    scan(&mut world, at);
    assert!(world.scans.0[0].is_none(), "no charge has come yet");

    world.tick = world.schedule().horn + rules::SCAN_RECHARGE_TICKS * 8;
    for _ in 0..rules::SCAN_MAX_CHARGES {
        assert_eq!(world.check_scan(SEAT), Ok(()));
        scan(&mut world, at);
    }
    assert_eq!(world.check_scan(SEAT), Err(RejectReason::NoScanCharge));
    let spent = world.hash();
    scan(&mut world, at);
    assert_eq!(world.hash(), spent);

    // Only a cheat's refresh brings charges faster than the radars go.
    let mut held = world.scans.0[0].expect("a side that scanned");
    let radar = held.radars[0];
    held.radars = [radar; dotaoss_proto::MAX_SCAN_RADARS];
    held.ledger.charges = 1;
    world.scans.0[0] = Some(held);
    assert_eq!(world.check_scan(SEAT), Err(RejectReason::NoScanCharge));
    let looking = world.hash();
    scan(&mut world, at);
    assert_eq!(world.hash(), looking);
}

/// A blow felt at once, as those of a copy a shell sends back are, may fell a hero before the radars of the tick look, and the
/// tick buries its dead after they have.
#[test]
fn a_radar_does_not_find_a_hero_felled_earlier_in_the_tick() {
    let mut cfg = config();
    cfg.picks = picks(&[Team::Radiant, Team::Dire]);
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.tick = world.schedule().horn + rules::SCAN_RECHARGE_TICKS * 8;
    let foe = world.seats[1].unit.expect("a hero");
    let look = |world: &mut World| {
        let mut held = world.scans.0[0].expect("a side that scanned");
        let radar = held.radars[0].as_mut().expect("a radar");
        radar.next_look = 1;
        world.scans.0[0] = Some(held);
        world.tick_scans();
        world.scans.0[0]
            .and_then(|held| held.radars[0])
            .map(|radar| radar.found)
    };
    let at = world.pos(foe).expect("on the map");
    scan(&mut world, at);
    assert_eq!(look(&mut world), Some(true));
    world.health.get_mut(foe).expect("health").hp = dotaoss_proto::Fixed::ZERO;
    assert_eq!(world.pos(foe), Some(at), "not buried yet");
    assert_eq!(look(&mut world), Some(false));
}

#[test]
fn a_purse_pays_only_what_it_holds() {
    let mut seat = Seat::new(SEAT, Team::Radiant, HeroId::SHADOW_FIEND, 100, 6);
    for amount in [-1, 101, i32::MIN, i32::MAX] {
        assert!(seat.spend_gold(amount).is_err(), "{amount}");
        assert_eq!(seat.gold, 100);
    }
    assert_eq!(seat.spend_gold(100), Ok(()));
    assert_eq!(seat.gold, 0);
    seat.adjust_reliable_gold(50);
    seat.gold = 10;
    assert!(
        seat.spend_gold(5).is_err(),
        "a purse less than its reliable gold"
    );
    assert_eq!((seat.gold, seat.reliable_gold()), (10, 50));
}

#[test]
fn every_seat_of_a_match_leaves_one_entry_in_the_ledger_of_who_hurt_a_hero() {
    let mut seat = Seat::new(SEAT, Team::Radiant, HeroId::SHADOW_FIEND, 0, 6);
    for tick in 0..3 {
        for by in (0..dotaoss_proto::MAX_SEATS as u8).filter_map(SlotId::new) {
            seat.note_hurt_by(by, tick);
            seat.note_damage_by(by, tick);
            seat.note_hurt_by(by, tick + 1);
        }
    }
    assert_eq!(seat.hurt_by.len(), dotaoss_proto::MAX_SEATS);
    assert!(
        seat.hurt_by
            .iter()
            .all(|held| (held.at, held.damage_at) == (3, Some(2)))
    );
}

#[test]
fn a_buyback_the_purse_cannot_pay_leaves_the_hero_dead() {
    let (mut world, _) = released();
    world.lay_hero_down(0, 100);
    break_purse(&mut world, 50_000);
    assert_eq!(world.check_buyback(SEAT), Ok(()));
    let mut events = Vec::new();
    let permit = world.buyback_permit(SEAT).expect("it may buy back");
    let paid = world.buy_back(permit, &mut events);
    assert_eq!(world.heed(paid), None);
    assert!(world.seats[0].dead());
    assert_eq!(world.seats[0].gold, 50_000);
    assert!(events.is_empty());
    assert_eq!(world.drifts.count(), 1);
}

// ------------------------------------------------------------------------------------------------------------------- the shop

#[test]
fn a_purchase_that_cannot_be_paid_for_hands_nothing_out() {
    let (mut world, hero) = released();
    break_purse(&mut world, 50_000);
    let item = ItemId::OBSERVER_WARD;
    let left = |world: &World| {
        world
            .shop_stock
            .iter()
            .find(|held| held.team == Team::Radiant && held.item == item)
            .map(|held| held.left)
    };
    let (stock, bag) = (left(&world), world.inventory.get(hero).cloned());
    assert!(stock.is_some_and(|left| left > 0));

    world.advance_checked(&[unit_order(1, Order::Buy { item })]);

    assert_eq!(world.seats[0].gold, 50_000);
    assert_eq!(left(&world), stock);
    assert_eq!(world.inventory.get(hero).cloned(), bag);
    assert_eq!(world.drifts.count(), 1);
}

#[test]
fn a_purchase_with_a_part_that_finds_its_berth_taken_is_undone_whole() {
    let (mut world, _) = match_hero();
    world.seats[0].gold = 50_000;
    let plan = |world: &World, item| world.plan_purchase(0, item).expect("a plan");
    // The first parts land before the last finds no room.
    for item in [ItemId::MAGIC_WAND, ItemId::POWER_TREADS] {
        let mut broken = plan(&world, item);
        assert!(broken.parts.len() > 1);
        let berths = broken.berths.as_mut().expect("room for it");
        // No part of these is an upgrade to consume.
        *berths.last_mut().expect("a part") = Berth::Consumed;
        let before = world.hash();
        assert!(world.carry_out_purchase(0, &broken).is_err());
        assert_eq!(world.hash(), before, "{item:?}");

        broken.berths.as_mut().expect("room for it").pop();
        assert!(world.carry_out_purchase(0, &broken).is_err());
        assert_eq!(world.hash(), before, "{item:?}");

        let sound = plan(&world, item);
        assert_eq!(world.carry_out_purchase(0, &sound), Ok(()));
        assert_ne!(world.hash(), before, "{item:?}");
    }
}

#[test]
fn a_purchase_whose_shelf_ran_empty_is_undone_whole() {
    let (mut world, _) = match_hero();
    world.seats[0].gold = 50_000;
    let planned = world.plan_purchase(0, ItemId::OBSERVER_WARD);
    for shelf in &mut world.shop_stock {
        shelf.left = 0;
    }
    let before = world.hash();
    assert!(
        world
            .carry_out_purchase(0, &planned.expect("a plan"))
            .is_err()
    );
    assert_eq!(world.hash(), before);
}

#[test]
fn a_purchase_is_paid_for_and_taken_off_the_shelf_or_neither() {
    let (mut world, _) = match_hero();
    world.seats[0].gold = 50_000;
    let shelf = |world: &mut World, left: u8| {
        for shelf in &mut world.shop_stock {
            shelf.left = left;
        }
    };
    shelf(&mut world, 1);
    let ward = ItemId::OBSERVER_WARD;
    let before = world.hash();
    // One on the shelf for two bought, more than the purse holds, and a seat no match has.
    assert!(world.pay_for_purchase(0, 100, &[ward, ward]).is_err());
    assert!(world.pay_for_purchase(0, 50_001, &[ward]).is_err());
    assert!(world.pay_for_purchase(99, 100, &[ward]).is_err());
    assert_eq!(world.hash(), before);
    shelf(&mut world, 2);
    assert_eq!(world.pay_for_purchase(0, 100, &[ward, ward]), Ok(()));
    assert_eq!(world.seats[0].gold, 49_900);
}

#[test]
fn a_spirit_bears_shard_that_cannot_be_paid_for_is_not_given() {
    let mut fx = bear_fixture();
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear");
    for shelf in &mut fx.world.shop_stock {
        shelf.left = 1;
    }
    let buy = |world: &mut World| {
        let permit = world.check_buy_bear_shard(&world.seats[0], bear);
        let bought = world.buy_bear_shard(permit.expect("it may buy one"), &mut Vec::new());
        world.heed(bought).is_some()
    };
    break_purse(&mut fx.world, 50_000);
    let before = fx.world.hash();
    assert!(!buy(&mut fx.world));
    assert_eq!(fx.world.hash(), before);
    assert_eq!(fx.world.drifts.count(), 1);
    fx.world.seats[0].gold += 1;
    assert!(buy(&mut fx.world));
    assert!(fx.world.bear_has_shard(bear));
    assert_eq!(fx.world.drifts.count(), 1);
}

#[test]
fn a_shard_for_a_spirit_bear_no_druid_keeps_is_refused_and_never_paid_for() {
    let mut fx = bear_fixture();
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear");
    fx.world.seats[0].gold = 50_000;
    for shelf in &mut fx.world.shop_stock {
        shelf.left = 1;
    }
    let permit = fx.world.check_buy_bear_shard(&fx.world.seats[0], bear);
    let permit = permit.expect("it may buy one");
    fx.world.lone_druid.bears.clear();
    let before = fx.world.hash();
    let mut events = Vec::new();
    assert!(fx.world.buy_bear_shard(permit, &mut events).is_err());
    assert_eq!(fx.world.hash(), before);
    assert!(events.is_empty());
    let refused = fx.world.check_buy_bear_shard(&fx.world.seats[0], bear);
    assert_eq!(refused.map(drop), Err(RejectReason::ItemRestricted));
}

#[test]
fn a_part_whose_planned_berth_does_not_take_it_is_put_nowhere() {
    let (mut world, hero) = match_hero();
    let part = fresh_stack(ItemId::TANGO, 3);
    let before = world.hash();
    for berth in [
        Berth::Bag(usize::MAX),
        Berth::Stash(usize::MAX),
        Berth::Courier(usize::MAX),
        // It is no upgrade, so nothing is consumed for it.
        Berth::Consumed,
    ] {
        assert!(world.place_purchase(0, berth, part).is_err(), "{berth:?}");
        assert_eq!(world.hash(), before, "{berth:?}");
    }

    let shard = fresh_stack(dotaoss_core::SHARD_ITEM, 0);
    assert_eq!(world.place_purchase(0, Berth::Consumed, shard), Ok(()));
    assert!(world.place_purchase(0, Berth::Consumed, shard).is_err());
    assert!(world.has_shard(hero));

    world.seats[0].unit = None;
    assert!(world.place_purchase(0, Berth::Bag(0), part).is_err());
    let past = world.seats.len();
    assert!(world.place_purchase(past, Berth::Stash(0), part).is_err());
}

#[test]
fn an_empty_shelf_gives_nothing_and_an_item_without_one_is_left_alone() {
    let (mut world, _) = match_hero();
    let item = ItemId::OBSERVER_WARD;
    let mut taken = 0;
    while world.in_stock(Team::Radiant, item) {
        assert_eq!(world.take_from_stock(Team::Radiant, item), Ok(()));
        taken += 1;
        assert!(taken < 100);
    }
    let empty = world.shop_stock.clone();
    assert!(world.take_from_stock(Team::Radiant, item).is_err());
    // A side without a shop sells it without limit, as `in_stock` says.
    assert!(world.in_stock(Team::Neutral, item));
    assert_eq!(world.take_from_stock(Team::Neutral, item), Ok(()));
    assert_eq!(world.shop_stock, empty);
}

#[test]
fn a_shelf_of_an_item_sold_without_limit_never_refills() {
    let (mut world, _) = match_hero();
    let unlimited = dotaoss_core::ITEMS
        .iter()
        .position(|def| def.stock.is_none());
    world.shop_stock[0].item = ItemId(unlimited.expect("most items") as u16);
    let left = world.shop_stock[0].left;
    world.advance_shop_stock(100_000);
    assert_eq!(world.shop_stock[0].left, left);
}

#[test]
fn a_bounty_range_that_runs_backwards_pays_its_least() {
    let (mut world, _) = released();
    let backwards = GoldRange { min: 40, max: 39 };
    assert_eq!(world.roll_gold_times(backwards, 3), 40);
    assert_eq!(world.drifts.count(), 1);
    let widest = GoldRange {
        min: 0,
        max: i32::MAX,
    };
    assert!((0..=i32::MAX).contains(&world.roll_gold_times(widest, 3)));
    assert_eq!(world.drifts.count(), 1);
}

// ------------------------------------------------------------------------------------------------------------------ the items

#[test]
fn a_bag_changes_nothing_for_a_stack_its_slot_does_not_take() {
    let mut bag = Inventory::empty(2);
    assert!(bag.put_in(0, fresh_stack(ItemId::TANGO, 3)));
    let held = bag.clone();
    // No such slot, another item in the way, and more charges than the stack has room for.
    assert!(!bag.put_in(2, fresh_stack(ItemId::TANGO, 1)));
    assert!(!bag.put_in(
        rules::TOWN_PORTAL_SLOT,
        fresh_stack(ItemId::TOWN_PORTAL_SCROLL, 1)
    ));
    assert!(!bag.put_in(0, fresh_stack(ItemId::CLARITY, 1)));
    assert!(!bag.put_in(0, fresh_stack(ItemId::TANGO, u8::MAX)));
    assert_eq!(bag, held);
}

#[test]
fn a_ward_dispenser_plants_only_what_it_holds() {
    let mut tango = fresh_stack(ItemId::TANGO, 3);
    assert!(tango.spend_ward().is_err());
    tango.switch_ward();
    assert_eq!(tango, fresh_stack(ItemId::TANGO, 3));

    let mut observers = fresh_stack(ItemId::WARD_DISPENSER, 1);
    observers.sentry_active = true;
    let held = observers;
    assert!(observers.spend_ward().is_err());
    assert_eq!(observers.part_one(None), None);
    assert_eq!(observers, held);

    let (mut world, hero) = match_hero();
    hand_item(&mut world, hero, ItemId::WARD_DISPENSER, 1);
    let place = &mut world.inventory.get_mut(hero).expect("a bag").slots[0];
    place.as_mut().expect("a dispenser").sentry_active = true;
    let at = world.pos(hero).expect("on the map");
    assert!(!world.dispense_ward(hero, 0, Target::Pos(at)));
    assert!(world.kind.iter().all(|(_, kind)| *kind != UnitKind::Ward));
}

#[test]
fn a_ward_is_planted_only_out_of_a_ward_dispenser() {
    let (mut world, hero) = released();
    hand_item(&mut world, hero, ItemId::TANGO, 3);
    let here = Target::Pos(world.pos(hero).expect("on the map"));
    let before = world.hash();
    assert!(!world.dispense_ward(hero, 0, here));
    assert_eq!(world.hash(), before);
    assert_eq!(world.drifts.count(), 1);
}

#[test]
fn a_ward_whose_holder_lost_its_dispenser_is_not_planted() {
    let mut fx = HeroTestFixture::new(HeroId::MEEPO, 6000);
    fx.world.drifts.as_released();
    // A clone uses what its main body holds, and shows a copy of it.
    let clone = fx
        .world
        .spawn_hero(Team::Radiant, fx.mid, SEAT, HeroId::MEEPO);
    let role = HeroBodyRole::MeepoClone {
        main: fx.hero,
        clone_index: 0,
    };
    assert!(fx.world.set_hero_body_role(clone, role));
    let copies = InventoryRole::CloneMirroredCDs;
    fx.world.inventory_role.insert(clone, copies);
    hand_item(&mut fx.world, clone, ItemId::WARD_DISPENSER, 1);
    let here = Target::Pos(fx.mid);
    let before = fx.world.hash();
    assert!(!fx.world.dispense_ward(clone, 0, here));
    assert_eq!(fx.world.hash(), before);
    assert_eq!(fx.world.drifts.count(), 1);
}

#[test]
fn a_ward_that_finds_no_ground_stays_in_its_dispenser() {
    let (mut world, hero) = match_hero();
    hand_item(&mut world, hero, ItemId::WARD_DISPENSER, 2);
    let before = world.hash();
    assert!(!world.dispense_ward(hero, 0, Target::Pos(Vec2::from_ints(16_000, 16_000))));
    assert_eq!(world.hash(), before);
}

#[test]
fn a_stack_handed_over_is_in_one_bag_whatever_drifts() {
    let mut fx = HeroTestFixture::new(HeroId::AXE, 6000);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (100, 0));
    let tango = fresh_stack(ItemId::TANGO, 3);
    // Out of an empty slot, or one no bag has, nothing arrives.
    let before = fx.world.hash();
    for slot in [0, usize::MAX] {
        let passed = fx.world.pass_stack((fx.hero, slot), ally, tango);
        assert!(passed.is_err());
        assert_eq!(fx.world.hash(), before);
    }
    // A full bag refuses it, and the giver has it as it was.
    hand_item(&mut fx.world, fx.hero, ItemId::TANGO, 3);
    let bag = fx.world.inventory.get_mut(ally).expect("a bag");
    bag.slots.fill(Some(fresh_stack(ItemId::CLARITY, 1)));
    let before = fx.world.hash();
    let passed = fx.world.pass_stack((fx.hero, 0), ally, tango);
    assert!(passed.is_err());
    assert_eq!(fx.world.hash(), before);

    let bag = fx.world.inventory.get_mut(ally).expect("a bag");
    bag.slots[0] = None;
    assert_eq!(fx.world.pass_stack((fx.hero, 0), ally, tango), Ok(()));
    assert_eq!(fx.world.held_in_bag(fx.hero, 0), None);
    assert_eq!(fx.world.held_in_bag(ally, 0), Some(tango));
}

#[test]
fn only_a_scroll_goes_to_the_town_portal_slot() {
    let (mut world, hero) = released();
    hand_item(&mut world, hero, ItemId::TANGO, 3);
    let before = world.hash();
    assert!(!world.stow_scroll(hero, 0, 0));
    assert_eq!(world.hash(), before);
    assert_eq!(world.drifts.count(), 1);
    // Nothing in the slot is no drift.
    assert!(!world.stow_scroll(hero, 0, 1));
    assert_eq!(world.drifts.count(), 1);
}

#[test]
fn an_ejection_of_an_empty_stash_slot_lays_nothing_down() {
    let (world, _) = match_hero();
    for at in 0..=usize::from(u8::MAX) {
        assert!(world.stashed_item_for_ejection(SEAT, at).is_err());
    }
    assert_eq!(world.loot.iter().count(), 0);
}

#[test]
fn an_item_used_from_a_slot_no_bag_has_does_nothing() {
    let (mut world, hero) = match_hero();
    let mut events = Vec::new();
    for slot in [17, 255, 256, usize::MAX] {
        assert!(!world.use_item(hero, slot, Target::None, &mut events));
        assert!(!world.put_item(hero, slot, dotaoss_proto::PutTarget::None));
        assert!(!world.move_item(SEAT, hero, slot, 0));
        assert!(!world.move_item(SEAT, hero, 0, slot));
        assert!(!world.sell_item(SEAT, hero, slot));
    }
}

#[test]
fn a_teleport_that_lands_as_it_starts_is_still_told() {
    let (mut world, hero) = match_hero();
    let landing = world.pos(hero).expect("on the map");
    world.seats[0].teleport = Some(Teleport {
        building: hero,
        landing,
        started: 0,
        lands: 0,
        live: true,
        sight_until: 0,
        sight_radius: 0,
    });
    let told = world.teleport_views(None);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].ticks_total, dotaoss_proto::Ticks::new(1));
}

// -------------------------------------------------------------------------------------------------------- abilities and cheats

#[test]
fn a_slot_past_the_ability_book_learns_nothing() {
    let (mut world, hero) = match_hero();
    let book = world.abilities.get_mut(hero).expect("a book");
    let past = book.slots.len();
    assert_eq!(book.raise_slot(past), None);
    let before = world.hash();
    assert!(!world.learn(hero, past));
    assert!(world.edda_permit(hero, past).is_err());
    assert_eq!(world.hash(), before);
}

/// A Lone Druid of level 25 and the Spirit Bear he called, on a released server.
fn bear_fixture() -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, 6000);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 1, 0]);
    full_mana(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, crate::game::BookSlot::new(3), Target::None)
    );
    fx.step(20);
    fx.world.drifts.as_released();
    fx
}

#[test]
fn a_spirit_bear_that_has_no_body_leaves_its_bag_with_the_druid() {
    let mut fx = bear_fixture();
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear");
    let gone = spawn_creep(&mut fx.world, Team::Radiant, fx.mid);
    fx.world.despawn(gone);
    let mut bag = Inventory::empty(crate::game::BAG_SLOTS);
    bag.slots[2] = Some(fresh_stack(ItemId::TANGO, 3));
    fx.world.lone_druid.bears[0].bag = Some(bag.clone());
    let before = fx.world.hash();
    assert!(fx.world.equip_bear(fx.hero, gone).is_err());
    assert_eq!(fx.world.hash(), before);

    assert_eq!(fx.world.equip_bear(fx.hero, bear), Ok(()));
    assert_eq!(fx.world.lone_druid.bears[0].bag, None);
    assert_eq!(fx.world.held_in_bag(bear, 2), bag.slots[2]);
}

#[test]
fn a_unit_full_of_applied_modifiers_takes_no_other() {
    let full = |origin| {
        let mut applied = AppliedModifiers::default();
        let entry = AppliedModifier {
            spec: ModifierSpec::NOMINAL,
            ticks_left: None,
            origin,
        };
        while applied.try_push(entry) {}
        applied
    };
    let (mut world, hero) = released();
    world.cheats = true;
    let spec = ModifierSpec::NOMINAL;
    // A cheat takes the place of cheats alone, and a match's setup that of its setup alone.
    world.applied.insert(hero, full(AppliedOrigin::Setup));
    let before = world.hash();
    let cheat = Cheat::ApplyModifier {
        target: Target::None,
        spec: spec.try_into().expect("a sound spec"),
        ticks: ModifierTicks::new(30).expect("a sound span"),
    };
    world.cheat(SEAT, Some(hero), cheat, &mut Vec::new());
    assert_eq!(world.hash(), before);
    assert_eq!(world.drifts.count(), 1);

    world.spawn_modifiers = vec![SpawnModifier {
        select: SpawnSelector {
            team: None,
            targets: Vec::new(),
        },
        spec,
        duration: ModifierDuration::MatchLong,
    }];
    world.applied.insert(hero, full(AppliedOrigin::Cheat));
    let before = world.hash();
    world.apply_spawn_modifiers(hero);
    assert_eq!(world.hash(), before);
    assert_eq!(world.drifts.count(), 2);
}

#[test]
fn a_spirit_bear_that_lost_its_tree_learns_no_talent() {
    let mut fx = bear_fixture();
    let bear = fx.world.spirit_bear_of(fx.hero).expect("a bear");
    let talent = TalentSlot::new(0).expect("a talent");
    assert!(fx.world.can_learn_talent(bear, talent));
    fx.world
        .abilities
        .get_mut(bear)
        .expect("a book")
        .talent_keys = None;
    let learned = fx.world.bear_talents(bear);
    assert!(!fx.world.learn_talent(bear, talent));
    assert_eq!(fx.world.bear_talents(bear), learned);
    assert_eq!(fx.world.drifts.count(), 1);
}

#[test]
fn a_reflected_cast_nested_too_deep_is_given_up() {
    let struck = |nested: usize| {
        let mut fx = HeroTestFixture::new(HeroId::ZEUS, 400);
        fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
        full_mana(&mut fx.world, fx.hero);
        full_mana(&mut fx.world, fx.foe);
        fx.world.drifts.as_released();
        let foe = Target::Unit(wire_id(fx.foe));
        give_item(&mut fx.world, fx.foe, SlotId::of::<1>(), ItemId::LOTUS_ORB);
        fx.use_item(1, 0, foe);
        fx.step(1);
        assert!(fx.world.has_echo_shell(fx.foe));
        // Casts under way inside one another, as only a chain of copies that never ends would have them.
        fx.world.cast_tracking.executing = vec![u32::MAX; nested];
        let before = fx.hp(fx.hero);
        let slot = fx.projected_slot(AbilityId::LIGHTNING_BOLT);
        fx.order(0, Order::Cast { slot, target: foe });
        fx.step(45);
        fx.world.cast_tracking.executing.clear();
        (fx.hp(fx.hero) < before, fx.world.drifts.count())
    };
    assert_eq!(struck(0), (true, 0), "the shell sends a copy back");
    assert_eq!(struck(8), (false, 1));
}

#[test]
fn a_hero_no_seat_is_free_for_is_not_created_and_a_players_seat_is_not_removed() {
    let mut cfg = config();
    cfg.picks = picks(&[Team::Radiant; dotaoss_proto::MAX_SEATS]);
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.drifts.as_released();
    let before = world.hash();
    world.create_hero(HeroId::SVEN, Team::Dire, Vec2::from_ints(7000, 7000));
    assert_eq!(world.drifts.count(), 1);
    world.remove_created_seat(3);
    world.remove_created_seat(usize::MAX);
    assert_eq!(world.drifts.count(), 3);
    assert_eq!(world.hash(), before);
}

#[test]
fn a_daylight_past_the_last_there_is_room_for_takes_the_place_of_the_first() {
    let mut fx = HeroTestFixture::new(HeroId::DAWNBREAKER, 6000);
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 1]);
    let others: Vec<Entity> = (0..dotaoss_proto::limits::MAX_SEATS)
        .map(|_| spawn_creep(&mut fx.world, Team::Radiant, Vec2::ZERO))
        .collect();
    let day = |&owner| SolarDay { owner, until: 9000 };
    fx.world.dawnbreaker.solar_days = others.iter().map(day).collect();
    let here = Target::Pos(fx.pos(fx.hero));
    assert!(
        fx.world
            .solar_guardian_start(CastCx::at_level(
                fx.hero,
                AbilityId::SOLAR_GUARDIAN,
                0,
                here
            ))
            .is_some()
    );
    let days = &fx.world.dawnbreaker.solar_days;
    let owners: Vec<Entity> = days.iter().map(|day| day.owner).collect();
    assert_eq!(owners[..others.len() - 1], others[1..]);
    assert_eq!(owners.last(), Some(&fx.hero));
}

#[test]
fn an_ability_draft_whose_pool_does_not_go_round_is_not_begun() {
    use crate::game::ability_draft::{
        initial_completion_with_reduced, test_draft_pool_with_reduced, test_empty_seat,
    };
    let deck = [HeroId::MORPHLING, HeroId::LION, HeroId::AXE];
    let reduced_of = dotaoss_core::reduced_draft_pool;
    let (heroes, abilities) = test_draft_pool_with_reduced(&deck, 2, 0, reduced_of);
    let seats = [
        test_empty_seat(SlotId::of::<0>(), Team::Radiant),
        test_empty_seat(SlotId::of::<1>(), Team::Dire),
    ];
    let complete = |heroes: &[_], abilities: &[_]| {
        initial_completion_with_reduced(&seats, heroes, abilities, reduced_of)
            .map(|kits| kits.len())
    };
    assert_eq!(complete(&heroes, &abilities), Some(2));
    assert_eq!(complete(&heroes, &abilities[..abilities.len() - 1]), None);
    assert_eq!(complete(&heroes, &[]), None);
    assert_eq!(complete(&heroes[..1], &abilities), None);
}

#[test]
fn a_neutral_no_registry_knows_is_not_spawned() {
    let (mut world, _) = match_hero();
    world.cheats = true;
    let standing = world.entities.iter().count();
    let unit = dotaoss_proto::DemoUnit::Neutral {
        id: NeutralId(u16::MAX),
    };
    let at = Vec2::from_ints(7000, 7000);
    let mut events = Vec::new();
    world.cheat(SEAT, None, Cheat::DemoSpawnUnit { unit }, &mut events);
    let team = Team::Dire;
    world.cheat(SEAT, None, Cheat::SpawnUnit { unit, team, at }, &mut events);
    assert_eq!(world.entities.iter().count(), standing);
}

// ------------------------------------------------------------------------------------------------- orders no player would give

/// SplitMix64: the same draws from a seed on every machine.
struct Draws(u64);

impl Draws {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }
}

fn payload_of(value: &impl serde::Serialize) -> Vec<u8> {
    let mut frame = Vec::new();
    dotaoss_proto::encode_frame(value, &mut frame).expect("it encodes");
    // The length ahead of the payload ends at its first byte without a continuation bit.
    let length = frame.iter().position(|byte| byte & 0x80 == 0);
    frame.split_off(length.expect("a length") + 1)
}

/// What a peer's bytes may say: one of the `variants` of `T`, its fields of small numbers, of what the seat sees and where
/// that stands, and of any number at all. Nothing when the bytes make no `T`.
fn guess<T: DeserializeOwned>(
    draws: &mut Draws,
    variants: usize,
    seen: &[(EntityId, Vec2)],
) -> Option<T> {
    let mut bytes = vec![draws.below(variants) as u8];
    for _ in 0..7 {
        let (id, at) = seen[draws.below(seen.len())];
        match draws.below(9) {
            0..=2 => bytes.push(draws.below(4) as u8),
            3 => bytes.push(draws.below(20) as u8),
            4 => bytes.extend(payload_of(&(draws.below(400) as u16))),
            5 => {
                bytes.push(2);
                bytes.extend(payload_of(&id));
            }
            6 => {
                bytes.push(1);
                bytes.extend(payload_of(&at));
            }
            7 => bytes.extend(payload_of(&at)),
            _ => {
                let any = draws.next() as u32 >> draws.below(32);
                bytes.extend(payload_of(&any));
            }
        }
    }
    (1..=bytes.len()).find_map(|length| dotaoss_proto::decode_payload(&bytes[..length]).ok())
}

/// What each side is told stands on the map, by the names it knows it by.
fn seen_by_sides(game: &mut Match) -> [Vec<(EntityId, Vec2)>; 2] {
    [Side::Radiant, Side::Dire].map(|side| {
        let view = &game.side(side).view;
        let units = view.units.iter().map(|unit| (unit.id, unit.pos));
        let loot = view.loot.iter().map(|item| (item.id, item.pos));
        let runes = view.runes.iter().map(|rune| (rune.id, rune.pos));
        units.chain(loot).chain(runes).collect()
    })
}

/// Four heroes of any kind, with cheats and neutral items on, given orders and cheats made up of bytes for `ticks` ticks.
/// Answers how many were admitted.
fn storm(seed: u64, ticks: u32) -> usize {
    const ORDERS: usize = 21;
    const SEAT_ORDERS: usize = 4;
    const CHEATS: usize = 55;
    let mut draws = Draws(seed);
    let mut cfg = config();
    cfg.cheats = true;
    cfg.neutral_items = true;
    cfg.picks = picks(&[Team::Radiant, Team::Dire, Team::Radiant, Team::Dire]);
    for pick in &mut cfg.picks {
        pick.hero = dotaoss_core::HEROES[draws.below(dotaoss_core::HEROES.len())].id;
    }
    let delay = OrderDelay {
        base: draws.below(3) as u32,
        jitter: draws.below(3) as u32,
    };
    let mut game =
        Match::from_config_with(&crate::KITS, &cfg, &[delay], crate::chat::SeatChat::Off)
            .expect("a match");
    let mut seq = 0;
    let mut admitted = 0;
    let gold = dotaoss_proto::CheatGold::new(90_000).expect("within a purse");
    for cheat in [
        Cheat::Levels { count: 29 },
        Cheat::MaxAbilities,
        Cheat::Gold { amount: gold },
        Cheat::Teleport {
            at: Vec2::from_ints(9000, 9000),
        },
    ] {
        for pick in &cfg.picks {
            seq += 1;
            let command = MatchCommand::Cheat { unit: None, cheat };
            assert_eq!(game.submit(pick.slot, seq, None, command), Ok(()));
        }
    }
    for _ in 0..ticks {
        let seen = seen_by_sides(&mut game);
        for _ in 0..draws.below(8) {
            let pick = cfg.picks[draws.below(cfg.picks.len())];
            let seen = &seen[usize::from(pick.team == Team::Dire)];
            let unit = (draws.below(4) == 0).then(|| seen[draws.below(seen.len())].0);
            let command = match draws.below(12) {
                0 => guess::<SeatOrder>(&mut draws, SEAT_ORDERS, seen).map(MatchCommand::Seat),
                1..=3 => guess::<Cheat>(&mut draws, CHEATS, seen)
                    .map(|cheat| MatchCommand::Cheat { unit, cheat }),
                drawn => guess::<Order>(&mut draws, ORDERS, seen).map(|order| MatchCommand::Unit {
                    unit,
                    order,
                    queue: match drawn {
                        4 | 5 => QueueMode::Append,
                        6 => QueueMode::ReplaceQueued,
                        _ => QueueMode::Now,
                    },
                }),
            };
            if let Some(command) = command {
                seq += 1;
                admitted += usize::from(game.submit(pick.slot, seq, None, command).is_ok());
            }
        }
        if game.step().outcome.is_some() {
            break;
        }
    }
    assert_eq!(game.drifts(), 0);
    admitted
}

#[test]
fn no_order_a_peer_can_send_drifts() {
    let admitted: usize = (0..24).map(|seed| storm(seed, 240)).sum();
    assert!(admitted > 4_000, "only {admitted} orders were admitted");
}
