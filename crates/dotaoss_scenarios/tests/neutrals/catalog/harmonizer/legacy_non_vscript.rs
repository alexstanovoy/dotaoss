//! Non-VScript Dormant Curio potency (+30% -> 9.1% manacost cut / 11.7% spell lifesteal) and
//! shop unpurchasability tests for Harmonizer (`item_harmonizer`).

use dotaoss_proto::{AbilityId as Ab, HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn harmonizer_dormant_curio_potency_and_unpurchasable() {
    // 1. Dormant Curio boosts Harmonizer's 7% manacost cut by +30% -> 9.1% per ready ability.
    //    With 3 ready actives (Dragon Slave, LSA, Laguna Blade): 27.3% cut vs 21% normal on 150 mana!
    let mana_after = |curio: bool| -> i32 {
        let rad_seat = if curio {
            Seat::rad(HeroId::LINA)
                .level(6)
                .at(ARENA_WEST)
                .skills(&[
                    (Ab::DRAGON_SLAVE, 1),
                    (Ab::LIGHT_STRIKE_ARRAY, 1),
                    (Ab::LAGUNA_BLADE, 1),
                ])
                .neutral_curio(3, "item_harmonizer", None)
        } else {
            Seat::rad(HeroId::LINA)
                .level(6)
                .at(ARENA_WEST)
                .skills(&[
                    (Ab::DRAGON_SLAVE, 1),
                    (Ab::LIGHT_STRIKE_ARRAY, 1),
                    (Ab::LAGUNA_BLADE, 1),
                ])
                .neutral(3, "item_harmonizer", None)
        };
        let (mut s, [lina, foe]) = TestServer::arena([
            rad_seat,
            Seat::dire(HeroId::LION).level(1).at(arena_east(400)),
        ])
        .passive()
        .build();
        s.set_mana(lina, 500);
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
        s.view(lina).mana
    };
    let normal = mana_after(false);
    let boosted = mana_after(true);
    assert!(
        boosted >= normal + 7,
        "Dormant Curio boosts 3-ready Harmonizer discount from 21% to 27.3% (~+9 mana saved): normal={normal}, boosted={boosted}"
    );

    // 2. Unpurchasable in shop.
    let (mut s, [lina]) = TestServer::arena([Seat::rad(HeroId::LINA).level(6)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).stop();
    s.set_unreliable_gold(lina, 5_000);
    s.hero(lina)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_harmonizer").unwrap(),
        })
        .expect_any_rejected();
    s.advance(100.ms());
}
