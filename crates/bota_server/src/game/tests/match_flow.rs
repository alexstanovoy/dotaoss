//! How a match ends, kills, experience, gold and respawns.

use bota_core::{MAPS, rules};

use crate::game::{World, wire_id};
use bota_proto::{HeroId, MapId, Order, SlotId, Target, Team, Vec2};

use super::support::*;

#[test]
fn every_map_sits_at_the_place_its_id_names() {
    // The per-map clearance base field is indexed by the id, not by the
    // position.
    for (at, map) in MAPS.iter().enumerate() {
        assert_eq!(
            usize::from(map.id.0),
            at,
            "map {} is out of place",
            map.id.0
        );
        assert_eq!(map.index(), at);
    }
}

#[test]
fn both_teams_start_on_clear_ground_on_each_map() {
    for id in [0u16, 1] {
        let mut setup = super::support::config_on(MapId(id));
        setup.picks = fiend_against_fiend();
        let (game, _) = crate::local::LocalMatch::new(&setup, &[]).expect("a match");
        let world = game.world();
        for seat in &world.seats {
            let at = world
                .pos(seat.unit.expect("a starting hero"))
                .expect("standing");
            assert!(
                world.clearance.walkable(at),
                "map {id}, {:?}, {at:?}",
                seat.team
            );
        }
    }
}

#[test]
fn changing_the_reliable_share_of_the_same_wallet_changes_the_world_hash() {
    use crate::game::GoldPool;

    let wallet = |pool| {
        let mut world = World::new();
        seated_hero(
            &mut world,
            Vec2::from_ints(5000, 5000),
            HeroId::SHADOW_FIEND,
        );
        world.seats[0].earn_gold(10, pool);
        world
    };
    let protected = wallet(GoldPool::Reliable);
    let vulnerable = wallet(GoldPool::Unreliable);
    assert_eq!(protected.seats[0].gold, vulnerable.seats[0].gold);
    assert_eq!(protected.seats[0].net_worth, vulnerable.seats[0].net_worth);
    assert_ne!(protected.hash(), vulnerable.hash());
}

#[test]
fn a_negative_gold_credit_leaves_the_wallet_and_net_worth_intact() {
    let mut world = World::new();
    seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        HeroId::SHADOW_FIEND,
    );
    let before = world.hash();
    assert_eq!(
        world.seats[0].earn_gold(-1, crate::game::GoldPool::Reliable),
        0
    );
    assert_eq!(world.hash(), before);
}

/// The installed gold cap covers both pools and credits leave it intact.
#[test]
fn the_two_gold_pools_share_the_installed_purse_cap() {
    let mut world = World::new();
    seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        HeroId::SHADOW_FIEND,
    );
    let seat = &mut world.seats[0];
    seat.gold = 99_990;
    assert_eq!(seat.earn_gold(50, crate::game::GoldPool::Reliable), 9);
    assert_eq!(seat.gold, 99_999);
    assert_eq!(seat.unreliable_gold(), 99_990);
    seat.adjust_gold(5);
    assert_eq!(seat.gold, 99_999);
}

/// Recorded negative non-purchase gold never takes from the reliable balance.
#[test]
fn a_negative_nonspend_gold_adjustment_stops_at_the_unreliable_balance() {
    let mut world = World::new();
    seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        HeroId::SHADOW_FIEND,
    );
    let seat = &mut world.seats[0];
    seat.gold = 10;
    seat.earn_gold(20, crate::game::GoldPool::Reliable);
    seat.adjust_gold(-50);
    assert_eq!(seat.unreliable_gold(), 0);
    assert_eq!(seat.gold, 20);
}

#[test]
fn team_slot_ranks_cover_every_occupancy_mask_independent_of_pick_order() {
    let mut world = World::on_map(bota_core::map_of(MapId(0)));
    for occupancy in 0..3u32.pow(10) {
        world.seats.clear();
        let layout = |slot| (occupancy / 3u32.pow(u32::from(slot))) % 3;
        for slot in (0..10u8).rev() {
            let team = match layout(slot) {
                1 => Team::Radiant,
                2 => Team::Dire,
                _ => continue,
            };
            world.seats.push(crate::game::Seat::new(
                SlotId(slot),
                team,
                HeroId::SHADOW_FIEND,
                0,
                rules::STASH_SLOTS,
            ));
        }
        let mut next = [0, 0];
        for index in (0..world.seats.len()).rev() {
            let side = usize::from(world.seats[index].team == Team::Dire);
            assert_eq!(
                world.seat_team_slot(index),
                next[side],
                "seat layout {occupancy}"
            );
            next[side] += 1;
        }
    }
}

#[test]
fn abandoning_a_seat_stops_income_and_shares_control_with_allies() {
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    let hero = wire_id(seat_hero(&mut world, 0, Team::Radiant, at));
    seat_hero(&mut world, 1, Team::Radiant, at);
    seat_hero(&mut world, 2, Team::Dire, at);
    world.settle();
    let order = Order::Move {
        target: Target::Pos(at),
    };
    assert_eq!(world.acting_seat(SlotId(1), Some(hero), &order), SlotId(1));

    world.abandon_seat(SlotId(0));
    let hash = world.hash();
    world.abandon_seat(SlotId(0));
    assert_eq!(world.hash(), hash);
    assert_eq!(world.acting_seat(SlotId(1), Some(hero), &order), SlotId(0));
    assert_eq!(world.acting_seat(SlotId(2), Some(hero), &order), SlotId(2));
    assert_eq!(world.validate_order(SlotId(1), Some(hero), &order), Ok(()));

    // ECON-06 & ECON-16: abandoned seat's gold and passive income redistribute to active allies
    // every 1.0s, and the abandoned seat stops receiving passive XP.
    let horn = world.schedule().horn;
    world.seats[0].gold = 100;
    for t in 1..=rules::TICKS_PER_SECOND {
        world.tick = horn + t;
        world.passive_gold();
    }
    assert_eq!(world.seats[0].gold, 0);
    assert!(world.seats[1].gold >= 102);

    let xp0_before = world.seats[0].xp;
    let xp1_before = world.seats[1].xp;
    world.tick = horn + rules::PASSIVE_XP_FIRST;
    let mut events = Vec::new();
    world.passive_experience(&mut events);
    assert_eq!(
        world.seats[0].xp, xp0_before,
        "abandoned seat gains no passive XP"
    );
    assert_eq!(world.seats[1].xp, xp1_before + 1);
}
