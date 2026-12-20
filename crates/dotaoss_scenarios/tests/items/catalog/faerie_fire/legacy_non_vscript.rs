//! Non-VScript shop economy, non-stackable slot, and player-order mid-channel tests for
//! `item_faerie_fire`.

use dotaoss_proto::{HeroId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn faerie_fire_costs_65_does_not_stack_and_sellback_rules() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(500);
    s.advance(100.ms());

    // Buying 2 Faerie Fires costs 2 * 65 = 130g and occupies 2 distinct active slots (non-stackable).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_faerie_fire").buy("item_faerie_fire");
    assert_eq!(s.player(hero).gold(), g0 - 130);
    let slots = s
        .view(hero)
        .items
        .iter()
        .flatten()
        .filter(|it| it.id == dotaoss_testkit::item("item_faerie_fire"))
        .count();
    assert_eq!(slots, 2);

    // 100% refund (+65g) within 10s grace; 50% refund (+32g) after 10s grace.
    s.advance(4.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_faerie_fire");
    assert_eq!(s.player(hero).gold(), g1 + 65);

    s.advance(7.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_faerie_fire");
    assert_eq!(s.player(hero).gold(), g2 + 32);
}

/// A player's Faerie Fire order (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL` in 7029
/// `items.txt`) interrupts a TP Scroll channel and consumes Faerie Fire at once.
///
/// Not oracle-verifiable: on live 7029 a VScript `ExecuteOrderFromTable` order to a channeling
/// hero waits for the channel to end, even a plain `MOVE_TO_POSITION` with or without `PlayerID`,
/// so the oracle cannot issue a player's channel-breaking order.
#[test]
fn faerie_fire_player_order_mid_tp_scroll_interrupts_the_channel() {
    let (mut s, [lina, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::LINA)
                .at(ARENA_WEST)
                .item("item_faerie_fire")
                .item("item_tpscroll"),
            Seat::dire(HeroId::EARTHSHAKER).east(800),
        ])
        .passive()
        .build();
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lina).refresh().set_vitals(Some(250), None);
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());

    s.hero(lina).use_item("item_faerie_fire");
    s.advance(200.ms());
    assert!(!s.view(lina).has_item("item_faerie_fire"));

    s.advance(3.0.s());
    assert!(
        s.view(lina)
            .pos
            .within(ARENA_WEST, dotaoss_proto::Fixed::from_int(50)),
        "an interrupted TP Scroll leaves Lina at the arena"
    );
}
