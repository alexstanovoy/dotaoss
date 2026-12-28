//! Dormant Curio +30% potency (`125 -> 162.5` shield + full `162.5` recharge after 8s) and
//! non-purchasable shop rule for `item_safety_bubble`.

use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, HeroId, Inflictor, Order, RejectReason, Team,
};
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

#[test]
fn safety_bubble_barrier_drains_recharges_and_projects_to_own_side_only() {
    let bubble_id = item("item_safety_bubble");
    let (mut s, [abaddon, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .learn(Ab::MIST_COIL, 1)
            .neutral(2, "item_safety_bubble", None),
        Seat::dire(HeroId::BANE)
            .level(1)
            .east(350)
            .learn(Ab::BRAIN_SAP, 1),
    ])
    .passive()
    .build();

    // Own-side view shows Safety Bubble (125/125, effect: None); enemy view hides it.
    let rad_id = s.view(abaddon).id;
    let own = &s.view(abaddon).barriers;
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].kind, BarrierKind::All);
    assert_eq!((own[0].remaining, own[0].maximum), (125, 125));
    assert_eq!(own[0].effect, None);
    assert_eq!(own[0].inflictor, Some(Inflictor::Item(bubble_id)));
    let enemy_seen = s
        .view_of(foe)
        .units()
        .find(|u| u.id == rad_id)
        .expect("enemy sees Abaddon");
    assert!(enemy_seen.barriers.is_empty());

    // 90 Pure Brain Sap drains projected barrier to 35/125 with 0 HP lost.
    let m1 = s.checkpoint();
    s.hero(foe).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, abaddon).total().assert_eq(0);
    let after_hit = &s.view(abaddon).barriers;
    assert_eq!(after_hit.len(), 1);
    assert_eq!((after_hit[0].remaining, after_hit[0].maximum), (35, 125));

    // Self-damage (Mist Coil 38 Pure) bypasses Safety Bubble and leaves projected 35/125 intact.
    let m_self = s.checkpoint();
    s.hero(abaddon).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_self, abaddon)
        .total()
        .assert_eq(38);
    assert_eq!(s.view(abaddon).barriers[0].remaining, 35);

    // Second Brain Sap breaks remaining 35 shield (55 HP lost) and clears projected barrier.
    s.hero(foe).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(foe).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, abaddon).total().assert_eq(55);
    assert!(s.view(abaddon).barriers.is_empty());

    // Waiting 8.5s undisturbed refills Safety Bubble back to 125/125 in UnitView.barriers.
    s.advance(8500.ms());
    let refilled = &s.view(abaddon).barriers;
    assert_eq!(refilled.len(), 1);
    assert_eq!((refilled[0].remaining, refilled[0].maximum), (125, 125));
}
