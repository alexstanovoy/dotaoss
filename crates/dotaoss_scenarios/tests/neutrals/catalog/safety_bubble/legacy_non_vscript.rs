//! Dormant Curio +30% potency (`125 -> 162.5` shield + full `162.5` recharge after 8s) and
//! non-purchasable shop rule for `item_safety_bubble`.

use dotaoss_proto::{DamageKind, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn safety_bubble_curio_162_5_barrier_recharges_to_full_162_5_and_is_not_purchasable() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral_curio(
            2,
            "item_safety_bubble",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    // Break the 162.5 barrier with 200 Pure -> leaks 37 or 38 HP (NOT 75!).
    let hp0 = s.view(rad).hp;
    s.hero(foe).damage_on(rad, 200, DamageKind::Pure);
    assert!((37..=38).contains(&(hp0 - s.view(rad).hp)));

    // Wait 8.5s -> recharges all the way back to 162.5 (160 Pure deals 0 HP!).
    s.advance(8500.ms());
    s.set_hp(rad, 500);
    s.hero(foe).damage_on(rad, 160, DamageKind::Pure);
    assert_eq!(s.view(rad).hp, 500);

    // Non-purchasable in shop.
    let (mut ss, [buyer, _d]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::EARTHSHAKER)]).build();
    ss.start_game();
    let home = ss.fountain_pos(Team::Radiant);
    ss.hero(buyer).at(home).set_gold(5000);
    ss.hero(buyer)
        .try_order(Order::Buy {
            item: item("item_safety_bubble"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}
