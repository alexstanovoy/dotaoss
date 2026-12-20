//! Non-VScript Tier 4 enchantment metadata, exact `-18%` BAT stacking with BAT override
//! (`Snapfire Lil' Shredder`), `-20%` vision reduction in fog, and unpurchasable coverage for
//! Manic (`item_enhancement_manic`, Dota 7.42a build 7029).

use dotaoss_core::neutral_enchantment_level;
use dotaoss_proto::{AbilityId, Cheat, HeroId, Order, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn enhancement_manic_tier4_only_bat_override_stacking_vision_reduction_and_unpurchasable() {
    // Manic is Tier 4 level 1 only.
    assert_eq!(
        neutral_enchantment_level(3, item("item_enhancement_manic")),
        None
    );
    assert_eq!(
        neutral_enchantment_level(4, item("item_enhancement_manic")),
        Some(1)
    );

    // Unpurchasable from shop.
    let (mut s, [snap, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(18)
            .learn(AbilityId::LIL_SHREDDER, 4),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(snap).at(home);
    s.set_unreliable_gold(snap, 5000);
    s.hero(snap)
        .try_order(Order::Buy {
            item: item("item_enhancement_manic"),
        })
        .expect_any_rejected();

    // -18% BAT stacks multiplicatively with Snapfire Lil' Shredder BAT override!
    s.hero(snap).at(ARENA_WEST);
    s.hero(snap).cast(AbilityId::LIL_SHREDDER).until_cast();
    let at_plain = s.view(snap).attack_time;
    s.hero(snap).equip_neutral(
        4,
        "item_chipped_vest",
        Some(item("item_enhancement_manic")),
        false,
    );
    assert_eq!(
        s.view(snap).attack_time.millis(),
        at_plain.millis() * 82 / 100
    );

    // -20% vision reduction: daytime hero vision drops from 1800u to 1440u -> foe at 1550u hidden,
    // foe at 1000u visible!
    let (mut sf, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).neutral(
            4,
            "item_minotaur_horn",
            Some(item("item_enhancement_manic")),
        ),
        Seat::dire(HeroId::PUDGE).east(1550),
    ])
    .with_fog()
    .passive()
    .build();
    sf.start_game();
    sf.hero(rad).cheat(Cheat::TimeOfDay { night: false });
    sf.advance(200.ms());
    assert!(
        !sf.can_see(rad, foe),
        "Manic -20% vision (1800 -> 1440u) hides foe at 1550u"
    );
    sf.hero(foe).at(arena_east(1000));
    sf.advance(200.ms());
    assert!(
        sf.can_see(rad, foe),
        "Manic 1440u daytime vision reveals foe at 1000u"
    );
}
