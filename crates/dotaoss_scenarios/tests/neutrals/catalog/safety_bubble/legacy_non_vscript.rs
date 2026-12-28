//! Dormant Curio +30% potency (`125 -> 162.5` shield + full `162.5` recharge after 8s) and
//! non-purchasable shop rule for `item_safety_bubble`.

use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, EffectId as Ef, HeroId, Inflictor, Order,
    RejectReason, Team,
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

#[test]
fn safety_bubble_spent_recharge_resets_on_hostile_hits_under_false_promise() {
    let (mut s, [abaddon, oracle, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .neutral(2, "item_safety_bubble", None),
        Seat::rad(HeroId::ORACLE)
            .level(18)
            .east(-250)
            .learn(Ab::FALSE_PROMISE, 3), // 10.0s duration
        Seat::dire(HeroId::BANE).level(1).east(350),
    ])
    .passive()
    .build();

    assert_eq!(s.view(abaddon).barriers.len(), 1);
    assert_eq!(s.view(abaddon).barriers[0].remaining, 125);

    // Break Safety Bubble completely with 200 Pure -> 75 damage taken, bubble empty.
    let m_break = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 200, DamageKind::Pure);
    s.observe_damage_since(m_break, abaddon)
        .total()
        .assert_eq(75);
    assert!(s.view(abaddon).barriers.is_empty());

    // Apply False Promise (10.0s) so subsequent hostile hits deal 0 immediate HP loss.
    s.hero(oracle)
        .cast_on(Ab::FALSE_PROMISE, abaddon)
        .until_cast();
    s.observe(abaddon)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();

    // Hostile hit at ~3.5s after break: 0 immediate HP lost, still resets 8.0s recharge clock.
    s.advance(3200.ms());
    let m_fp1 = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 100, DamageKind::Pure);
    s.observe_damage_since(m_fp1, abaddon).total().assert_eq(0);
    assert!(s.view(abaddon).barriers.is_empty());

    // Hostile hit at ~6.5s after break: 0 immediate HP lost, resets 8.0s recharge clock again.
    s.advance(3000.ms());
    let m_fp2 = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 100, DamageKind::Pure);
    s.observe_damage_since(m_fp2, abaddon).total().assert_eq(0);
    assert!(s.view(abaddon).barriers.is_empty());

    // At ~8.5s after break (> 8.0s since break, still under False Promise): bubble must stay empty.
    s.advance(2000.ms());
    s.observe(abaddon)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    assert!(s.view(abaddon).barriers.is_empty());

    // After False Promise expires (~11.0s since break, ~4.5s since last hit): bubble is STILL empty,
    // and a further 100 Pure deals full 100 damage rather than being soaked by an early refill.
    s.advance(2500.ms());
    s.observe(abaddon)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_false();
    assert!(s.view(abaddon).barriers.is_empty());
    let m_after_fp = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 100, DamageKind::Pure);
    s.observe_damage_since(m_after_fp, abaddon)
        .total()
        .assert_eq(100);
    assert!(s.view(abaddon).barriers.is_empty());

    // Control: 8.5s undisturbed refills Safety Bubble back to 125/125 and absorbs 100 Pure.
    s.advance(8500.ms());
    assert_eq!(s.view(abaddon).barriers.len(), 1);
    assert_eq!(s.view(abaddon).barriers[0].remaining, 125);
    let m_refilled = s.checkpoint();
    s.hero(foe).damage_on(abaddon, 100, DamageKind::Pure);
    s.observe_damage_since(m_refilled, abaddon)
        .total()
        .assert_eq(0);
    assert_eq!(s.view(abaddon).barriers[0].remaining, 25);
}
