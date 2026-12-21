//! Non-VScript shop cost (460 g), lock-combine, disassemble charge transfer back to Magic Stick,
//! borrowed-item mute, sellback, and player-order mid-channel tests for Magic Wand
//! (`item_magic_wand`) + `item_recipe_magic_wand`.

use dotaoss_proto::{AbilityId as Ab, HeroId, Order, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, offset};

#[test]
fn magic_wand_shop_cost_460_disassemble_preserves_charges_and_sellback() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::EARTHSHAKER),
            Seat::dire(HeroId::LINA).level(1).learn(Ab::DRAGON_SLAVE, 1),
        ])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(1000);
    s.hero(foe).at(offset(fountain, 400, 0)).invulnerable(true);
    s.advance(100.ms());

    // Magic Stick (200) + 2x Iron Branch (55 + 55) + Recipe Magic Wand (150) = 460g!
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_magic_stick");
    s.hero(hero).set_combine_lock("item_magic_stick", true);
    s.hero(hero)
        .buy("item_branches")
        .buy("item_branches")
        .buy("item_recipe_magic_wand");
    let spent = g0 - s.player(hero).gold();
    assert_eq!(spent, 460);
    assert!(!s.view(hero).has_item("item_magic_wand"));

    // Unlock Stick -> combines into Magic Wand; gain 2 charges, disassemble within 10s -> Stick keeps 2 charges!
    s.hero(hero).set_combine_lock("item_magic_stick", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_magic_wand"));

    for _ in 0..2 {
        s.hero(foe)
            .refresh()
            .cast_on(Ab::DRAGON_SLAVE, offset(fountain, 800, 0))
            .until_cast();
        s.advance(100.ms());
    }
    assert_eq!(s.view(hero).item_charges("item_magic_wand"), 2);

    s.hero(hero).disassemble("item_magic_wand");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_magic_stick"));
    assert_eq!(s.view(hero).item_charges("item_magic_stick"), 2);
    assert!(s.view(hero).has_item("item_recipe_magic_wand"));

    // Re-combine, wait past 10s grace -> disassemble rejected, 50% sellback = 230g (+ 75g recipe).
    s.hero(hero).set_combine_lock("item_magic_stick", false);
    s.hero(hero).set_combine_lock("item_branches", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_magic_wand", false);
    s.advance(100.ms());
    // Unlock the second Iron Branch if still locked.
    for slot_idx in 0..6 {
        if let Some(st) = s
            .view(hero)
            .item_in(dotaoss_proto::ItemSlot::new(slot_idx).expect("slot"))
            && st.locked == Some(true)
        {
            s.hero(hero).order(Order::SetCombineLock {
                slot: dotaoss_proto::ItemSlot::new(slot_idx).expect("slot"),
                locked: false,
            });
        }
    }
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_magic_wand"));

    s.advance(10.3.s());
    let slot = s.view(hero).item_slot("item_magic_wand");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_magic_wand");
    assert_eq!(s.player(hero).gold(), g1 + 230);

    s.hero(hero).buy("item_recipe_magic_wand");
    s.advance(10.3.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_magic_wand");
    assert_eq!(s.player(hero).gold(), g2 + 75);
}

/// A player's Magic Wand order (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL` in 7029
/// `items.txt`) interrupts a TP Scroll channel and spends the charges at once.
///
/// Not oracle-verifiable: on live 7029 a VScript `ExecuteOrderFromTable` order to a channeling
/// hero waits for the channel to end, even a plain `MOVE_TO_POSITION` with or without `PlayerID`,
/// so the oracle cannot issue a player's channel-breaking order.
#[test]
fn magic_wand_player_order_mid_tp_scroll_interrupts_the_channel() {
    let (mut s, [es, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::EARTHSHAKER)
                .at(ARENA_WEST)
                .item("item_magic_wand")
                .item("item_tpscroll"),
            Seat::dire(HeroId::LINA)
                .east(400)
                .level(1)
                .learn(Ab::DRAGON_SLAVE, 1),
        ])
        .passive()
        .build();
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    assert_eq!(s.view(es).item_charges("item_magic_wand"), 1);

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(es).refresh().set_vitals(Some(400), None);
    s.advance(100.ms());
    s.hero(es).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(es).use_item("item_magic_wand");
    s.advance(200.ms());
    assert_eq!(s.view(es).item_charges("item_magic_wand"), 0);

    s.advance(3.2.s());
    assert!(
        s.view(es)
            .pos
            .within(ARENA_WEST, dotaoss_proto::Fixed::from_int(50)),
        "an interrupted TP Scroll leaves Earthshaker at the arena"
    );
}
