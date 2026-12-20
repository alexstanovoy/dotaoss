//! Base stats, per-level growth, L10L INT talent, Pixie Dust innate, and linked Bedlam/Terrorize (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

use super::{dw_passive_vs, fx};

#[test]
fn dark_willow_base_stats_level_1_growth_and_l10l_int_talent() {
    // Build 7029: INT primary, STR 19 (+2.0), AGI 18 (+1.6), INT 22 (+3.5),
    // armor 0.0 (18/6 = 3.0), damage 27..=35 (+22 INT -> avg 53), MS 290, HP 580, Mana 339.
    let (mut s, [d, _]) = dw_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(d).max_hp.assert_eq(580);
    s.observe(d).max_mana.assert_eq(339);
    s.observe(d).move_speed.assert_eq(fx(290));
    s.observe(d).attack_damage.assert_eq(53);
    s.observe(d).armor.assert_eq(fx(3));
    s.observe(d).ability(Ab::PIXIE_DUST).level.assert_eq(1);

    // Level 2: STR 21 (620 HP), INT 25.5 (floor 25 -> 375 mana, 56 dmg).
    s.hero(d).level(2);
    s.observe(d).max_hp.assert_eq(620);
    s.observe(d).max_mana.assert_eq(375);
    s.observe(d).attack_damage.assert_eq(56);

    // Level 10: STR 37 (940 HP), INT 53.5 (floor 53 -> 711 mana, 84 dmg).
    s.hero(d).level(10);
    s.observe(d).max_hp.assert_eq(940);
    s.observe(d).max_mana.assert_eq(711);
    s.observe(d).attack_damage.assert_eq(84);

    // L10L (+12 INT): INT 65.5 (floor 65 -> 855 mana, 96 dmg).
    s.hero(d).talent("special_bonus_intelligence_12");
    s.observe(d).max_mana.assert_eq(855);
    s.observe(d).attack_damage.assert_eq(96);

    // Level 30 (with L10L): STR 77 (1740 HP), INT 135.5 (floor 135 -> 1695 mana, 166 dmg).
    s.hero(d).level(30);
    s.observe(d).max_hp.assert_eq(1740);
    s.observe(d).max_mana.assert_eq(1695);
    s.observe(d).attack_damage.assert_eq(166);
}

#[test]
#[ignore = "pv3 RED: Q16.16 AGI growth truncation at L6/L11/L21"]
fn dark_willow_exact_integer_agi_growth_at_l6_l11_and_l21() {
    // AGI = 18 + 1.6*(L-1): L1 = 18.0 (3.0 armor, control),
    // L6 = 26.0 (13/3 armor), L11 = 34.0 (17/3), L21 = 50.0 (25/3).
    // Live Dota 7029 gives 4.33333 / 5.66667 / 8.33333; dotaoss truncates 1.6 in Q16.16 -> 4.33331 / 5.66664 / 8.33329.
    let (mut s, [d, _]) = dw_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(d).armor.assert_eq(fx(3));

    s.hero(d).level(6);
    s.observe(d)
        .armor
        .assert_ratio(13, 3, "L6 Dark Willow armor 26/6");

    s.hero(d).level(11);
    s.observe(d)
        .armor
        .assert_ratio(17, 3, "L11 Dark Willow armor 34/6");

    s.hero(d).level(21);
    s.observe(d)
        .armor
        .assert_ratio(25, 3, "L21 Dark Willow armor 50/6");
}

#[test]
fn dark_willow_linked_terrorize_levels_bedlam_in_lockstep() {
    // Bedlam cannot be raised directly; learning Terrorize raises Bedlam to 1/2/3 in lockstep.
    let (mut s, [d, _]) = dw_passive_vs(HeroId::LION, 900, 18, &[]);
    s.observe(d).ability(Ab::TERRORIZE).level.assert_eq(0);
    s.observe(d).ability(Ab::BEDLAM).level.assert_eq(0);

    for rank in 1..=3u8 {
        s.hero(d).learn(Ab::TERRORIZE, 1);
        s.observe(d).ability(Ab::TERRORIZE).level.assert_eq(rank);
        s.observe(d).ability(Ab::BEDLAM).level.assert_eq(rank);
    }
}

#[test]
fn dark_willow_pixie_dust_normal_shadow_realm_cyclone_escape_act_and_break() {
    // Pixie Dust innate: +20% HP & Mana regen normally; +100% (2x) while untargetable/invulnerable
    // /out-of-world (Shadow Realm after 0.3s fade, Eul's Cyclone, Ringmaster Escape Act); 0% when Broken.
    // L1 DW + Ring of Tarrasque (+12 HP regen) + Void Stone (+1.75 mana regen) + Eul's (+2.5 mana regen, +10 INT):
    //   Base HP regen = 0.25 + 1.9 + 12.0 = 14.15/s -> Broken 56.6/4s, Normal 67.9/4s, Empowered 113.2/4s (56.6/2s).
    //   Base Mana regen = 1.1 + 1.75 + 2.5 + 0.5 = 5.85/s -> Broken 23.4/4s, Normal 28.1/4s, Empowered 46.8/4s.
    let (mut s, [d, rm, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(1)
            .skills(&[(Ab::SHADOW_REALM, 1)])
            .items([
                item("item_ring_of_tarrasque"),
                item("item_void_stone"),
                ItemId::CYCLONE,
            ])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::RINGMASTER)
            .east(180)
            .skills(&[(Ab::ESCAPE_ACT, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // 1. Normal (+20% over 4.0s):
    s.set_hp(d, 100);
    s.set_mana(d, 100);
    let hp_n = s.observe(d).hp;
    s.advance(4.s());
    (s.observe(d).hp - hp_n).assert_in(Interval::data(
        "Pixie Dust normal +20% HP regen over 4s",
        66..=70,
    ));
    s.observe(d).mana.assert_in(Interval::data(
        "Pixie Dust normal +20% mana regen over 4s",
        126..=131,
    ));

    // 2. Shadow Realm (wait past 0.3s fade, then measure 4.0s at full +100% = 2x):
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(400.ms());
    s.set_hp(d, 100);
    s.set_mana(d, 100);
    let hp_sr = s.observe(d).hp;
    s.advance(4.s());
    (s.observe(d).hp - hp_sr).assert_in(Interval::data(
        "Pixie Dust Shadow Realm +100% HP regen over 4s",
        111..=116,
    ));
    s.observe(d).mana.assert_in(Interval::data(
        "Pixie Dust Shadow Realm +100% mana regen over 4s",
        145..=151,
    ));
    s.wait_effect_end(d, Ef::SHADOW_REALM_BUFF);

    // 3. Ringmaster Escape Act (+100% = 2x over 2.0s strictly inside 2.5s buff -> 56.6 HP):
    s.set_hp(d, 100);
    s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, d)
        .until_effect(d, Ef::RINGMASTER_ESCAPE_ACT);
    let hp_ea = s.observe(d).hp;
    s.advance(2.s());
    (s.observe(d).hp - hp_ea).assert_in(Interval::data(
        "Pixie Dust Escape Act +100% HP regen over 2s",
        55..=59,
    ));
    s.wait_effect_end(d, Ef::RINGMASTER_ESCAPE_ACT);

    // 4. Eul's Cyclone (invulnerable over 2.0s strictly inside 2.5s cyclone -> 56.6 HP):
    s.set_hp(d, 100);
    s.hero(d).use_item_on(ItemId::CYCLONE, d).until_cast();
    let hp_cy = s.observe(d).hp;
    s.advance(2.s());
    (s.observe(d).hp - hp_cy).assert_in(Interval::data(
        "Pixie Dust Eul's Cyclone +100% HP regen over 2s",
        55..=59,
    ));
    s.advance(700.ms());

    // 5. Broken (0% amp over 4.0s):
    s.set_hp(d, 100);
    s.set_mana(d, 100);
    s.hero(d).break_passives(4.5.s());
    let hp_br = s.observe(d).hp;
    s.advance(4.s());
    (s.observe(d).hp - hp_br).assert_in(Interval::data(
        "Pixie Dust Broken 0% HP regen over 4s",
        55..=59,
    ));
    s.observe(d).mana.assert_in(Interval::data(
        "Pixie Dust Broken 0% mana regen over 4s",
        121..=126,
    ));
}
