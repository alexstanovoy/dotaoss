//! Non-VScript Tier 1 neutral slot, unpurchasable/unsellable, Rocks-mode toggle (`6s` CD, `+5`
//! armor, `-30%` Force Staff `600 -> 420u`, Mute vs Silence), and Dormant Curio (+30%) scaling
//! coverage for Stonefeather Satchel (`item_stonefeather_satchel`, Dota 7.42a build 7029).

use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, TestServer, arena_east, dist_units, item, neutral_tier_of,
};

#[test]
fn stonefeather_satchel_tier1_toggle_rocks_cd_mute_silence_unsellable_and_curio_scaling() {
    let satchel = item("item_stonefeather_satchel");
    assert_eq!(neutral_tier_of(satchel), Some(1));

    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item(ItemId::FORCE_STAFF)
            .facing(arena_east(500))
            .neutral(1, satchel, Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::PUDGE).east(1400),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 5000);

    // Unpurchasable and unsellable from neutral slot.
    s.hero(hero)
        .try_order(Order::Buy { item: satchel })
        .expect_any_rejected();
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::NEUTRAL,
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Mute blocks toggling; Silence allows toggling to Rocks mode (+5 armor -> 8, MS -> 310, 6s CD)!
    s.hero(hero).at(ARENA_WEST).mute(2.s());
    s.advance(100.ms());
    s.hero(hero).try_use_item(satchel).expect_any_rejected();
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(325));

    s.advance(2.1.s());
    s.hero(hero).control(hero, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(hero).use_neutral().until_cast();
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(310));
    assert_eq!(s.view(hero).armor, Fixed::from_int(8));
    assert!(s.view(hero).item_cooldown(satchel) >= 5.6.s());

    // Rocks mode scales self Force Staff push 600 * 0.70 = 420u!
    let p0 = s.view(hero).pos;
    s.hero(hero)
        .use_item_on(ItemId::FORCE_STAFF, hero)
        .until_cast();
    s.advance(700.ms());
    let moved_rocks = dist_units(p0, s.view(hero).pos);
    assert!(
        (410..=430).contains(&moved_rocks),
        "Rocks Force Staff distance={moved_rocks}, expected ~420u"
    );

    // Dormant Curio (+30% potency) scales knockback_resistance 30% -> 39%
    // (Feathers Force Staff 600 * 1.39 = 834u vs 780u without Curio!).
    let (mut sc, [hc, _fc]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item(ItemId::FORCE_STAFF)
            .facing(arena_east(500)),
        Seat::dire(HeroId::PUDGE).east(1400),
    ])
    .passive()
    .build();
    sc.hero(hc)
        .equip_neutral(1, satchel, Some(item("item_enhancement_mystical")), true);
    let p_curio = sc.view(hc).pos;
    sc.hero(hc)
        .use_item_on(ItemId::FORCE_STAFF, hc)
        .until_cast();
    sc.advance(700.ms());
    let moved = dist_units(p_curio, sc.view(hc).pos);
    assert!(
        (825..=845).contains(&moved),
        "Curio-boosted Feathers Force Staff distance={moved}, expected ~834u"
    );
}
