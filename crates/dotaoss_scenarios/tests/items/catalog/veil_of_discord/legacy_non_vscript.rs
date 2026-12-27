//! Non-VScript shop cost (1700 g), lock-combine, disassemble, and player-order mid-channel tests
//! for Veil of Discord (`item_veil_of_discord`) + `item_recipe_veil_of_discord`.

use dotaoss_proto::{EffectId as Ef, HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn veil_of_discord_shop_cost_1700_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(3000);
    s.advance(100.ms());

    // Voodoo Mask (650) + Robe (450) + Fluffy Hat (250) + Recipe (350) = 1700g.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_voodoo_mask");
    s.hero(hero).set_combine_lock("item_voodoo_mask", true);
    s.hero(hero)
        .buy("item_robe")
        .buy("item_fluffy_hat")
        .buy("item_recipe_veil_of_discord");
    assert_eq!(s.player(hero).gold(), g0 - 1700);
    assert!(!s.view(hero).has_item("item_veil_of_discord"));

    s.hero(hero).set_combine_lock("item_voodoo_mask", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_veil_of_discord"));

    // Within 10s grace: disassemble succeeds; past 10s refused; 50% sellback = 850g.
    s.advance(2.s());
    s.hero(hero).disassemble("item_veil_of_discord");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_voodoo_mask"));
    assert!(s.view(hero).has_item("item_robe"));
    assert!(s.view(hero).has_item("item_fluffy_hat"));
    assert!(s.view(hero).has_item("item_recipe_veil_of_discord"));

    s.hero(hero).set_combine_lock("item_voodoo_mask", false);
    s.hero(hero).set_combine_lock("item_robe", false);
    s.hero(hero).set_combine_lock("item_fluffy_hat", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_veil_of_discord", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_veil_of_discord"));

    s.advance(10.5.s());
    let slot = s.view(hero).item_slot("item_veil_of_discord");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_veil_of_discord");
    assert_eq!(s.player(hero).gold(), g1 + 850);

    s.hero(hero).buy("item_recipe_veil_of_discord");
    s.advance(10.5.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_veil_of_discord");
    assert_eq!(s.player(hero).gold(), g2 + 175);
}

/// A player's Veil of Discord order casts at once without breaking a TP Scroll channel, per
/// `IGNORE_CHANNEL` in 7029 `items.txt`.
///
/// Not oracle-verifiable: on live 7029 a VScript `ExecuteOrderFromTable` order to a channeling
/// hero waits for the channel to end, even a plain `MOVE_TO_POSITION` with or without `PlayerID`.
/// Unresolved: a scripted Veil order was deferred like that, while the identical scripted order
/// for Boots of Bearing (also `IGNORE_CHANNEL`) fires mid-channel; Veil is the only
/// `IGNORE_CHANNEL` item that is also `AOE`. Whether players see the deferral needs player-order
/// injection in the oracle.
#[test]
fn veil_of_discord_player_order_mid_tp_scroll_casts_without_interrupting_the_channel() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::LINA)
                .at(ARENA_WEST)
                .item("item_veil_of_discord")
                .item("item_tpscroll"),
            Seat::dire(HeroId::EARTHSHAKER).east(400),
        ])
        .passive()
        .build();
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lina).refresh();
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(lina).use_item("item_veil_of_discord");
    s.advance(600.ms());
    assert!(s.view(foe).has_effect(Ef::VEIL_OF_DISCORD_DEBUFF));

    s.advance(2.6.s());
    assert!(
        s.view(lina)
            .pos
            .within(fountain, dotaoss_proto::Fixed::from_int(800)),
        "the TP Scroll channel still lands at the fountain"
    );
}
