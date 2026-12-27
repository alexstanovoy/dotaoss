//! Dormant Curio +30% potency (`projectile_damage: 110 -> 143` Physical), fog-of-war invisibility
//! skip, and non-purchasable shop rule for `item_rattlecage`.

use dotaoss_proto::{DamageKind, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn rattlecage_curio_143_physical_bolt_invisibility_skip_and_not_purchasable() {
    let (mut s, [abaddon, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .item("item_heart")
            .neutral_curio(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_invis_sword"),
    ])
    .passive()
    .with_fog()
    .build();

    // 1. Invisible enemy (Shadow Blade under fog) is skipped by Rattlecage!
    s.hero(foe).use_item("item_invis_sword");
    s.advance(500.ms());
    let m_inv = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 220, DamageKind::Pure);
    s.advance(700.ms());
    assert_eq!(
        s.events_for(abaddon)
            .since(m_inv)
            .damaged(foe)
            .by_item("item_rattlecage")
            .total(),
        0
    );

    // 2. Break invis and verify Curio +30% -> 143 Physical (143 / 1.18 = 121.19 -> 121..=122)!
    s.hero(foe).attack(abaddon).until_launched().stop().hold();
    s.advance(7500.ms());
    let m = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 220, DamageKind::Pure);
    s.advance(700.ms());
    let dmg = s
        .events_for(abaddon)
        .since(m)
        .damaged(foe)
        .by_item("item_rattlecage")
        .total();
    assert!((120..=122).contains(&dmg), "curio rattlecage dmg={dmg}");

    let (mut ss, [buyer, _d]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::EARTHSHAKER)]).build();
    ss.start_game();
    let home = ss.fountain_pos(Team::Radiant);
    ss.hero(buyer).at(home).set_gold(5000);
    ss.hero(buyer)
        .try_order(Order::Buy {
            item: item("item_rattlecage"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}
