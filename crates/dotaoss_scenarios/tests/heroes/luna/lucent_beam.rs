//! Lucent Beam (Q) tests for Luna: ranks 1..=4, mana/CD/range/stun, L10L +0.5s stun, L15L +80
//! damage, L25L +2 closest targets within 500u, Kaya spell amp, BKB reduced damage + no stun,
//! Linken's Sphere, Lotus Orb reflection, strong dispel, and negative orders (ally, no mana, silenced).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{arena_passive, rad};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

#[test]
fn lucent_beam_ranks_1_to_4_mana_cd_stun_l10l_l15l_and_strong_dispel() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(15).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L15 Luna INT = 49 -> max_mana = 75 + 49*12 = 663.
    // L15 Pudge MR = 30.0% -> 0.70 mult:
    // R1: 75*0.70 = 52.5 (53), R2: 150*0.70 = 105, R3: 225*0.70 = 157.5 (158), R4: 300*0.70 = 210.
    for (mana, cd_secs, dmg_lo, dmg_hi) in [
        (90, 9u64, 52, 53),
        (100, 8, 104, 106),
        (110, 7, 157, 158),
        (120, 6, 209, 211),
    ] {
        s.hero(luna)
            .learn(Ab::LUCENT_BEAM, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(luna).cast_on(Ab::LUCENT_BEAM, foe).until_hit_on(foe);
        s.observe(luna).mana.assert_in(Interval::data(
            "663 max_mana - Lucent Beam mana (+ up to 0.3s regen)",
            (663 - mana)..=(663 - mana + 2),
        ));
        s.observe(luna)
            .ability(Ab::LUCENT_BEAM)
            .cooldown
            .assert_in(Interval::data(
                "Lucent Beam rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LUCENT_BEAM)
            .assert_in(Interval::data(
                "Lucent Beam rank dmg vs L15 Pudge (30% MR)",
                dmg_lo..=dmg_hi,
            ));
        s.observe(foe).stunned.assert_true();
        s.advance(450.ms());
        s.observe(foe).stunned.assert_true();
        s.advance(300.ms());
        s.observe(foe).stunned.assert_false();
    }

    // L10L (+0.5s stun -> 1.1s) + L15L (+80 damage -> 380 * 0.70 = 266).
    s.hero(luna)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, foe).until_hit_on(foe);
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data(
            "R4 + L15L Lucent Beam (380 * 0.70 = 266)",
            265..=267,
        ));
    s.advance(850.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(400.ms());
    s.observe(foe).stunned.assert_false();

    // Strong dispel of debuffs (strong=true, buffs=false) removes Lucent Beam stun early.
    s.hero(luna).refresh_hero(true, true);
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, foe).until_hit_on(foe);
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn lucent_beam_kaya_spell_amp_and_bkb() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(15)
            .learn(Ab::LUCENT_BEAM, 4)
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // Kaya +6% spell amp: 300 * 1.06 * 0.70 = 222.6 -> 223.
    let m_kaya = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, foe).until_hit_on(foe);
    s.observe_damage_since(m_kaya, foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data(
            "R4 Lucent Beam + Kaya (+6% amp) vs L15 Pudge = 223",
            221..=224,
        ));
    s.advance(800.ms());

    // BKB: takes reduced Magical damage (300 * 1.06 * 0.70 * 0.40 = 89) and is NOT stunned.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(luna).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, foe).until_hit_on(foe);
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data(
            "R4 Lucent Beam + Kaya vs BKB L15 Pudge = 89",
            87..=91,
        ));
    s.observe(foe).stunned.assert_false();
}

#[test]
fn lucent_beam_l25l_closest_two_targets_linkens_and_lotus() {
    let (mut s, [luna, primary, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(25)
            .learn(Ab::LUCENT_BEAM, 4)
            .talent(TalentSlot::of::<6>())
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(500, 120))
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(680, 0))
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Spawn 1 Dire creep closer than far_foe (at (380, -100)): L25L picks the 2 closest units
    // (creep at ~128u + near_foe Sven at ~233u) and skips far_foe Lina at 380u.
    let c_close = s.spawn_demo_melee_creep(luna, Team::Dire, arena_offset(380, -100));
    s.unit(c_close).hold();

    let m1 = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::LUCENT_BEAM, primary)
        .until_hit_on(primary);
    s.observe_damage_since(m1, primary)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data("Primary R4 Lucent Beam (210)", 209..=211));
    s.observe_damage_since(m1, c_close)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_eq(300);
    // L15 Sven has 37 INT -> 29.3% MR -> 300 * 0.707 = 212 in both engines.
    s.observe_damage_since(m1, near_foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data(
            "2nd closest L25L target L15 Sven (300*0.707=212)",
            211..=213,
        ));
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_eq(0);
    s.observe(near_foe).stunned.assert_true();
    s.observe(far_foe).stunned.assert_false();
    s.hero(luna).destroy(c_close);
    s.advance(800.ms());

    // Linken's Sphere on primary absorbs primary cast (no damage/stun on primary, Linken's on CD).
    s.hero(primary).item(ItemId::LINKENS_SPHERE);
    s.hero(luna).refresh_hero(true, true);
    let m_lnk = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, primary).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(m_lnk, primary)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_eq(0);
    s.observe(primary).stunned.assert_false();
    s.observe(primary)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere triggered (~13.5s CD)",
            13.0.s()..=14.1.s(),
        ));
    s.hero(primary)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(300));
    s.advance(200.ms());

    // Lotus Orb on primary reflects Lucent Beam back onto Luna (stuns & damages Luna).
    s.hero(primary).item("item_lotus_orb");
    s.hero(primary)
        .use_item_on("item_lotus_orb", primary)
        .until_cast();
    s.hero(luna).refresh_hero(true, true);
    let m_lotus = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::LUCENT_BEAM, primary)
        .until_hit_on(primary);
    s.advance(150.ms());
    s.observe(luna).stunned.assert_true();
    s.observe_damage_since(m_lotus, luna)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data(
            "Reflected R4 Lucent Beam damages Luna (~206)",
            198..=214,
        ));
}

#[test]
fn lucent_beam_negative_orders_ally_and_no_mana() {
    let (mut s, [luna, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(7)
            .learn(Ab::LUCENT_BEAM, 4)
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::PUDGE).east(400).passive(),
    ])
    .build();

    // Cannot target an ally.
    s.hero(luna)
        .try_cast_on(Ab::LUCENT_BEAM, ally)
        .expect_any_rejected();
    // Out of mana rejects cast (120 mana cost).
    s.hero(luna).set_vitals(None, Some(50));
    s.hero(luna)
        .try_cast_on(Ab::LUCENT_BEAM, foe)
        .expect_any_rejected();
}

#[test]
fn lucent_beam_silenced_cast_rejected() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(7)
            .learn(Ab::LUCENT_BEAM, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, foe).until_cast();
    s.dispel(foe, true, true);
    s.hero(luna).refresh_hero(true, true);
    s.observe(luna)
        .ability(Ab::LUCENT_BEAM)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", luna).until_cast();
    s.observe(luna).silenced.assert_true();
    s.hero(luna)
        .try_cast_on(Ab::LUCENT_BEAM, foe)
        .expect_any_rejected();
}

/// The two further beams fall on whom Luna's side sees.
#[test]
#[ignore = "pv3 RED: Lucent Beam's further beams strike an invisible enemy"]
fn lucent_beam_talent_passes_over_an_invisible_enemy() {
    let (mut s, [luna, front, hidden, back]) = arena_passive([
        rad(HeroId::LUNA, 25, &[(Ab::LUCENT_BEAM, 4)]).talent("special_bonus_unique_luna_5"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(18)
            .item("item_heart"),
        Seat::dire(HeroId::AXE)
            .east(420)
            .level(18)
            .items(["item_invis_sword", "item_heart"]),
        Seat::dire(HeroId::AXE)
            .east(600)
            .level(18)
            .item("item_heart"),
    ]);
    s.hero(hidden).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    s.observe(hidden).invisible.assert_true();
    let beam = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, front).until_cast();
    s.advance(200.ms());
    // Control: the target and the one in sight behind it are both struck.
    s.observe_damage_since(beam, front).assert_gt(0);
    s.observe_damage_since(beam, back).assert_gt(0);
    s.observe_damage_since(beam, hidden).assert_eq(0);
}
