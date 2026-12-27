//! Comprehensive parity scenarios for Harpoon (`item_harpoon`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 4700 (`item_echo_sabre` 2700 + `item_dragon_lance` 2000, 0-cost recipe).
//! Carried: `+30` STR, `+15` AGI, `+25` damage, `+2.5` mana regen, `+25` melee attack range.
//! Passive Echo Strike (melee only): `5 s` CD, instant follow-up strike + `100%` MS slow for `1.0 s`.
//! Active Draw Forth (`700` cast range, `50` mana, `19 s` CD, `2000` projectile speed, `0.3 s` pull,
//! `35%` pull distance clamped to `100..1000`): pulls caster & target together, slows target to 100 MS.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn harpoon_recipe_combine_stats_melee_echo_strike_ranged_no_echo_and_backpack() {
    // Melee L1 Tidehunter: STR 25 (700 HP), AGI 15 (2.5 armor), INT 20 (1.0/s mana), dmg 53.
    // Harpoon: +30 STR (+600 HP -> 1300, +30 dmg), +15 AGI (+2.5 armor -> 5.0), +25 dmg -> 108 dmg,
    // +2.5 mana/s -> 3.5/s.
    let (mut s, [tide, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).held().no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(-200)
            .item("item_harpoon")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(tide).max_hp.assert_eq(700);
    s.observe(tide).attack_damage.assert_eq(53);

    // Echo Sabre + Dragon Lance auto-combine into Harpoon (0-cost recipe).
    s.hero(tide)
        .item("item_echo_sabre")
        .item("item_dragon_lance");
    s.advance(200.ms());
    s.observe(tide).item("item_harpoon").has.assert_true();
    s.observe(tide).max_hp.assert_eq(1300);
    s.observe(tide).armor.assert_eq(fx(5));
    s.observe(tide).attack_damage.assert_eq(108);

    // +2.5 mana/s regen: 1.0 + 2.5 = 3.5/s -> +17.5 mana over 5 s.
    s.hero(tide).set_vitals(None, Some(50));
    s.advance(5.s());
    s.observe(tide)
        .mana
        .assert_in(Interval::data("50 + 3.5 * 5 = 67.5 mana", 66..=70));

    // Melee Echo Strike: single attack order lands instant double-strike and applies 100% slow (100 MS).
    let m_melee = s.checkpoint();
    s.hero(tide).attack(foe).until_hit_on(foe);
    s.advance(350.ms());
    s.hero(tide).stop();
    s.observe(foe).has_effect(Ef::ECHO_SABRE_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(fx(100));
    // Two melee strikes (105..=111 raw vs Lion 3 armor -> 0.8475 mult -> 89..=95 each -> 178..=192).
    s.observe_damage_since(m_melee, foe)
        .by_attack()
        .assert_in(Interval::data(
            "melee Echo Strike double-hit (~92 x 2)",
            176..=196,
        ));

    // Wait past 1.0 s slow expiry -> foe Lion MS returns to 290.
    s.advance(1.2.s());
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // Ranged Lion carrying Harpoon gets passive stats (+30 STR = 1160 HP, +15 AGI = 5.5 armor, +25 dmg = 76)
    // but does NOT trigger Echo Strike slow on attack!
    s.observe(lion).max_hp.assert_eq(1160);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(11, 2));
    s.observe(lion).attack_damage.assert_eq(76);
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // Backpack & drop remove Harpoon stats; unbackpack restores after 6 s mute.
    s.hero(tide).backpack("item_harpoon", 0);
    s.advance(200.ms());
    s.observe(tide).max_hp.assert_eq(700);
    s.observe(tide).attack_damage.assert_eq(53);
    s.hero(tide).unbackpack("item_harpoon", 0);
    s.advance(6.5.s());
    s.observe(tide).max_hp.assert_eq(1300);
    s.hero(tide).drop_item("item_harpoon", arena_east(-40));
    s.advance(200.ms());
    s.observe(tide).max_hp.assert_eq(700);
}

#[test]
fn harpoon_draw_forth_pull_slow_linkens_bkb_silence_break_and_mute() {
    let (mut s, [tide, foe, foe_linkens]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).item("item_harpoon"),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION).east(-350).item("item_sphere"),
    ])
    .passive()
    .build();

    // Active Draw Forth on enemy at 500 u: costs 50 mana, 19 s CD, pulls both units closer,
    // slows target to 100 MS, and neither unit is stunned during the pull.
    s.hero(tide).set_vitals(None, Some(200));
    s.hero(tide).use_item_on("item_harpoon", foe).until_cast();
    s.advance(100.ms());
    s.observe(tide)
        .mana
        .assert_in(Interval::data("200 - 50 mana cost = 150", 149..=153));
    s.observe(tide)
        .item("item_harpoon")
        .cooldown
        .assert_in(Interval::data("19 s Harpoon CD", 18.4.s()..=19.1.s()));
    s.advance(250.ms());
    s.observe(tide).stunned.assert_false();
    s.observe(foe).stunned.assert_false();
    s.advance(350.ms());
    // Both units moved toward each other from 500 u apart (caster moved east of ARENA_WEST).
    s.observe(tide).pos.assert_outside(ARENA_WEST, fx(80));
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data("foe pulled closer than 400 u", fx(0)..=fx(400)),
    );
    s.observe(foe).move_speed.assert_eq(fx(100));

    // Linken's Sphere blocks Draw Forth (pops Sphere to 14 s CD, Tidehunter does not move).
    s.hero(tide).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(tide)
        .use_item_on("item_harpoon", foe_linkens)
        .until_cast();
    s.advance(500.ms());
    s.observe(foe_linkens)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocked Harpoon (14 s CD)",
            12.8.s()..=14.1.s(),
        ));
    s.observe(tide).pos.assert_within(
        ARENA_WEST,
        Interval::data("caster unmoved after Linken's block", fx(0)..=fx(20)),
    );

    // Silence & Break allow Draw Forth; BKB on enemy blocks Draw Forth pull.
    s.hero(foe)
        .at(arena_east(500))
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(tide)
        .refresh_hero(true, true)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(tide).use_item_on("item_harpoon", foe).until_cast();
    s.advance(600.ms());
    s.observe(foe).pos.assert_within(
        arena_east(500),
        Interval::data("BKB foe unpulled", fx(0)..=fx(40)),
    );

    // Mute blocks Draw Forth (put rejected check last).
    s.advance(2.5.s());
    s.hero(tide).refresh_hero(true, true).mute(3.s());
    s.hero(tide)
        .try_use_item_on("item_harpoon", foe)
        .expect_any_rejected();
}

#[test]
fn harpoon_draw_forth_reflected_by_lotus_orb_slows_caster() {
    let (mut s, [tide, foe_lotus]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).item("item_harpoon"),
        Seat::dire(HeroId::LINA).east(350).item("item_lotus_orb"),
    ])
    .passive()
    .build();

    s.hero(foe_lotus)
        .use_item_on("item_lotus_orb", foe_lotus)
        .until_cast();
    // Control: the Lotus shell is up and Harpoon goes on its 19 s CD in both engines.
    s.observe(foe_lotus)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
    s.hero(tide)
        .use_item_on("item_harpoon", foe_lotus)
        .until_cast();
    s.observe(tide)
        .item("item_harpoon")
        .cooldown
        .assert_in(Interval::data("Harpoon 19 s CD", 18.4.s()..=19.1.s()));
    s.advance(600.ms());
    // Lotus does not block the original Draw Forth: Lina is slowed to 100 MS...
    s.observe(foe_lotus).move_speed.assert_eq(fx(100));
    // ...and the reflected copy slows Tidehunter to 100 MS as well.
    s.observe(tide).move_speed.assert_eq(fx(100));
}

#[test]
fn harpoon_manta_illusion_hit_does_not_echo_strike() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).items(["item_harpoon", "item_manta"]),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.hero(tide).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(tide, 0);
    let illu1 = s.illusion(tide, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(illu0).attack(foe).until_hit().stop();
    s.advance(350.ms());
    // An Echo Strike would double the hit and slow Lion.
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "one melee illusion hit: (white 50..=56 + 10 Manta STR + 30 Harpoon STR) * 0.33 * \
             x0.8475 for Lion 3 armor = 25.2..=26.8, rounded",
            25..=27,
        ));
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: ranged Harpoon Draw Forth subtracts min_distance before taking 35%, pulling the target only 175u instead of ~210u at 600u range (live Dota 7029: pos_dist=5.0u from arena_east(385); dotaoss SOFT: (13673.0, 5000.0), distance 40u)"]
fn harpoon_ranged_draw_forth_pulls_target_35pct_of_full_distance() {
    // Ranged Lina at ARENA_WEST casts Draw Forth on Pudge at arena_east(600).
    // Live Dota 7.42a build 7029 pulls Pudge 35% of 600 = ~210u west (to ~arena_east(390)).
    let (mut s, [lina, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_harpoon"),
        Seat::dire(HeroId::PUDGE).east(600).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_harpoon", pudge).until_cast();
    s.advance(800.ms());
    // Control: Draw Forth landed and slowed Pudge to 100 MS.
    s.observe(pudge).move_speed.assert_eq(fx(100));
    // Live 7029 pulls Pudge ~215u west from 600 (to ~385u east of ARENA_WEST).
    s.observe(pudge).pos.assert_within(
        arena_east(385),
        Interval::data("Pudge pulled ~215u from 600u to ~385u", fx(0)..=fx(25)),
    );
}

#[test]
fn harpoon_draw_forth_pulls_rooted_target_and_rooted_caster_still_pulls_enemy() {
    // Live Dota 7.42a build 7029:
    // 1. Casting Harpoon on a rooted enemy still pulls both caster and target together.
    // 2. When the caster is rooted, casting Harpoon still pulls the enemy toward the caster
    //    while the rooted caster does not move.
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_harpoon")
            .item("item_rod_of_atos"),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .item("item_rod_of_atos")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Root foe with Atos, then Harpoon foe -> foe is pulled closer than 400u from ARENA_WEST.
    s.hero(mars)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).rooted.assert_true();
    s.hero(mars).use_item_on("item_harpoon", foe).until_cast();
    s.advance(700.ms());
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data("rooted foe pulled closer from 500u", fx(0)..=fx(360)),
    );

    // 2. Reset positions, root Mars with Atos, then Mars casts Harpoon on foe -> Mars stays put
    //    while foe is pulled closer than 380u from ARENA_WEST.
    s.hero(mars).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(500))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_rod_of_atos", mars)
        .until_cast();
    s.advance(400.ms());
    s.observe(mars).rooted.assert_true();
    s.hero(mars).use_item_on("item_harpoon", foe).until_cast();
    s.advance(700.ms());
    s.observe(mars).pos.assert_within(
        ARENA_WEST,
        Interval::data("rooted caster stays put", fx(0)..=fx(25)),
    );
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data("enemy still pulled by rooted caster", fx(0)..=fx(380)),
    );
}
