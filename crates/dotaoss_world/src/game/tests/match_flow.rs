//! How a match ends, kills, experience, gold and respawns.

use dotaoss_core::{MAPS, rules};

use crate::Match;
use crate::game::{MatchConfigError, PickError, World, wire_id};
use dotaoss_proto::{HeroId, MapId, Order, SlotId, Team, Vec2};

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
        let (game, _) =
            crate::local::LocalMatch::new_with(&crate::KITS, &setup, &[]).expect("a match");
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
        let mut world = World::new(&crate::KITS);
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
    let mut world = World::new(&crate::KITS);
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
    let mut world = World::new(&crate::KITS);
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
    let mut world = World::new(&crate::KITS);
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
    let mut world = World::on_map(&crate::KITS, dotaoss_core::map_of(MapId(0)));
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
                SlotId::new(slot).expect("slot fits"),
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
    let mut world = World::new(&crate::KITS);
    let at = Vec2::from_ints(5000, 5000);
    let hero = wire_id(seat_hero(&mut world, 0, Team::Radiant, at));
    seat_hero(&mut world, 1, Team::Radiant, at);
    seat_hero(&mut world, 2, Team::Dire, at);
    world.settle();
    let order = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(at),
    };
    let world_order = crate::game::WorldOrder::from_hud(order);
    assert_eq!(
        world.acting_seat(SlotId::of::<1>(), Some(hero), &world_order),
        SlotId::of::<1>()
    );

    world.abandon_seat(SlotId::of::<0>());
    let hash = world.hash();
    world.abandon_seat(SlotId::of::<0>());
    assert_eq!(world.hash(), hash);
    assert_eq!(
        world.acting_seat(SlotId::of::<1>(), Some(hero), &world_order),
        SlotId::of::<0>()
    );
    assert_eq!(
        world.acting_seat(SlotId::of::<2>(), Some(hero), &world_order),
        SlotId::of::<2>()
    );
    assert_eq!(
        world.validate_order(SlotId::of::<1>(), Some(hero), &order),
        Ok(())
    );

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

/// Internal configuration-validation unit tests for `MatchConfig::economy_events`.
/// Behavioral economy-event delivery and determinism tests live in `dotaoss_scenarios::contracts_economy`.
mod economy_events {
    use dotaoss_proto::{ItemId, SlotId};

    use crate::game::{
        EconomyEvent, EconomyEventError, MAX_ECONOMY_EVENT_GOLD, MAX_ECONOMY_EVENT_ITEMS,
        MAX_ECONOMY_EVENTS, MatchConfig, MatchConfigError, OrderDelay,
    };
    use crate::local::{LocalError, LocalMatch};

    use super::super::local::mid_config;

    fn gift(slot: u8, tick: u32, gold: i32, items: Vec<ItemId>) -> EconomyEvent {
        EconomyEvent {
            slot: SlotId::new(slot).expect("slot fits"),
            tick,
            gold,
            items,
        }
    }

    fn with_events(events: Vec<EconomyEvent>) -> MatchConfig {
        MatchConfig {
            economy_events: events,
            ..mid_config()
        }
    }

    #[test]
    fn a_setup_with_an_economic_event_out_of_bounds_is_refused() {
        let refused = |events: Vec<EconomyEvent>| match LocalMatch::new_with(
            &crate::KITS,
            &with_events(events),
            &[OrderDelay::NONE],
        ) {
            Err(LocalError::Config { message }) => message,
            Ok(_) => panic!("refused"),
            Err(other) => panic!("refused as a setup: {other}"),
        };
        let check = |events: Vec<EconomyEvent>, expected: MatchConfigError| {
            assert_eq!(with_events(events.clone()).validate(), Err(expected));
            assert!(!refused(events).is_empty());
        };
        let error = |error| MatchConfigError::EconomyEvent { at: 0, error };
        check(
            vec![gift(7, 0, 0, Vec::new())],
            error(EconomyEventError::UnknownSeat),
        );
        check(
            vec![gift(0, 0, MAX_ECONOMY_EVENT_GOLD + 1, Vec::new())],
            error(EconomyEventError::TooMuchGold),
        );
        check(
            vec![gift(0, 0, -MAX_ECONOMY_EVENT_GOLD - 1, Vec::new())],
            error(EconomyEventError::TooMuchGold),
        );
        check(
            vec![gift(0, u32::MAX, 0, Vec::new())],
            error(EconomyEventError::TooLate),
        );
        check(
            vec![gift(
                0,
                0,
                0,
                vec![ItemId::MANGO; MAX_ECONOMY_EVENT_ITEMS + 1],
            )],
            error(EconomyEventError::TooManyItems),
        );
        let unsold = ItemId(u16::MAX);
        check(
            vec![gift(0, 0, 0, vec![unsold])],
            error(EconomyEventError::NotSold { item: unsold }),
        );
        check(
            vec![gift(0, 0, 0, Vec::new()); MAX_ECONOMY_EVENTS + 1],
            MatchConfigError::TooManyEconomyEvents {
                count: MAX_ECONOMY_EVENTS + 1,
            },
        );
        assert_eq!(
            with_events(vec![gift(0, 0, 0, Vec::new()); MAX_ECONOMY_EVENTS]).validate(),
            Ok(())
        );
    }
}

#[test]
fn a_match_is_not_set_up_with_a_seat_nobody_can_have() {
    let teams = [Team::Radiant, Team::Dire, Team::Radiant];
    let refused = |change: fn(&mut Vec<dotaoss_proto::Pick>)| {
        let mut cfg = config();
        cfg.picks = picks(&teams);
        change(&mut cfg.picks);
        let error = cfg.validate().expect_err("refused");
        let told = World::try_for_match(&crate::KITS, &cfg, cfg.rng()).map(drop);
        assert_eq!(told, Err(error), "no world is made of it");
        let game = Match::from_config_with(&crate::KITS, &cfg, &[], crate::chat::SeatChat::Off);
        assert!(game.is_err(), "nor a match");
        (error, error.to_string())
    };
    let pick = |at, error| MatchConfigError::Pick { at, error };
    let slot = SlotId::of::<0>();
    assert_eq!(
        refused(|picks| picks[2].slot = SlotId::of::<0>()),
        (
            pick(2, PickError::SlotTaken { slot }),
            "pick 2 is refused: slot 0 is picked for twice".to_owned()
        )
    );
    let slot = SlotId::UNOWNED;
    assert_eq!(
        refused(|picks| picks[1].slot = SlotId::UNOWNED),
        (
            pick(1, PickError::NoSuchSlot { slot }),
            "pick 1 is refused: slot 255 is past the 10 seats".to_owned()
        )
    );
    for team in [Team::Neutral, Team::Demo] {
        let mut cfg = config();
        cfg.picks = picks(&teams);
        cfg.picks[0].team = team;
        let error = pick(0, PickError::NoSuchSide { team });
        assert_eq!(cfg.validate(), Err(error));
        assert_eq!(
            error.to_string(),
            format!("pick 0 is refused: {team:?} has no seats")
        );
    }
    let mut cfg = config();
    cfg.picks = picks(&[Team::Radiant; dotaoss_proto::MAX_SEATS]);
    assert_eq!(cfg.validate(), Ok(()), "every seat there is may be taken");
}
