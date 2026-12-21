//! Spectre Dispersion (E) reduction, linear AoE reflection, Shard active, L25L, BKB, Break,
//! and Basic dispel scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

#[test]
fn spectre_dispersion_reduction_aoe_falloff_shard_l25l_bkb_and_break() {
    // Build 7029 Dispersion:
    //   damage_reflection_pct = 9 / 12 / 15 / 18% (+4% L25L -> 22%),
    //   Shard active: +50% bonus (22% * 1.5 = 33%), 50 mana, 25s CD, 5s duration.
    //   Linear falloff from min_radius 350u (100%) to max_radius 700u (0%); pierces BKB; Breakable.
    //   (300 Pure Brain Sap -> 201 taken by Spectre with 33% Dispersion; 99 reflected at <=350u,
    //    ~50 reflected at 525u, 0 reflected at 700u!)
    let (mut s, [spec, bane, mid_foe, far_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(25)
            .learn(Ab::DISPERSION, 4)
            .talent(TalentSlot::of::<6>()) // L25L +4% Dispersion -> 22%
            .shard()
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .east(300)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(525)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(700)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 250)
            .level(1)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Bare R4 + L25L (22%): 300 Pure Brain Sap -> Spectre takes 234 (300 * 0.78).
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, spec).until_cast();
    s.observe_damage_since(m1, spec)
        .by_ability(Ab::BRAIN_SAP)
        .assert_in(Interval::data(
            "22% Dispersion cuts 300 Pure Brain Sap to 234",
            232..=236,
        ));

    // 2. Activate Shard Dispersion (+50% -> 33%, 25s CD, 5s duration) + BKB on bkb_foe.
    //    Set non-Heart foes to full HP (L1 Lion max HP = 560) and observe exact HP drop on reflection!
    s.hero(bane).refresh_hero(true, true);
    s.hero(mid_foe).refresh_hero(true, true);
    s.hero(far_foe).refresh_hero(true, true);
    s.hero(bkb_foe)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(spec)
        .cast(Ab::DISPERSION)
        .until_effect(spec, Ef::DISPERSION_BOOST);
    s.observe(spec)
        .ability(Ab::DISPERSION)
        .cooldown
        .assert_in(Interval::data(
            "Shard Dispersion 25s CD",
            24.0.s()..=25.0.s(),
        ));

    let m2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, spec).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, spec)
        .by_ability(Ab::BRAIN_SAP)
        .assert_in(Interval::data(
            "33% Shard+L25L Dispersion cuts 300 Pure to 201",
            199..=203,
        ));
    // bkb_foe at 250u (<= 350u, L1 Lion + BKB +10 STR = 760 max HP): takes 99 Pure -> ~661 HP!
    s.observe(bkb_foe).hp.assert_in(Interval::data(
        "BKB'd foe at 250u takes 99 Pure Dispersion (~661 HP)",
        656..=666,
    ));
    // mid_foe at 525u (50% falloff, max HP 560): takes ~49.5 Pure reflection -> ~510 HP!
    s.observe(mid_foe).hp.assert_in(Interval::data(
        "Mid foe at 525u takes 50% falloff ~50 Pure (~510 HP)",
        505..=516,
    ));
    // far_foe at 700u (>= max_radius 700u): takes 0 reflection -> full 560 HP!
    s.observe(far_foe).hp.assert_eq(560);

    // 3. Shard boost timeline: still active at 4.4s, expires by 5.2s!
    s.advance(4.3.s());
    s.observe(spec)
        .has_effect(Ef::DISPERSION_BOOST)
        .assert_true();
    s.advance(0.9.s());
    s.observe(spec)
        .has_effect(Ef::DISPERSION_BOOST)
        .assert_false();

    // 4. Break disables Dispersion completely (300 Pure -> 300 taken, 0 reflected onto bkb_foe).
    s.hero(bane).refresh_hero(true, true);
    s.hero(bkb_foe).refresh_hero(true, true);
    s.break_passives(spec, 3.s());
    let m3 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, spec).until_cast();
    s.observe_damage_since(m3, spec)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(300);
    s.observe(bkb_foe).hp.assert_eq(760);
}

#[test]
#[ignore = "pv3 RED: Dispersion Shard active buff is Basic-dispellable on live Dota 7029"]
fn spectre_dispersion_shard_boost_is_basic_dispellable() {
    // Live Dota 7029: Basic dispel removes `modifier_spectre_dispersion_boost` immediately.
    // DotaOSS (`definition.rs:37`) declares `effect!(buff, DISPERSION_BOOST)` (undispellable),
    // leaving `DISPERSION_BOOST` active after Basic dispel!
    let (mut s, [spec, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(15)
            .learn(Ab::DISPERSION, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(500).held().no_auto_attack(),
    ])
    .build();

    // Positive control: casting Shard Dispersion applies `DISPERSION_BOOST`.
    s.hero(spec)
        .cast(Ab::DISPERSION)
        .until_effect(spec, Ef::DISPERSION_BOOST);
    s.observe(spec)
        .has_effect(Ef::DISPERSION_BOOST)
        .assert_true();

    // Basic dispel removes it on live Dota 7029 (`false`); DotaOSS keeps `true`!
    s.hero(spec).dispel(false, true);
    s.observe(spec)
        .has_effect(Ef::DISPERSION_BOOST)
        .assert_false();
}
