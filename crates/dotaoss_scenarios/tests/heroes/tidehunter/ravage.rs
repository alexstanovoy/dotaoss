//! Tidehunter Ravage (R) expanding ring timeline, talents, invis hit, phased lift,
//! Strong dispel mid-lift damage, TP cancel, and BKB reduced Magic damage scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

#[test]
fn tidehunter_ravage_ring_timeline_talents_invis_phased_strong_dispel_and_tp_cancel() {
    // Build 7029 Ravage:
    //   damage = 275 / 365 / 455 Magical (delayed ~0.53s until landing),
    //   stun = 2.0 / 2.2 / 2.4s (+1.0s L25R -> 3.4s), CD = 150 / 145 / 140s (-15s L15L -> 125s),
    //   radius = 1250, speed = 725, hits invisible enemies, phases during lift,
    //   Strong dispel mid-lift removes stun & lift AND delayed Ravage damage STILL lands (~331)!
    let (mut s, [tide, near_invis, far_foe, dispel_foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(25)
            .learn(Ab::RAVAGE, 3)
            .talent(TalentSlot::of::<2>()) // L15L -15s Ravage CD -> 125s
            .talent(TalentSlot::of::<7>()) // L25R +1.0s Ravage stun -> 3.4s
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(1)
            .items(["item_invis_sword", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(860)
            .level(1)
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 180)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. near_invis turns invisible via Shadow Blade; far_foe channels TP Scroll!
    s.hero(near_invis).use_item("item_invis_sword").until_cast();
    s.hero(far_foe).refresh_hero(true, true);
    s.hero(far_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.advance(400.ms());
    s.observe(near_invis).invisible.assert_true();

    let m = s.checkpoint();
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    s.observe(tide)
        .ability(Ab::RAVAGE)
        .cooldown
        .assert_in(Interval::data("L15L Ravage 125s CD", 123.5.s()..=125.0.s()));

    // At +300ms: ring (~218u) has hit near_invis & dispel_foe (stunned + phased), NOT yet far_foe (860u)!
    s.advance(300.ms());
    s.observe(near_invis).stunned.assert_true();
    s.observe(dispel_foe).stunned.assert_true();
    s.observe(dispel_foe).phased.assert_true();
    s.observe(far_foe).stunned.assert_false();
    // Strong dispel dispel_foe mid-lift: clears stun & phased immediately, AND delayed ~331 still lands!
    s.hero(dispel_foe).dispel(true, false);
    s.observe(dispel_foe).stunned.assert_false();
    s.observe(dispel_foe).phased.assert_false();

    // After landing (+650ms): near_invis still stunned; dispel_foe took ~331 Ravage dmg!
    s.advance(650.ms());
    s.observe(near_invis).stunned.assert_true();
    s.observe_damage_since(m, near_invis)
        .by_ability(Ab::RAVAGE)
        .assert_in(Interval::data(
            "R3 Ravage 455 Magical hits invis foe (~331)",
            324..=338,
        ));
    s.observe_damage_since(m, dispel_foe)
        .by_ability(Ab::RAVAGE)
        .assert_in(Interval::data(
            "Strong-dispelled mid-lift still takes R3 Ravage dmg (~331)",
            324..=338,
        ));

    // At +1.2s more (ring reaches 860u at ~1.18s + 0.53s air): far_foe takes ~331 dmg & TP interrupted!
    s.advance(1.3.s());
    s.observe_damage_since(m, far_foe)
        .by_ability(Ab::RAVAGE)
        .assert_in(Interval::data(
            "Expanding ring hits far_foe at 860u (~331)",
            324..=338,
        ));
    // L25R 3.4s stun timeline on near_invis: still stunned at ~2.55s, clears by ~3.8s!
    s.observe(near_invis).stunned.assert_true();
    s.advance(1.4.s());
    s.observe(near_invis).stunned.assert_false();
    // far_foe TP was cancelled so far_foe stayed at east(860)!
    s.observe(far_foe).pos.assert_eq(arena_east(860));
    let _ = Ef::TIDEHUNTER_RAVAGE;
}

#[test]
fn tidehunter_ravage_deals_reduced_magic_damage_through_bkb() {
    // Live Dota 7029: R3 Ravage (455 Magical) hitting a BKB'd enemy deals reduced Magical damage
    // (~133 = 455 * 0.728 * 0.4) with NO stun. DotaOSS (`systems/tidehunter.rs:372`) checks
    // `if !self.is_spell_blocked(v, false)` and deals 0 damage!
    let (mut s, [tide, bkb_foe, plain_foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(18)
            .learn(Ab::RAVAGE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(220)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 220)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    s.advance(1.2.s());
    // Positive controls: plain_foe takes full ~331 Ravage dmg + stun; bkb_foe is NOT stunned!
    s.observe(plain_foe).stunned.assert_true();
    s.observe_damage_since(m, plain_foe)
        .by_ability(Ab::RAVAGE)
        .assert_in(Interval::data("Non-BKB R3 Ravage (~331)", 324..=338));
    s.observe(bkb_foe).stunned.assert_false();
    // Live Dota 7029: BKB'd foe takes ~133 reduced Magical dmg; DotaOSS deals 0!
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::RAVAGE)
        .assert_in(Interval::data(
            "BKB'd foe takes reduced R3 Ravage Magic dmg (~133)",
            122..=145,
        ));
}

#[test]
fn tidehunter_ravage_wave_starts_250_units_out() {
    // Build 7029: radius 1250, speed 725 u/s (~24.17 u/tick). Every enemy within 250 units is
    // lifted on the cast; farther enemies are lifted after `(distance - 250) / 725` s:
    // tick 7 at 400 units (~0.21 s) and tick 15 at 600 units (~0.48 s).
    let far = |dx: i32, dy: i32| {
        Seat::dire(HeroId::LION)
            .at(arena_offset(dx, dy))
            .item(ItemId::HEART)
    };
    let (mut s, [tide, at_200, at_400, at_600]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(18).learn(Ab::RAVAGE, 3),
        far(0, 200),
        far(400, 0),
        far(600, 0),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    let mut first_hit_200 = None;
    let mut first_hit_400 = None;
    let mut first_hit_600 = None;
    for tick in 0..=20 {
        if tick > 0 {
            s.advance(33.ms());
        }
        if first_hit_200.is_none() && s.view(at_200).is_stunned() {
            first_hit_200 = Some(tick);
        }
        if first_hit_400.is_none() && s.view(at_400).is_stunned() {
            first_hit_400 = Some(tick);
        }
        if first_hit_600.is_none() && s.view(at_600).is_stunned() {
            first_hit_600 = Some(tick);
        }
    }
    assert_eq!(first_hit_200, Some(1), "200u target hit on first wave tick");
    assert_eq!(
        first_hit_400,
        Some(7),
        "400u target first hit at tick 7 for 250u starting ring"
    );
    assert_eq!(
        first_hit_600,
        Some(15),
        "600u target first hit at tick 15 for 250u starting ring (235u -> 16, 265u -> 14)"
    );
}

#[test]
#[ignore = "pv3 RED: Ravage makes a debuff-immune enemy wait for a fall he does not take"]
fn ravage_strikes_a_debuff_immune_enemy_as_it_reaches_him() {
    let (mut s, [tidehunter, pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(18).learn(Ab::RAVAGE, 1),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(HeroId::AXE).offset(0, 400).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    let wave = s.checkpoint();
    s.hero(tidehunter).cast(Ab::RAVAGE).until_cast();
    // The ring sets out 250 units wide at 725 a second, and throws for half a second.
    s.advance(400.ms());
    // Controls: whom it lifts is stunned and not struck yet.
    s.observe(axe).stunned.assert_true();
    s.observe_damage_since(wave, axe).total().assert_eq(0);
    s.observe(pudge).stunned.assert_false();
    s.observe_damage_since(wave, pudge)
        .total()
        .assert_in(Interval::data(
            "40 % of 275 through 27 % magic resistance",
            78..=83,
        ));
}
