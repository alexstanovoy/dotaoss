//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Eye of Skadi (`item_skadi`).
mod legacy_non_vscript;

use dotaoss_proto::{EffectId, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn skadi_combine_stats_melee_vs_ranged_target_slow_bkb_pierce_undispellable() {
    // Eye of Skadi (`item_skadi`, cost 5900, 0-cost implicit recipe):
    //   Recipe: 2x item_ultimate_orb (2800 * 2 = 5600) + item_orb_of_frost (300) = 5900.
    //   Passive: +32 all stats (+640 HP, +3.2 HP/s, +5.333 armor, +384 mana, +1.6 mana/s).
    //   On-attack Cold Attack (`3.0s` duration, pierces Debuff Immunity, UNDISPELLABLE):
    //     Depends on TARGET attack type:
    //       Melee target (Pudge 280 MS):  -20% MS -> 224 MS!
    //       Ranged target (Lion 290 MS):  -40% MS -> 174 MS!
    // Lion L1: base STR 18 (560 HP), AGI 18 (3.0 armor), INT 19 (303 mana), MS 290.
    //   + Skadi: max_hp = 1200, max_mana = 687, armor = 50/6 = 8.333.
    let (mut s, [skadi_lion, melee_foe, ranged_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::PUDGE)
            .level(1)
            .east(300)
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(420)
            .item("item_black_king_bar")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine 2x Ultimate Orb + Orb of Frost -> Eye of Skadi (0-cost recipe).
    s.hero(skadi_lion)
        .item("item_ultimate_orb")
        .item("item_ultimate_orb")
        .item("item_orb_of_frost");
    s.advance(200.ms());
    s.observe(skadi_lion).item("item_skadi").has.assert_true();
    s.observe(skadi_lion).max_hp.assert_eq(1200);
    s.observe(skadi_lion).max_mana.assert_eq(687);
    s.observe(skadi_lion).armor.assert_in(Interval::data(
        "Lion L1 (18 AGI) + Skadi (+32 AGI) = 50/6 = 8.333 armor",
        Fixed::from_ratio(831, 100)..=Fixed::from_ratio(836, 100),
    ));

    // Melee target (Pudge 280 MS) gets -20% MS slow -> 280 * 0.80 = 224 MS!
    s.hero(skadi_lion).attack(melee_foe).until_hit_on(melee_foe);
    s.hero(skadi_lion).hold();
    s.observe(melee_foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.observe(melee_foe).move_speed.assert_eq(fx(224));

    // Undispellable: strong dispel does NOT remove Skadi slow!
    s.dispel(melee_foe, true, false);
    s.advance(100.ms());
    s.observe(melee_foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.observe(melee_foe).move_speed.assert_eq(fx(224));

    // Wait past 3.0s expiry: still active at +2.2s, gone at +3.3s.
    s.advance(2.1.s());
    s.observe(melee_foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.advance(1.1.s());
    s.observe(melee_foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_false();
    s.observe(melee_foe).move_speed.assert_eq(fx(280));

    // Ranged target (Lion 290 MS) under BKB: pierces Debuff Immunity and applies -40% MS slow -> 174 MS!
    s.hero(ranged_foe)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(skadi_lion)
        .attack(ranged_foe)
        .until_hit_on(ranged_foe);
    s.hero(skadi_lion).hold();
    s.observe(ranged_foe).debuff_immune.assert_true();
    s.observe(ranged_foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.observe(ranged_foe).move_speed.assert_eq(fx(174));

    // Duplicate Skadi stacks +32 all stats (+640 HP -> 1840), does NOT double-stack MS slow (stays 174).
    s.hero(skadi_lion).item("item_skadi");
    s.advance(100.ms());
    s.observe(skadi_lion).max_hp.assert_eq(1840);
    s.hero(skadi_lion)
        .attack(ranged_foe)
        .until_hit_on(ranged_foe);
    s.hero(skadi_lion).hold();
    s.observe(ranged_foe).move_speed.assert_eq(fx(174));
}

#[test]
fn skadi_restoration_reduction_50pct_on_heal_and_regen_and_pct_as_slow() {
    // 1. Restoration reduction (-50%) halves Mekansm flat heal (275 -> 137.5) and HP regen!
    // 2. Attack speed slow (-25%) reduces attack speed by percentage, NOT flat -25:
    //    Lion + 3x Moon Shard (553 AS, BAT 1.7 -> 0.307s/hit) vs Skadi -25% (415 AS -> 0.410s/hit):
    //    over 2.35s from first landed hit (+500ms settle for in-flight arrow):
    //    9 hits (366..414 dmg) without Skadi vs 6-7 hits (244..322 dmg) with Skadi — strictly disjoint!
    let (mut s, [skadi_lion, fast_foe, dummy]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_skadi"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_mekansm")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(600)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control: fast_foe attacks dummy for 2.35s from first landed hit -> 9 hits (366..414 dmg).
    let m_ctrl = s.checkpoint();
    s.hero(fast_foe).attack(dummy).until_hit_on(dummy);
    s.advance(2.35.s());
    s.hero(fast_foe).hold();
    s.advance(500.ms());
    s.observe_damage_since(m_ctrl, dummy)
        .by_attack()
        .assert_in(Interval::data(
            "Control 553 AS Lion (3x Moon Shard): 9 hits over 2.35s = 366..414 dmg",
            366..=414,
        ));

    // Apply Skadi (-25% AS slow -> 415 AS, 0.410s/hit): 7 hits over 2.35s (284..322 dmg),
    // strictly disjoint from flat -25 AS (528 AS -> 9 hits = 366..414)!
    s.hero(skadi_lion).attack(fast_foe).until_hit_on(fast_foe);
    s.hero(skadi_lion).hold();
    let m_slow = s.checkpoint();
    s.hero(fast_foe).attack(dummy).until_hit_on(dummy);
    s.advance(2.35.s());
    s.hero(fast_foe).hold();
    s.advance(500.ms());
    s.observe_damage_since(m_slow, dummy)
        .by_attack()
        .assert_in(Interval::data(
            "Skadi -25% AS slow (415 AS): 7 hits over 2.35s = 284..322 dmg (proves % slow, not flat -25)",
            284..=322,
        ));

    // Re-apply Skadi and cast Mekansm (250 heal in 7.42a -> halved to 125 -> 200 -> 325..327)!
    s.hero(skadi_lion).attack(fast_foe).until_hit_on(fast_foe);
    s.hero(skadi_lion).hold();
    s.set_hp(fast_foe, 200);
    s.hero(fast_foe).use_item("item_mekansm").until_cast();
    s.advance(100.ms());
    s.observe(fast_foe).hp.assert_in(Interval::data(
        "Skadi -50% restoration cuts Mekansm 250 heal to 125 (200 -> 325..326)",
        324..=327,
    ));
}

#[test]
fn skadi_manta_illusion_stats_and_reduced_potency_slow() {
    // Manta illusion inherits +32 all stats (Lion 560/303 + Skadi 640/384 + Manta 200/120 = 1400/807)
    // and applies Skadi slow with `apply_effectiveness` illusion potency (35% -> -14% slow = 249.4 MS)!
    // Spawn foe at east(1050) (>800u acquisition range even from Manta copy at +150u) so
    // illusion never auto-acquires before explicit attack order!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_skadi")
            .item("item_manta"),
        Seat::dire(HeroId::LION).level(1).east(1050),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1400);
    s.observe(ill).max_mana.assert_eq(807);

    // Order illusion to walk & attack foe at east(1050) (zero auto-acquire -> clean VScript order check).
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.observe(foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    // Ranged Manta illusion effectiveness (35%) scales -40% slow to -14% -> 290 * 0.86 = 249.4 MS!
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Manta illusion Skadi slow: 290 * (1 - 0.40 * 0.35) = 249.4 MS",
        Fixed::from_ratio(2492, 10)..=Fixed::from_ratio(2496, 10),
    ));
}

#[test]
fn skadi_slow_and_restoration_cut_scale_with_evolved_item_potency() {
    // Skadi's `cold_slow_ranged = 40` and `restoration_reduction = 50` are `apply_effectiveness`:
    // Evolved's `bonus_potency = 20` makes them 48% (290 * 0.52 = 150.8 MS on a ranged foe) and
    // 60% (Mekansm 250 -> 100: 300 -> 400 HP), equal in both engines.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_skadi")
            .neutral(4, "item_fallen_sky", Some(item("item_enhancement_evolved"))),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .passive()
            .item("item_mekansm"),
    ])
    .build();

    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Skadi 40% ranged slow * 1.20 Evolved potency = 48% -> 290 * 0.52 = 150.8 (Q16.16 neighbours)",
        Fixed::from_ratio(15079, 100)..=Fixed::from_ratio(15081, 100),
    ));
    s.set_hp(foe, 300);
    s.hero(foe).use_item("item_mekansm").until_cast();
    s.advance(100.ms());
    s.observe(foe).hp.assert_in(Interval::data(
        "Mekansm 250 * (1 - 0.50 * 1.20) = 100 from 300, + <= 0.1 HP of cut regen",
        400..=401,
    ));
}

#[test]
#[ignore = "pv3 RED: Eye of Skadi slows Vengeful Spirit by ranged -40% (180 MS) instead of live Dota 7029 melee -20% (240 MS)"]
fn skadi_slows_vengeful_spirit_by_melee_20pct() {
    // Live Dota 7.42a build 7029: Vengeful Spirit (300 base MS) is slowed by -20% (240 MS) by Eye
    // of Skadi, while Lion (290 base MS) is slowed by -40% (174 MS) and Luna (325 base MS) by -40% (195 MS).
    let (mut s, [lina, vs, lion, luna]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_skadi"),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .east(350)
            .passive()
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .offset(350, 200)
            .passive()
            .item("item_heart"),
        Seat::dire(HeroId::LUNA)
            .level(1)
            .offset(350, -200)
            .passive()
            .item("item_heart"),
    ])
    .build();
    // Controls: Lion (290 -> 174) and Luna (325 -> 195) both take the full -40% ranged slow.
    s.hero(lina).attack(lion).until_hit_on(lion);
    s.hero(lina).hold();
    s.observe(lion).move_speed.assert_eq(fx(174));

    s.hero(lina).attack(luna).until_hit_on(luna);
    s.hero(lina).hold();
    s.observe(luna).move_speed.assert_eq(fx(195));

    // Vengeful Spirit takes -20% (240 MS) on live Dota 7029.
    s.hero(lina).attack(vs).until_hit_on(vs);
    s.hero(lina).hold();
    s.observe(vs).has_effect(EffectId::SKADI_SLOW).assert_true();
    s.observe(vs).move_speed.assert_eq(fx(240));
}

#[test]
fn skadi_and_orb_of_frost_do_not_stack_slow_or_restoration_cut() {
    // Live Dota 7.42a build 7029: carrying both Eye of Skadi and Orb of Frost applies both
    // debuffs, but neither movement slow (-20% max -> 315 * 0.80 = 252) nor restoration cut
    // (-50% max -> Mekansm 250 * 0.50 = +125) stacks beyond Skadi alone.
    let (mut s, [mars, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_skadi")
            .item("item_orb_of_frost"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(200)
            .passive()
            .item("item_heart")
            .item("item_mekansm"),
    ])
    .build();
    s.hero(mars).attack(axe).until_hit_on(axe);
    s.hero(mars).hold();
    s.observe(axe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.observe(axe).move_speed.assert_eq(fx(252));

    s.set_hp(axe, 500);
    s.hero(axe).use_item("item_mekansm").until_cast();
    s.advance(100.ms());
    s.observe(axe).hp.assert_in(Interval::data(
        "500 + Mekansm 250 * 0.50 = 625 (+ small Heart/base regen)",
        625..=631,
    ));
}
