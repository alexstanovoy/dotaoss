//! Elder Titan Natural Order tests: all ranks (40/60/80/100%), base vs bonus armor & MR,
//! hero/spirit split, Break on hero vs deployed Spirit, radius boundary + L20L + Gleipnir + linger,
//! BKB dormancy, Manta illusions, and death cleanup (build 7029).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{SPIRIT_KEY, et_passive_vs, fx};

#[test]
fn elder_titan_natural_order_all_ranks_strips_only_base_armor_and_base_mr() {
    // Target: L10 Lion with Platemail (+10 bonus armor) and Cloak (+18% bonus MR).
    // L10 Lion: base AGI = 33.3 -> base armor = 5.55; total armor = 15.55.
    // L10 Lion: INT = 50.5 -> base MR = 25% + 50.5*0.125% = 31.3125%.
    // With Cloak (+18%): total MR = 1 - (1 - base_mr) * 0.82.
    // Natural Order R1..R4 strips 40/60/80/100% of BASE armor & BASE MR, leaving +10 armor & +18% Cloak intact!
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN).level(8),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(10)
            .item("item_platemail")
            .item(ItemId::CLOAK)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control (R0): armor = 15.55; 1000 Magical hit -> 1000 * (1 - 0.313125) * 0.82 = 563.2 -> 563..=565.
    s.observe(foe)
        .armor
        .assert_ratio(1555, 100, "L10 Lion + Platemail control armor");
    let m0 = s.checkpoint();
    s.hero(et).hit(foe, 1000, DamageKind::Magical);
    s.observe_damage_since(m0, foe).assert_in(Interval::data(
        "Control 1000 Magical vs L10 Lion + Cloak (18% MR, no Natural Order)",
        563..=565,
    ));

    // Rank sweep: (expected_armor_x100, expected_mag_1000)
    // R1 (40% strip): armor 13.33; 1000 * (1 - 0.187875) * 0.82 = 665.9 -> 666
    // R2 (60% strip): armor 12.22; 1000 * (1 - 0.12525)  * 0.82 = 717.3 -> 718
    // R3 (80% strip): armor 11.11; 1000 * (1 - 0.062625) * 0.82 = 768.6 -> 769
    // R4 (100% strip): armor 10.00; 1000 * 1.0           * 0.82 = 820.0 -> 820
    let ranks: [(i32, i32); 4] = [(1333, 666), (1222, 718), (1111, 769), (1000, 820)];
    for (armor_x100, mag_dmg) in ranks {
        s.hero(et).learn(Ab::NATURAL_ORDER, 1);
        s.hero(foe).set_pools(100, 100);
        s.advance(600.ms());
        s.observe(foe)
            .armor
            .assert_ratio(armor_x100, 100, "Natural Order base-only armor strip");
        let m = s.checkpoint();
        s.hero(et).hit(foe, 1000, DamageKind::Magical);
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Natural Order base-only MR strip with Cloak (18%) intact",
            (mag_dmg - 2)..=(mag_dmg + 2),
        ));
    }
}

#[test]
fn elder_titan_natural_order_split_between_hero_and_spirit_and_break() {
    // Wait 600ms after setup so BOTH Natural Order auras pulse cleanly before asserting!
    // 1. Undeployed Spirit: hero carries BOTH armor & MR aura (or verify exact live Dota behavior!).
    // 2. Deployed Spirit at +900: hero carries ONLY armor aura, Spirit carries ONLY MR aura.
    // 3. Break ET: hero's armor strip stops (armor restores to 13/6), deployed Spirit keeps MR strip!
    let (mut s, [et, foe_hero, foe_spirit]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(10)
            .skills(&[(Ab::ANCESTRAL_SPIRIT, 4), (Ab::NATURAL_ORDER, 4)]),
        Seat::dire(HeroId::PUDGE).east(200).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.advance(600.ms());
    s.observe(foe_hero).armor.assert_eq(fx(0));
    let m1 = s.checkpoint();
    s.hero(et).hit(foe_hero, 1000, DamageKind::Magical);
    s.observe_damage_since(m1, foe_hero).assert_eq(1000);

    // Deploy Spirit at +900: foe_hero keeps armor strip (0), regains MR (730 dmg);
    // foe_spirit keeps armor (13/6), loses MR (1000 dmg).
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(900))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(700.ms());

    s.observe(foe_hero).armor.assert_eq(fx(0));
    s.observe(foe_spirit)
        .armor
        .assert_ratio(13, 6, "Spirit does not strip armor");
    s.hero(foe_hero).set_pools(100, 100);
    let m2 = s.checkpoint();
    s.hero(et).hit(foe_hero, 1000, DamageKind::Magical);
    s.hero(et).hit(foe_spirit, 1000, DamageKind::Magical);
    s.observe_damage_since(m2, foe_hero).assert_eq(730);
    s.observe_damage_since(m2, foe_spirit).assert_eq(1000);

    // Break ET for 2s: hero armor strip stops (restores 13/6), Spirit MR strip stays active (1000)!
    s.hero(et).break_passives(2.s());
    s.observe(et).broken.assert_true();
    s.advance(700.ms());
    s.observe(foe_hero)
        .armor
        .assert_ratio(13, 6, "Broken ET restores enemy base armor");
    s.hero(foe_spirit).set_pools(100, 100);
    let m3 = s.checkpoint();
    s.hero(et).hit(foe_spirit, 1000, DamageKind::Magical);
    s.observe_damage_since(m3, foe_spirit).assert_eq(1000);
}

#[test]
fn elder_titan_natural_order_radius_boundary_l20l_gleipnir_and_linger() {
    // Base radius: 375; Gleipnir (+60) -> 435; L20L (+150) -> 525 (both -> 585).
    // Use 3 heroes on the clear east-west corridor so entity indices stay minimal & clean.
    let (mut s, [et, f_in, f_out]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .east(700)
            .level(20)
            .learn(Ab::NATURAL_ORDER, 4),
        Seat::dire(HeroId::PUDGE).east(345), // 355u west (inside 375)
        Seat::dire(HeroId::PUDGE).east(1115), // 415u east (outside 375, inside Gleipnir 435)
    ])
    .passive()
    .build();

    // Bare (375): f_in (355u) affected, f_out (415u) outside.
    s.wait_effect(f_in, Ef::NATURAL_ORDER_ARMOR);
    s.advance(200.ms());
    s.observe(f_out)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();

    // Gleipnir (+60 -> 435): f_out at 415u now affected; move f_in to 490u (outside 435, inside 585).
    s.hero(f_in).at(arena_east(210)); // 490u west
    s.hero(et).item("item_gungir");
    s.wait_effect(f_out, Ef::NATURAL_ORDER_ARMOR);
    s.advance(1.3.s());
    s.observe(f_in)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();

    // L20L (+150 -> 585 with Gleipnir): f_in (490u) affected; move f_out to 660u (outside 585).
    s.hero(f_out).at(arena_east(1360)); // 660u east
    s.hero(et).talent(TalentSlot::of::<4>());
    s.wait_effect(f_in, Ef::NATURAL_ORDER_ARMOR);
    s.advance(1.3.s());
    s.observe(f_out)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();

    // Linger timeline: teleport f_in far away (+1500) -> aura lingers at 0.3s, expired by 1.5s.
    s.hero(f_in).at(arena_east(1500));
    s.advance(300.ms());
    s.observe(f_in)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_true();
    s.advance(1.2.s());
    s.observe(f_in)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();
}

#[test]
fn elder_titan_natural_order_aura_lingers_one_full_second() {
    // Control: Natural Order active at 0.3s after leaving range, and expired by 1.5s (both engines).
    // At 0.75s after leaving range: live Dota 7029 STILL keeps Natural Order active (armor == 0);
    // dotaoss already expired it at 0.5s (armor == 13/6).
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 200, 10, &[(Ab::NATURAL_ORDER, 4)]);
    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
    s.observe(foe).armor.assert_eq(fx(0));

    s.hero(foe).at(arena_east(1500));
    // Control at 0.3s: active in both engines.
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_true();
    // At 0.75s: live Dota 7029 still lingers (1.0s linger), dotaoss already dropped at 0.5s!
    s.advance(450.ms());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_true();
    s.observe(foe).armor.assert_eq(fx(0));
    // Control at 1.5s: expired in both engines.
    s.advance(750.ms());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();
    let _ = et;
}

#[test]
fn elder_titan_natural_order_bkb_dormancy_and_death_cleanup() {
    // 1. BKB suppresses Natural Order armor strip (armor restored to 13/6 under Debuff Immunity).
    // 2. ET dying removes Natural Order after 0.5s linger.
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 200, 10, &[(Ab::NATURAL_ORDER, 4)]);
    s.hero(foe).item("item_black_king_bar").item(ItemId::HEART);

    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
    s.observe(foe).armor.assert_eq(fx(0));

    // Activate BKB on foe: Natural Order armor strip is suppressed (armor restores to 13/6).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(700.ms());
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe)
        .armor
        .assert_ratio(13, 6, "BKB suppresses Natural Order armor strip");

    // Wait BKB end -> Natural Order resumes -> kill ET -> aura clears after 1.0s linger (check at 1.4s).
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.advance(200.ms());
    s.observe(foe).armor.assert_eq(fx(0));
    s.hero(et).suicide();
    s.wait_death(et);
    s.advance(1.4.s());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();
    s.observe(foe)
        .armor
        .assert_ratio(13, 6, "Dead ET no longer strips enemy armor");
}

#[test]
fn elder_titan_natural_order_manta_illusion_aura_behavior() {
    // Live Dota 7029 Manta illusions of ET carry Natural Order: with ET 1200u away (outside the
    // 375u aura) the illusion parked next to Pudge keeps stripping base armor for its whole life,
    // and the strip ends 1.0s after the illusion leaves too.
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 200, 10, &[(Ab::NATURAL_ORDER, 4)]);
    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
    s.observe(foe).armor.assert_eq(fx(0));

    s.hero(et)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(et, 0);
    let illu1 = s.illusion(et, 1);
    // Move ET and illu1 far away FIRST, then park illu0 right next to foe (100u west of foe).
    s.hero(et).at(arena_east(1400));
    s.unit(illu1).hold().at(arena_east(1500));
    s.unit(illu0).hold().at(arena_east(100));
    // 2.0s later ET's own aura has lingered out (1.0s), so only the illusion can still strip armor.
    s.advance(2.s());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_true();
    s.observe(foe).armor.assert_eq(fx(0));
    // Control: once the illusion leaves as well, the strip is gone in both engines.
    s.unit(illu0).at(arena_east(2000));
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();
    s.observe(foe).armor.assert_ratio(
        13,
        6,
        "Pudge L1 base armor back once no aura source is near",
    );
}

#[test]
fn natural_order_holds_a_target_for_a_tenth_past_its_second() {
    // Dota 7029 lays both modifiers for 1.1 s and renews them while the target stays:
    // armor 0 up to 33 ticks after it left, 7.75 at 36.
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 200, 10, &[(Ab::NATURAL_ORDER, 4)]);
    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
    s.advance(500.ms());
    s.hero(foe).at(arena_east(1500));
    // Controls: held at 0.9 s, let go at 1.3 s.
    s.advance(900.ms());
    s.observe(foe).armor.assert_eq(fx(0));
    s.advance(150.ms());
    s.observe(foe).armor.assert_eq(fx(0));
    s.advance(250.ms());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();
    let _ = et;
}

/// An ogre beside the ancient shows the aura at work.
#[test]
#[ignore = "pv3 RED: Natural Order leaves ancient creeps alone (live no effect; dotaoss strips their armor)"]
fn natural_order_leaves_an_ancient_creep_alone() {
    let (mut s, [et, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(20)
            .learn(Ab::NATURAL_ORDER, 4),
        Seat::dire(HeroId::PUDGE).east(1900),
    ])
    .passive()
    .build();
    let ogre = s.spawn_demo_neutral_at(et, NeutralKind::OgreMauler, arena_offset(200, 120));
    let golem = s.spawn_demo_neutral_at(et, NeutralKind::GraniteGolem, arena_offset(200, -120));
    s.advance(300.ms());
    s.observe(ogre)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_true();
    s.observe(golem)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();
    s.observe(golem)
        .has_effect(Ef::NATURAL_ORDER_MAGIC_RESIST)
        .assert_false();
}
