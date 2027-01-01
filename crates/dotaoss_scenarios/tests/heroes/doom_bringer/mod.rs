//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Doom (`npc_dota_hero_doom_bringer`).

mod dotaoss_only;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use std::time::Duration;

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

const DIRE_FOUNTAIN: Vec2 = Vec2::from_ints(16368, 15808);

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), Stat Talents, and Lvl? Pain Innate
// =============================================================================

#[test]
fn doom_base_stats_growth_l10r_mr_and_l20l_damage() {
    // Doom 7.42a (`build 7029`, Strength):
    // STR 24 (+3.6), AGI 15 (+1.5), INT 15 (+2.1), base armor 1, dmg 32..42 (avg 37 + floor(STR)),
    // MS 290, attack range 175.
    // Verified on live Dota 7029:
    // L1:  HP 680, Mana 255, Armor 3.5, avg dmg 61.
    // L11: HP 1400, Mana 507, Armor 6.0, avg dmg 97 (24 + 10*3.6 = 60 STR; live 96, wrong).
    // L21: HP 2120, Mana 759, Armor 8.5, avg dmg 133 (live 132, wrong), +66 L20L = 199.
    // L30: HP 2760, Mana 975.
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(1),
        Seat::dire(HeroId::LION)
            .east(200)
            .item("item_dagon")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(doom).max_hp.assert_eq(680);
    s.observe(doom).max_mana.assert_eq(255);
    s.observe(doom).move_speed.assert_eq(fx(290));
    s.observe(doom).armor.assert_in(Interval::data(
        "L1 Doom armor 1 + 15/6 = 3.5",
        Fixed::from_ratio(349, 100)..=Fixed::from_ratio(351, 100),
    ));
    s.observe(doom).attack_damage.assert_eq(61);

    // Attack range 175 (+48 hull = 223): attacks Lion at 200u without walking!
    s.hero(doom).attack(foe).until_hit_on(foe);
    s.hero(doom).hold();
    s.observe(doom).pos.assert_eq(ARENA_WEST);
    s.observe(foe).has_effect(Ef::LVL_PAIN_DEBUFF).assert_true();

    // L11 + L10R (+10% MR)
    s.hero(doom).level(11);
    s.advance(100.ms());
    s.observe(doom).max_hp.assert_eq(1400);
    s.observe(doom).max_mana.assert_eq(507);
    s.observe(doom).armor.assert_eq(fx(6));
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 59.9999886 and loses the
    // point (live 96). The exact decimal is whole: 97.
    s.observe(doom).attack_damage.assert_eq(97);

    let m0 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", doom).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, doom).assert_in(Interval::data(
        "Bare L11 Doom Dagon dmg (400 * 0.705 = 282)",
        279..=285,
    ));
    s.hero(doom)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", doom).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, doom).assert_in(Interval::data(
        "L10R +10% MR Doom Dagon dmg (400 * 0.6345 = 253.8)",
        251..=257,
    ));

    // L21 + L20L (+66 attack damage -> 133 + 66 = 199)
    s.hero(doom).level(21);
    s.advance(100.ms());
    s.observe(doom).max_hp.assert_eq(2120);
    s.observe(doom).max_mana.assert_eq(759);
    s.observe(doom).armor.assert_in(Interval::data(
        "L21 Doom armor 1 + 45/6 = 8.5",
        Fixed::from_ratio(849, 100)..=Fixed::from_ratio(851, 100),
    ));
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 95.9999771 and loses the
    // point (live 132). The exact decimal is whole: 133.
    s.observe(doom).attack_damage.assert_eq(133);
    s.hero(doom).talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(doom).attack_damage.assert_eq(199);

    // L30
    s.hero(doom).level(30);
    s.advance(100.ms());
    s.observe(doom).max_hp.assert_eq(2760);
    s.observe(doom).max_mana.assert_eq(975);
}

#[test]
fn doom_lvl_pain_innate_level_is_1() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines:
    s.observe(doom).max_hp.assert_eq(680);
    // Live Dota 7029: innate level = 1; dotaoss reports 0.
    s.observe(doom).ability(Ab::LVL_PAIN).level.assert_eq(1);
}

#[test]
fn lvl_pain_magical_mr_scaling_l6_66pct_boost_no_refresh_and_ally_damage_excluded() {
    // Verified on live Dota 7029:
    // 1. Lvl? Pain burst is Magical (mitigated by MR: ~77 on 27.6% MR bare L5 vs ~50 on Pipe+Pipe L5).
    // 2. Does NOT refresh duration on a second attack (expires 2.5s after first hit).
    // 3. Multiple-of-6 level (L6) boosts burst damage by +66% (10% -> 16.6%) and splashes within 66u (+24 hull = 90u).
    // 4. Accumulates ONLY Doom's own damage (ally 1000 Pure does NOT increase burst!).
    let (mut s, [doom, ally, foe_l5, foe_l6, near_close]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(12),
        Seat::rad(HeroId::LION).offset(-120, -140).level(6),
        Seat::dire(HeroId::SVEN)
            .offset(160, -120)
            .level(5)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(160, 120)
            .level(6)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(232, 120) // 72u east of foe_l6 (< 66+24=90)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. foe_l5 taking 500 Pure from Doom + 500 Pure from Ally -> ONLY Doom's ~565 counts (~41..45 Magical)!
    let m1 = s.checkpoint();
    s.hero(doom).attack(foe_l5).until_hit_on(foe_l5);
    s.hero(doom).hold();
    s.hero(doom).hit(foe_l5, 500, DamageKind::Pure);
    s.hero(ally).hit(foe_l5, 500, DamageKind::Pure);
    s.advance(2.7.s());
    s.observe_damage_since(m1, foe_l5)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "Lvl? Pain bare L5 Doom-only 500 Pure, ally's 500 excluded (dotaoss 42 / live 48..50: lvl_pain_counts_the_triggering_attack_once_at_dealt_damage)",
            42..=50,
        ));

    // 2. Same foe_l5 equipped with two Pipes (~58% MR) taking 1000 Pure from Doom -> ~46..50 Magical!
    s.hero(foe_l5)
        .item("item_pipe")
        .item("item_pipe")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(doom).attack(foe_l5).until_hit_on(foe_l5);
    s.hero(doom).hold();
    s.hero(doom).hit(foe_l5, 1000, DamageKind::Pure);
    s.advance(2.7.s());
    s.observe_damage_since(m2, foe_l5)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "Lvl? Pain Pipe+Pipe L5 10% Magical (dotaoss 46 / live 50..51: lvl_pain_counts_the_triggering_attack_once_at_dealt_damage)",
            46..=51,
        ));

    // 3. L6 (+66% damage), no refresh on 2nd attack at t=1.5s, splashes near_close at 72u!
    let m6 = s.checkpoint();
    s.hero(doom).attack(foe_l6).until_hit_on(foe_l6);
    s.hero(doom).hold();
    s.hero(doom).hit(foe_l6, 1000, DamageKind::Pure);
    s.advance(1.5.s());
    s.hero(doom).attack(foe_l6).until_hit_on(foe_l6);
    s.hero(doom).hold();
    s.advance(1.2.s()); // t=2.7s from hit #1 -> expired (not refreshed!)
    s.observe(foe_l6)
        .has_effect(Ef::LVL_PAIN_DEBUFF)
        .assert_false();
    // Live Dota 7029 double-counts the triggering attack at pre-mitigation damage (registered as
    // Valve quirk `dota-742a-7029-lvl-pain-double-counts-trigger-attack`; `dotaoss`'s intended
    // single-counted dealt damage is verified by
    // `lvl_pain_counts_the_triggering_attack_once_at_dealt_damage`).
    s.observe_damage_since(m6, foe_l6)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "Lvl? Pain L6 +66% boosted Magical burst (dotaoss 129 / live 137..141)",
            129..=143,
        ));
    s.observe_damage_since(m6, near_close)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "Lvl? Pain L6 66u spread splashes near_close at 72u (dotaoss 120 / live 127..131)",
            120..=131,
        ));
}

#[test]
fn lvl_pain_l6_does_not_scale_spread_radius() {
    // Live Dota 7029: L6 multiple-of-6 multiplies Lvl? Pain DAMAGE by +66% (10% -> 16.6%),
    // but keeps `spread_radius` at 66u (+24 hull = 90u): `near_close` at 72u takes ~131 splash,
    // while `near_far` at 105u takes `0`!
    // dotaoss (`doom_bringer.rs:514`) scales `spread_radius` by `1.66` (`66 -> 110 + 24 = 134`)
    // and splashes `near_far` at 105u for ~131 damage!
    let (mut s, [doom, foe_l6, near_close, near_far]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(12),
        Seat::dire(HeroId::PUDGE)
            .east(160)
            .level(6)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(232) // 72u east of foe_l6 (< 66+24=90) -> control: splashed in both engines!
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(160, 105) // 105u north of foe_l6 (> 90 bare, < 134 dotaoss scaled)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(doom).attack(foe_l6).until_hit_on(foe_l6);
    s.hero(doom).hold();
    s.hero(doom).hit(foe_l6, 1000, DamageKind::Pure);
    s.advance(2.7.s());

    // In-test control passing in both engines: near_close at 72u gets splashed!
    s.observe_damage_since(m, near_close)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "Control: L6 Lvl? Pain splashes near_close at 72u (dotaoss 124 / live 132..136: lvl_pain_counts_the_triggering_attack_once_at_dealt_damage)",
            124..=136,
        ));
    // Live Dota 7029: near_far at 105u takes 0 (spread_radius stays 66u); dotaoss deals ~125!
    s.observe_damage_since(m, near_far)
        .by_ability(Ab::LVL_PAIN)
        .assert_eq(0);
}

#[test]
fn lvl_pain_debuff_is_undispellable() {
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(12),
        Seat::dire(HeroId::SVEN)
            .east(160)
            .level(6)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines: Doom attack applies Lvl? Pain!
    s.hero(doom).attack(foe).until_hit_on(foe);
    s.hero(doom).hold();
    s.observe(foe).has_effect(Ef::LVL_PAIN_DEBUFF).assert_true();

    // Live Dota 7029: a Strong Dispel does NOT remove Lvl? Pain.
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::LVL_PAIN_DEBUFF).assert_true();
}

#[test]
fn lvl_pain_break_bkb_gleipnir_and_death_persist() {
    let (mut s, [doom, foe, near_l5, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(12),
        Seat::dire(HeroId::SVEN)
            .offset(160, -100)
            .level(5)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(265, -100) // 105u from foe: misses bare 66+24=90, hits Gleipnir 126+24=150!
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(160, 100)
            .level(6)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Break prevents applying Lvl? Pain!
    s.hero(doom).break_passives(2.s());
    s.advance(100.ms());
    s.observe(doom).broken.assert_true();
    s.hero(doom).attack(foe).until_hit_on(foe);
    s.hero(doom).hold();
    s.observe(foe)
        .has_effect(Ef::LVL_PAIN_DEBUFF)
        .assert_false();

    // 2. Gleipnir widens L5 spread_radius (66 -> 126 + 24 = 150 > 105), BKB attaches, and Doom death still detonates!
    s.advance(2.2.s());
    s.hero(doom).item("item_gungir");
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(doom).attack(bkb_foe).until_hit_on(bkb_foe);
    s.hero(doom).hold();
    s.observe(bkb_foe)
        .has_effect(Ef::LVL_PAIN_DEBUFF)
        .assert_true();
    s.hero(doom).attack(foe).until_hit_on(foe);
    s.hero(doom).hold();
    s.hero(doom).hit(foe, 400, DamageKind::Pure);
    s.hero(doom).suicide();
    s.advance(2.7.s());
    s.observe(foe)
        .has_effect(Ef::LVL_PAIN_DEBUFF)
        .assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "L5 Lvl? Pain detonates after Doom death (dotaoss 34 / live 40..42: lvl_pain_counts_the_triggering_attack_once_at_dealt_damage)",
            34..=42,
        ));
    s.observe_damage_since(m, near_l5)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "Gleipnir L5 Lvl? Pain splashes near_l5 at 105u (dotaoss 34 / live 39..42)",
            34..=42,
        ));
}

// =============================================================================
// Section B: Q — Devour (`doom_bringer_devour`)
// =============================================================================

#[test]
fn devour_ranks_level_cap_helm_protection_and_digestion_duration() {
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .skills(&[(Ab::DEVOUR, 1)]),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item("item_helm_of_the_dominator"),
    ])
    .passive()
    .build();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_offset(160, -100));
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_offset(160, 100));
    for u in [centaur, kobold] {
        s.unit(u).hold();
    }
    s.advance(100.ms());

    // 1. R1 Devour (cap 4) refuses level-5 Centaur Khan!
    s.hero(doom)
        .try_cast_on(Ab::DEVOUR, centaur)
        .allow_rejected();
    s.advance(500.ms());
    s.observe_unit(centaur).alive.assert_true();
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_eq(Duration::ZERO);

    // 2. Helm-dominated enemy creep cannot be devoured! Kill kobold cleanly afterward so it won't auto-attack Doom!
    s.hero(foe)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast();
    s.advance(200.ms());
    s.hero(doom)
        .try_cast_on(Ab::DEVOUR, kobold)
        .allow_rejected();
    s.advance(500.ms());
    s.observe_unit(kobold).alive.assert_true();
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.hero(doom).hit(kobold, 2000, DamageKind::Pure);
    s.advance(100.ms());

    // 3. Level Devour to R4 (cap 6): devours Centaur Khan, steals War Stomp L1, spends 66 mana, 66s CD!
    s.hero(doom)
        .learn(Ab::DEVOUR, 3)
        .set_vitals(None, Some(200));
    s.advance(100.ms());
    let stomp = NeutralAbility::WarStomp.id();
    s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
    s.observe(doom)
        .mana
        .assert_in(Interval::data("Devour 66 mana", 133..=137));
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_in(Interval::data("Devour 66s CD", 65.s()..=66.s()));
    s.observe_unit(centaur).alive.assert_false();
    s.observe(doom).has_effect(Ef::DEVOUR).assert_true();
    s.observe(doom).ability(stomp).level.assert_eq(1);

    // 4. Devour digestion lasts 66s (`Ef::DEVOUR` still active at +64s, gone at +67s)!
    s.advance(64.s());
    s.observe(doom).has_effect(Ef::DEVOUR).assert_true();
    s.advance(3.s());
    s.observe(doom).has_effect(Ef::DEVOUR).assert_false();
}

#[test]
fn devour_shard_two_charges_ancient_and_ordinary_level_cap() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .skills(&[(Ab::DEVOUR, 1)])
            .shard(),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_offset(140, -140));
    let dragon = s.spawn_demo_neutral_at(doom, NeutralKind::BlackDragon, arena_offset(-140, 140));
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_offset(-140, -140));
    for u in [centaur, dragon, kobold] {
        s.unit(u).hold();
    }
    s.advance(100.ms());

    // 1. R1 + Shard STILL refuses L5 Centaur Khan!
    s.hero(doom)
        .try_cast_on(Ab::DEVOUR, centaur)
        .allow_rejected();
    s.advance(500.ms());
    s.observe_unit(centaur).alive.assert_true();

    // 2. R1 + Shard CAN devour Ancient Black Dragon AND immediately devour Kobold (2 charges, 0s CD)!
    s.hero(doom).cast_on(Ab::DEVOUR, dragon).until_cast();
    s.observe_unit(dragon).alive.assert_false();
    s.hero(doom).cast_on(Ab::DEVOUR, kobold).until_cast();
    s.observe_unit(kobold).alive.assert_false();
}

#[test]
fn devour_shard_stolen_war_stomp_40pct_amp_and_15pct_aoe() {
    // Compare bare R4 Devour War Stomp (25 * 0.73 = 18.25 -> 19) vs Shard (+40% amp -> 26, +15% AoE 250 -> 287.5)!
    let (mut s, [doom, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .skills(&[(Ab::DEVOUR, 4)]),
        Seat::dire(HeroId::SVEN).east(180).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(0, 270) // inside Shard +15% AoE (287.5)!
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_offset(140, -140));
    s.unit(centaur).hold();
    s.advance(100.ms());

    let stomp = NeutralAbility::WarStomp.id();
    s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
    let m0 = s.checkpoint();
    s.hero(doom).cast(stomp).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m0, foe)
        .by_ability(stomp)
        .assert_in(Interval::data(
            "Bare stolen L1 War Stomp dmg (25 * 0.73 = 18.25)",
            17..=21,
        ));

    s.advance(2.5.s());
    s.hero(doom).shard().refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(doom).cast(stomp).until_cast();
    s.advance(200.ms());
    s.observe(edge_foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(stomp)
        .assert_in(Interval::data(
            "Shard +40% stolen L1 War Stomp dmg (25 * 1.40 * 0.73 = 25.55)",
            24..=28,
        ));
}

/// Known Dota 7.42a bug: Doom fails to auto-level already-devoured neutral creep abilities at
/// 15:00 and 30:00 in Dota 7.42a. `DotaOSS` enforces the intended Patch 7.35 auto-level rule.
#[test]
fn dota_bug_doom_devoured_neutral_abilities_auto_level() {
    let (mut s, [doom, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .skills(&[(Ab::DEVOUR, 4)]),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-doom-devour-neutral-autolevel",
        "Doom already-devoured neutral abilities auto-level at 15:00/30:00 (Dota 7.42a fails to upgrade)",
    )
    .build();
    s.start_game();
    let stomp = NeutralAbility::WarStomp.id();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    s.unit(centaur).hold();
    s.advance(100.ms());
    s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
    s.observe(doom).ability(stomp).level.assert_eq(1);

    for (time_s, expected_lvl) in [(15 * 60 + 5, 2u8), (30 * 60 + 5, 3u8)] {
        s.set_game_time(time_s);
        s.advance(1.s());
        s.observe(doom).ability(stomp).level.assert_eq(expected_lvl);
    }
}

// =============================================================================
// Section C: W — Scorched Earth (`doom_bringer_scorched_earth`)
// =============================================================================

#[test]
fn scorched_earth_ranks_ms_l15r_duration_and_undispellable() {
    // Note: in Dota 7.42a (`build 7029`), Valve's Scorched Earth damage pulse is bugged to 0 on
    // enemies (tracked by `scorched_earth_damages_enemy_heroes_in_its_radius`).
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(25),
        Seat::dire(HeroId::SVEN).east(1400),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1: 60 mana, 45s CD, +7% MS (310.3), undispellable, expires after 10s!
    s.hero(doom)
        .learn(Ab::SCORCHED_EARTH, 1)
        .set_vitals(None, Some(200));
    s.advance(100.ms());
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.observe(doom)
        .mana
        .assert_in(Interval::data("R1 Scorched Earth 60 mana", 139..=144));
    s.observe(doom)
        .ability(Ab::SCORCHED_EARTH)
        .cooldown
        .assert_in(Interval::data("R1 Scorched Earth 45s CD", 44.s()..=45.s()));
    s.observe(doom).move_speed.assert_in(Interval::data(
        "R1 Scorched Earth +7% MS (290 * 1.07 = 310.3)",
        fx(309)..=fx(312),
    ));
    s.hero(doom).dispel(true, false);
    s.advance(100.ms());
    s.observe(doom).has_effect(Ef::SCORCHED_EARTH).assert_true();

    s.advance(10.2.s());
    s.observe(doom)
        .has_effect(Ef::SCORCHED_EARTH)
        .assert_false();

    // R4 + L15R (+17% MS = 339.3), 90 mana, 36s CD!
    s.hero(doom)
        .learn(Ab::SCORCHED_EARTH, 3)
        .talent(TalentSlot::of::<3>()) // L15R +7% MS -> 17%
        .refresh_hero(true, true);
    s.hero(doom).set_vitals(None, Some(200));
    s.advance(100.ms());
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.observe(doom)
        .mana
        .assert_in(Interval::data("R4 Scorched Earth 90 mana", 109..=114));
    s.observe(doom)
        .ability(Ab::SCORCHED_EARTH)
        .cooldown
        .assert_in(Interval::data("R4 Scorched Earth 36s CD", 35.s()..=36.s()));
    s.observe(doom).move_speed.assert_in(Interval::data(
        "R4 + L15R Scorched Earth +17% MS (290 * 1.17 = 339.3)",
        fx(338)..=fx(341),
    ));
}

#[test]
fn scorched_earth_l25l_talent_activates_permanently_on_learn() {
    // Live Dota 7029: learning L25L (`TalentSlot::of::<6>()` = `special_bonus_unique_doom_11`) immediately
    // activates `modifier_doom_bringer_scorched_earth_effect` permanently without needing a cast!
    // dotaoss (`doom_bringer.rs:285`) keeps Scorched Earth inactive (`false`) until manually cast!
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(25)
            .skills(&[(Ab::SCORCHED_EARTH, 4)]),
        Seat::dire(HeroId::SVEN).east(1400),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines: Scorched Earth is inactive before learning L25L!
    s.observe(doom)
        .has_effect(Ef::SCORCHED_EARTH)
        .assert_false();

    // Learn L25L without casting: live Dota 7029 auto-activates (`true`), dotaoss stays `false`!
    s.hero(doom).talent(TalentSlot::of::<6>());
    s.advance(200.ms());
    s.observe(doom).has_effect(Ef::SCORCHED_EARTH).assert_true();
    s.observe(doom).move_speed.assert_in(Interval::data(
        "Auto-active R4 Scorched Earth +10% MS (290 * 1.10 = 319)",
        fx(317)..=fx(321),
    ));
}

/// Live Dota 7.42a (`build 7029`, player-controlled hero): Scorched Earth deals 20/30/40/50 DPS
/// to enemy heroes standing inside its radius (2 pulses on Sven = 2 * 50 * 0.73 = 73).
#[test]
fn scorched_earth_damages_enemy_heroes_in_its_radius() {
    let (mut s, [doom, sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .skills(&[(Ab::SCORCHED_EARTH, 4)]),
        Seat::dire(HeroId::SVEN).east(130).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.advance(2.3.s());
    s.observe(doom)
        .ability(Ab::SCORCHED_EARTH)
        .cooldown
        .assert_in(Interval::data(
            "R4 Scorched Earth 36s CD - 2.3s",
            33.6.s()..=33.8.s(),
        ));

    s.observe_damage_since(m, sven)
        .by_ability(Ab::SCORCHED_EARTH)
        .assert_in(Interval::data(
            "R4 Scorched Earth 2 pulses on Sven (2 * 50 * 0.73 = 73)",
            70..=78,
        ));
}

// =============================================================================
// Section D: E — Infernal Blade (`doom_bringer_infernal_blade`)
// =============================================================================

#[test]
fn infernal_blade_max_hp_burn_is_not_truncated_to_whole_damage() {
    let (mut s, [doom, sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(15)
            .skills(&[(Ab::INFERNAL_BLADE, 4)]),
        Seat::dire(HeroId::SVEN).east(150).item(ItemId::HEART), // 1480 max HP
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(sven).max_hp.assert_eq(1480);
    let m = s.checkpoint();
    s.hero(doom).cast_on(Ab::INFERNAL_BLADE, sven).until_cast();
    s.hero(doom).hold();
    s.observe(sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_true();
    s.advance(4.8.s());
    s.observe(sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_false();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::INFERNAL_BLADE)
        .assert_in(Interval::data(
            "4 * (66 + 4.25% * 1480 = 128.9) * 0.738 (Sven MR) = 380.5",
            379..=381,
        ));
}

#[test]
fn infernal_blade_ranks_talents_timeline_dispel_bkb_soul_ring_and_tp_interrupt() {
    let (mut s, [doom, sven, wr, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(15)
            .skills(&[(Ab::INFERNAL_BLADE, 4)])
            .item("item_soul_ring"),
        Seat::dire(HeroId::SVEN).east(150).item(ItemId::HEART), // 1480 max HP!
        Seat::dire(HeroId::WINDRUNNER)
            .offset(150, -140)
            .level(7)
            .skills(&[(Ab::WINDRUN, 4)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(150, 140)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Soul Ring (+170 temp mana) + autocast Infernal Blade spends 35 from Soul Ring first!
    //    Timeline: 0 burn dmg at +0.2s, 4 pulses = ~380 at +4.4s, ministun interrupts TP Scroll!
    s.hero(sven).refresh_hero(true, true);
    s.hero(doom).toggle_auto(Ab::INFERNAL_BLADE);
    s.hero(doom).use_item("item_soul_ring").until_cast();
    s.hero(sven)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(200.ms());
    let m0 = s.checkpoint();
    s.hero(doom).attack(sven).until_hit_on(sven);
    s.hero(doom).hold();
    s.observe(sven).stunned.assert_true();
    s.observe(sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_true();
    s.observe(doom)
        .ability(Ab::INFERNAL_BLADE)
        .cooldown
        .assert_in(Interval::data("R4 Infernal Blade 4s CD", 3.2.s()..=4.0.s()));
    s.advance(0.2.s());
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::INFERNAL_BLADE)
        .assert_eq(0);
    s.advance(4.2.s());
    s.observe(sven).pos.assert_eq(arena_east(150));
    s.observe(sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_false();
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::INFERNAL_BLADE)
        .assert_in(Interval::data(
            "R4 Infernal Blade full 4s burn on 1480 HP Sven (dotaoss 376 / live 380: infernal_blade_max_hp_burn_is_not_truncated_to_whole_damage)",
            376..=380,
        ));
    s.advance(6.5.s());
    s.observe(doom).max_mana.assert_eq(603);
    s.observe(doom).mana.assert_eq(603);

    // 2. L10L (+0.2s ministun -> 0.86s) + L15L (+1.5% max HP -> 5.75% = 151.1/s -> 110.3/s) + Basic dispel!
    s.hero(doom)
        .toggle_auto(Ab::INFERNAL_BLADE)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.advance(100.ms());
    let m15 = s.checkpoint();
    s.hero(doom).cast_on(Ab::INFERNAL_BLADE, sven).until_cast();
    s.hero(doom).hold();
    s.advance(0.72.s());
    s.observe(sven).stunned.assert_true();
    s.advance(0.45.s());
    s.observe(sven).stunned.assert_false();
    s.observe_damage_since(m15, sven)
        .by_ability(Ab::INFERNAL_BLADE)
        .assert_in(Interval::data(
            "R4 + L15L Infernal Blade 1st burn tick (151.1 * 0.73 = 110.3)",
            107..=114,
        ));
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_false();

    // 3. Windrun 100% evasion: missed Infernal Blade does not stun or burn!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(doom).refresh_hero(true, true);
    s.hero(doom).cast_on(Ab::INFERNAL_BLADE, wr);
    s.advance(1.0.s());
    s.hero(doom).hold();
    s.observe(wr).stunned.assert_false();
    s.observe(wr)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_false();

    // 4. Dormant ministun activates when short spell_immune(0.9s) expires!
    //    Place Doom right beside bkb_foe so no walk time eats immunity before impact!
    s.hero(doom)
        .at(arena_offset(50, 140))
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bkb_foe).spell_immune(0.85.s());
    s.hero(doom)
        .cast_on(Ab::INFERNAL_BLADE, bkb_foe)
        .until_cast();
    s.hero(doom).hold();
    // Right after impact (~0.45s): immunity still active -> NOT stunned!
    s.observe(bkb_foe).stunned.assert_false();
    // Immunity expires at 0.85s -> remaining ministun wakes up -> stunned at +0.55s!
    s.advance(0.55.s());
    s.observe(bkb_foe).stunned.assert_true();
}

// =============================================================================
// Section E: R — Doom (`doom_bringer_doom`)
// =============================================================================

#[test]
fn doom_ult_ranks_timeline_basic_dispel_bkb_antiheal_l20r_l25r_and_death_persist() {
    let (mut s, [doom, foe, lich]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(25)
            .skills(&[(Ab::DOOM, 3)]),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .item("item_black_king_bar")
            .item("item_sange_and_yasha")
            .item("item_mekansm")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LICH)
            .offset(260, -140)
            .level(7)
            .skills(&[(Ab::FROST_SHIELD, 4)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(doom)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>()); // L20R -10s CD (110s), L25R Mute!
    s.advance(100.ms());

    s.hero(lich).cast_on(Ab::FROST_SHIELD, foe).until_cast();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).set_vitals(Some(800), None);
    s.hero(doom).set_vitals(None, Some(300));
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_true();

    let m = s.checkpoint();
    s.hero(doom).cast_on(Ab::DOOM, foe).until_cast();
    s.observe(doom)
        .mana
        .assert_in(Interval::data("R3 Doom 250 mana", 49..=55));
    s.observe(doom)
        .ability(Ab::DOOM)
        .cooldown
        .assert_in(Interval::data("R3 + L20R Doom 110s CD", 109.s()..=110.s()));
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
    s.observe(foe)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();
    s.observe(foe).silenced.assert_true();
    s.observe(foe).muted.assert_true();

    s.advance(0.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DOOM)
        .assert_in(Interval::data(
            "R3 Doom t=0 immediate tick = 66 Pure",
            64..=68,
        ));
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
    let hp_pre = s.observe(foe).hp;
    s.advance(2.9.s());
    (s.observe(foe).hp - hp_pre).assert_in(Interval::data(
        "Doom blocks all regen + deals 3 Pure ticks (-198 HP)",
        -210..=-185,
    ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DOOM)
        .assert_in(Interval::data(
            "R3 Doom 4 ticks at +3.2s (4 * 66 = 264 Pure)",
            260..=268,
        ));

    // Doom debuff persists after Doom dies!
    s.hero(doom).suicide();
    s.advance(1.0.s());
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
}

#[test]
fn doom_ult_rank_sweep_mana_cd_dps_and_does_not_interrupt_tp() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana: 150 / 200 / 250, CD: 140 / 130 / 120s, Pure DPS: 22 / 44 / 66 (immediate t=0 tick!).
    // Casting Doom does NOT interrupt an active TP Scroll channel!
    let (mut s, [doom, foe, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).offset(260, 140).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for (mana_cost, cd_s, dps) in [(150, 140u64, 22), (200, 130, 44), (250, 120, 66)] {
        s.hero(doom).learn(Ab::DOOM, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.hero(doom).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(doom).cast_on(Ab::DOOM, foe).until_cast();
        s.observe(doom).mana.assert_in(Interval::data(
            "Doom mana cost",
            (300 - mana_cost)..=(300 - mana_cost + 5),
        ));
        s.observe(doom)
            .ability(Ab::DOOM)
            .cooldown
            .assert_in(Interval::data(
                "Doom CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(0.2.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DOOM)
            .assert_in(Interval::data(
                "Doom t=0 immediate Pure tick",
                (dps - 1)..=(dps + 2),
            ));
        // Wait out Doom duration (12 / 14 / 16s) before next rank? Use separate check for R1/R2 by waiting 16.5s!
        if dps < 66 {
            s.advance(15.0.s());
        }
    }

    // TP Scroll: casting Doom does NOT interrupt TP Scroll channel (tp_foe arrives at Dire Fountain)!
    s.hero(doom).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.5.s());
    s.hero(doom).cast_on(Ab::DOOM, tp_foe).until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        DIRE_FOUNTAIN,
        Interval::data(
            "Doom does not interrupt TP Scroll channel (teleports to Dire Fountain)",
            fx(0)..=fx(1500),
        ),
    );
}

#[test]
fn doom_ult_target_is_not_deniable_below_25pct_hp() {
    // Live Dota 7029 (`7.42a`):
    // - Positive control: an ally afflicted by Venomous Gale at 16% HP IS deniable by allied attacks (~75+ dmg).
    // - Bug: an ally afflicted by Doom at 16% HP (320u away from Venomous Gale, verified unslowed
    //   at 325 MS) is NOT deniable in live Dota 7029 (0 ally attack dmg; only 1..2 R1 Doom ticks =
    //   22..44 dmg), whereas dotaoss (`doom_deny_pct`) allows ally deny (~100+ dmg)!
    let (mut s, [doom, veno, doom_foe, gale_foe, ally_denier]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .offset(0, -160)
            .level(18)
            .skills(&[(Ab::DOOM, 1)]),
        Seat::rad(HeroId::VENOMANCER)
            .offset(0, 160)
            .level(7)
            .skills(&[(Ab::VENOMOUS_GALE, 1)]),
        Seat::dire(HeroId::SVEN)
            .offset(260, -160)
            .item(ItemId::HEART), // 1480 max HP; 320u from Gale line (> 125+24 radius)
        Seat::dire(HeroId::PUDGE)
            .offset(260, 160)
            .item(ItemId::HEART), // 1500 max HP
        Seat::dire(HeroId::AXE).offset(370, 160).item(ItemId::HEART), // 96..100 attack dmg
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(doom).cast_on(Ab::DOOM, doom_foe).until_cast();
    s.hero(veno)
        .cast_on(Ab::VENOMOUS_GALE, arena_offset(260, 160))
        .until_cast();
    s.advance(0.6.s());
    s.hero(doom).at(arena_offset(-300, -160)).hold();
    s.hero(veno).at(arena_offset(-300, 160)).hold();

    // Positive control passing in both engines: Venomous Gale'd ally at 16% HP IS denied by ally_denier.
    s.hero(gale_foe).set_vitals(Some(240), None);
    s.advance(100.ms());
    let mg = s.checkpoint();
    s.hero(ally_denier).attack(gale_foe);
    s.advance(1.0.s());
    s.hero(ally_denier).hold();
    s.observe_damage_since(mg, gale_foe)
        .assert_in(Interval::data(
            "Axe deny attack lands on the Gale'd ally (dotaoss 86 / live 75, attack roll)",
            70..=90,
        ));

    // Move ally_denier beside doom_foe; verify doom_foe was NOT clipped by Gale (full 325 MS).
    s.hero(ally_denier).at(arena_offset(370, -160)).hold();
    s.observe(doom_foe).move_speed.assert_eq(fx(325));
    s.hero(doom_foe).set_vitals(Some(240), None);
    s.advance(100.ms());
    let md = s.checkpoint();
    s.hero(ally_denier).attack(doom_foe);
    s.advance(1.0.s());
    s.hero(ally_denier).hold();
    s.observe_damage_since(md, doom_foe)
        .assert_in(Interval::data(
            "Doomed ally <25% HP is not deniable in live Dota 7029 (only 1..2 R1 Doom ticks = 22..44)",
            22..=44,
        ));
}

#[test]
fn doom_scepter_break_aura_self_cast_gleipnir_linkens_and_lotus() {
    let (mut s, [doom, ally, foe, aura_foe, linkens_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .skills(&[(Ab::DOOM, 3)]),
        Seat::rad(HeroId::LION).offset(-140, 0).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(220)
            .item("item_lotus_orb")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(605) // 385u from east(220): outside 350+24=374 bare Scepter, inside 410+24=434 Gleipnir!
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(220, 140)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(doom).try_cast_on(Ab::DOOM, doom).allow_rejected();
    s.hero(doom).try_cast_on(Ab::DOOM, ally).allow_rejected();
    s.advance(150.ms());
    s.observe(doom)
        .ability(Ab::DOOM)
        .cooldown
        .assert_eq(Duration::ZERO);

    s.hero(doom).cast_on(Ab::DOOM, linkens_foe).until_cast();
    s.advance(100.ms());
    s.observe(linkens_foe).has_effect(Ef::DOOM).assert_false();
    s.observe(linkens_foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD - 0.1s",
            13.8.s()..=13.9.s(),
        ));

    s.hero(doom).scepter().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(doom).cast_on(Ab::DOOM, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
    s.observe(foe).broken.assert_true();
    s.observe(doom).has_effect(Ef::DOOM).assert_true();
    s.observe(aura_foe).has_effect(Ef::DOOM).assert_false();

    s.advance(16.5.s());
    s.hero(doom).item("item_gungir").refresh_hero(true, true);
    s.hero(doom).try_cast_on(Ab::DOOM, ally).allow_rejected();
    s.advance(100.ms());
    s.observe(doom)
        .ability(Ab::DOOM)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.hero(doom).cast_on(Ab::DOOM, doom).until_cast();
    s.advance(200.ms());
    s.observe(doom).has_effect(Ef::DOOM_AURA_SELF).assert_true();
    s.observe(doom).silenced.assert_false();
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
    s.observe(foe).broken.assert_true();

    s.hero(doom).at(arena_offset(220, -100));
    s.advance(300.ms());
    s.observe(aura_foe).has_effect(Ef::DOOM).assert_true();
}

/// Lvl? Pain records dealt damage once — live Dota 7.42a (build 7029) is WRONG here and counts
/// the triggering attack a second time at pre-mitigation damage (~58 burst instead of ~25..26).
///
/// Confirmed Valve quirk (`DEC-05` keep-clean, registered in `tools/valve_quirks.tsv`): `dotaoss`
/// enforces the clean intended rule (`10% * dealt_damage`), and the final burst check carries
/// `expect_dota_bug` metadata so live Dota 7029 classifies as `xfail`.
#[test]
fn lvl_pain_counts_the_triggering_attack_once_at_dealt_damage() {
    // Doom L12 + Rapier rolls 445..455 and hits Sven (4.47 armor, x0.7886) for 351..359.
    // Intended clean rule (dotaoss): 10% * (351..359 dealt) * 0.7225 (27.75% MR) = 25.4..25.9.
    // Live Dota 7029 bug: adds pre-mitigation 445..455 on top of dealt damage -> 57.5..58.8.
    let (mut s, [doom, sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(12)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::SVEN)
            .east(160)
            .level(5)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(doom).attack(sven).until_hit_on(sven);
    s.hero(doom).hold();
    s.observe_damage_since(m, sven).assert_in(Interval::data(
        "Rapier Doom attack 445..455 (-16 on 50% melee block) * 0.7886 = 338..359",
        338..=359,
    ));
    s.observe(sven)
        .has_effect(Ef::LVL_PAIN_DEBUFF)
        .assert_true();
    s.advance(2.7.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::LVL_PAIN)
        .expect_dota_bug(
            "dota-742a-7029-lvl-pain-double-counts-trigger-attack",
            "live Dota 7029 adds the triggering attack's pre-mitigation damage on top of dealt damage (~58 vs 25..26)",
        )
        .assert_in(Interval::data(
            "10% * (351..359 dealt) * 0.7225 = 25.4..25.9",
            25..=26,
        ));
}

#[test]
fn scepter_doom_lets_go_of_an_enemy_who_leaves_its_reach() {
    // Dota 7029: the aura renews a Doom of 0.05 s, so whoever leaves it is free at once and takes
    // no second hit. Here it lays one of 1.07 s: he is silenced and broken for the rest of it and
    // takes another 66.
    let (mut s, [doom, foe, near]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(25)
            .learn(Ab::DOOM, 3)
            .scepter(),
        Seat::dire(HeroId::AXE).east(250).level(20),
        Seat::dire(HeroId::LINA).east(400).level(20),
    ])
    .passive()
    .build();
    s.hero(doom).cast_on(Ab::DOOM, foe).until_cast();
    s.advance(300.ms());
    // Control: within reach both are doomed.
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
    s.observe(near).has_effect(Ef::DOOM).assert_true();
    s.hero(near).at(arena_east(1100));
    s.advance(200.ms());
    // Control: the one it was cast on still is.
    s.observe(foe).has_effect(Ef::DOOM).assert_true();
    s.observe(near).has_effect(Ef::DOOM).assert_false();
}

#[test]
fn devour_can_consume_enemy_player_summon_eidolon() {
    let (mut s, [doom, enigma]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4),
        Seat::dire(HeroId::ENIGMA)
            .east(300)
            .level(7)
            .learn(Ab::DEMONIC_CONVERSION, 2),
    ])
    .passive()
    .build();

    // Positive control: Doom Devours a normal Dire melee lane creep -> Devour buff appears.
    let creep = s.spawn_demo_melee_creep(doom, dotaoss_proto::Team::Dire, arena_east(150));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(doom).cast_on(Ab::DEVOUR, creep).until_cast();
    s.observe(creep).alive.assert_false();
    s.observe(doom).has_effect(Ef::DEVOUR).assert_true();

    // Test: Enigma summons R2 Eidolons (`npc_dota_eidolon`); Doom Devours an enemy Eidolon!
    s.hero(doom).refresh_hero(true, true);
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(220))
        .until_cast();
    s.advance(200.ms());
    let eidolon = s.summoned(enigma, Ab::DEMONIC_CONVERSION, "npc_dota_eidolon", 0);
    s.unit(eidolon).at(arena_east(150)).hold();
    s.advance(100.ms());
    s.hero(doom).cast_on(Ab::DEVOUR, eidolon).until_cast();
    s.advance(100.ms());
    s.observe(eidolon).alive.assert_false();
}

#[test]
fn infernal_blade_status_resistance_and_aether_lens_range() {
    let (mut s, [doom, bare_sven, sy_sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(15)
            .learn(Ab::INFERNAL_BLADE, 4)
            .item(ItemId::AETHER_LENS),
        Seat::dire(HeroId::SVEN).east(150).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .offset(0, 120)
            .items([ItemId::HEART, ItemId::SANGE_AND_YASHA]),
    ])
    .facing_each_other()
    .passive()
    .build();

    // 1. Control: Infernal Blade burn on bare Sven lasts 4.0s (still active at 3.5s).
    s.hero(doom)
        .cast_on(Ab::INFERNAL_BLADE, bare_sven)
        .until_cast();
    s.hero(doom).hold();
    s.advance(3.5.s());
    s.observe(bare_sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_true();

    // 2. On Sven with Sange & Yasha (16% SR): live Dota 7029 keeps Infernal Blade burn active for
    //    the full 4.0s (still active at 3.55s, gone by 4.35s); dotaoss shortens it to 3.36s!
    s.hero(doom).refresh_hero(true, true);
    s.hero(doom)
        .cast_on(Ab::INFERNAL_BLADE, sy_sven)
        .until_cast();
    s.hero(doom).hold();
    s.advance(3.55.s());
    s.observe(sy_sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_true();
    s.advance(800.ms());
    s.observe(sy_sven)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_false();
}

/// L25L permanent Scorched Earth ("Scorched Earth is Always Active") stays active after Doom
/// respawns; live Dota 7029 strips the modifier on death and forgets to re-apply it on respawn.
#[test]
fn scorched_earth_l25l_stays_active_after_death_and_respawn() {
    let (mut s, [doom, lion]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(25)
            .learn(Ab::SCORCHED_EARTH, 4),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3),
    ])
    .passive()
    .build();

    // Learn L25L permanent Scorched Earth after spawn -> auto-activates cleanly in both engines.
    s.hero(doom).talent(TalentSlot::of::<6>());
    s.advance(200.ms());
    s.observe(doom).has_effect(Ef::SCORCHED_EARTH).assert_true();

    // After death and respawn, permanent Scorched Earth resumes automatically.
    s.hero(doom).set_vitals(Some(10), None);
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, doom).until_cast();
    s.wait_death(doom);
    s.advance(200.ms());
    s.hero(doom).respawn();
    s.advance(300.ms());
    s.observe(doom).alive.assert_true();
    s.observe(doom)
        .has_effect(Ef::SCORCHED_EARTH)
        .expect_dota_bug(
            "dota-742a-7029-doom-l25l-scorched-earth-lost-on-respawn",
            "L25L permanent Scorched Earth resumes on respawn (live 7029 leaves it off until recast)",
        )
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Infernal Blade fixes its burn on the max HP at the hit"]
fn infernal_blade_burns_for_the_max_hp_of_each_beat() {
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .skills(&[(Ab::INFERNAL_BLADE, 4)]),
        Seat::dire(HeroId::SVEN).east(150).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let hit = s.checkpoint();
    s.hero(doom)
        .cast_on(Ab::INFERNAL_BLADE, foe)
        .until_hit_on(foe);
    s.hero(doom).hold();
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(4.4.s());

    s.observe_damage_since(hit, foe)
        .by_ability(Ab::INFERNAL_BLADE)
        .assert_in(Interval::data(
            "4 beats of 66 + 4.25% of the max HP with three Hearts, through Sven's magic resistance",
            560..=575,
        ));
}

#[test]
#[ignore = "pv3 RED: the digestion of Devour is dropped as Doom dies"]
fn devour_digestion_goes_on_after_doom_dies() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .skills(&[(Ab::DEVOUR, 4)]),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_offset(160, 100));
    s.unit(kobold).hold();
    s.advance(100.ms());

    s.hero(doom).cast_on(Ab::DEVOUR, kobold).until_cast();
    s.advance(1.s());
    s.observe(doom).has_effect(Ef::DEVOUR).assert_true();

    s.hero(doom).suicide();
    s.advance(1.s());
    s.hero(doom).respawn();
    s.advance(500.ms());
    s.observe(doom).has_effect(Ef::DEVOUR).assert_true();
}

#[test]
#[ignore = "pv3 RED: Lvl ? Pain of a max level Doom is stronger on a multiple of six alone"]
fn lvl_pain_of_a_max_level_doom_is_stronger_on_every_hero() {
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(30),
        Seat::dire(HeroId::SVEN)
            .east(160)
            .level(5)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let curse = s.checkpoint();
    s.hero(doom).attack(foe).until_hit_on(foe);
    s.hero(doom).hold();
    s.hero(doom).hit(foe, 1000, DamageKind::Pure);
    s.advance(2.8.s());

    s.observe_damage_since(curse, foe)
        .by_ability(Ab::LVL_PAIN)
        .assert_in(Interval::data(
            "16.6% of 1000 and an attack of 140..=148, through Sven's magic resistance",
            134..=139,
        ));
}

#[test]
#[ignore = "pv3 RED: an Infernal Blade that misses spends its mana and cooldown"]
fn infernal_blade_that_misses_costs_nothing() {
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .learn(Ab::INFERNAL_BLADE, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(10)
            .learn(Ab::WINDRUN, 4),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    let whole = s.observe(doom).mana;
    s.hero(doom).cast_on(Ab::INFERNAL_BLADE, foe);
    s.advance(1.s());
    s.hero(doom).hold();

    s.observe(foe)
        .has_effect(Ef::INFERNAL_BLADE_BURN)
        .assert_false();
    s.observe(doom)
        .ability(Ab::INFERNAL_BLADE)
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    (whole - s.observe(doom).mana).assert_le(0);
}

#[test]
#[ignore = "pv3 RED: Scorched Earth ends as Doom dies"]
fn scorched_earth_goes_on_after_doom_dies() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .learn(Ab::SCORCHED_EARTH, 4),
        Seat::dire(HeroId::SVEN).east(300).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.advance(3.s());
    s.hero(doom).suicide();
    s.advance(1.5.s());
    s.hero(doom).respawn();
    s.advance(1.s());
    s.observe(doom).has_effect(Ef::SCORCHED_EARTH).assert_true();
}

#[test]
#[ignore = "pv3 RED: Lvl ? Pain does not curse a Spirit Bear"]
fn lvl_pain_curses_a_spirit_bear() {
    let (mut s, [doom, druid]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(18),
        Seat::dire(HeroId::LONE_DRUID).level(7).east(1100),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(140));
    s.hero(doom).attack(bear).until_hit_on(bear);
    s.hero(doom).hold();
    s.observe(bear)
        .has_effect(Ef::LVL_PAIN_DEBUFF)
        .assert_true();
    s.advance(2.8.s());
    s.observe_damage(bear).by_ability(Ab::LVL_PAIN).assert_gt(0);
}

/// Patch 7.41 on Lvl ? Pain: "If the cursed hero's level is a multiple of 6, the curse damage and
/// radius will be increased by 66%". Live widens nothing: its burst stays at 66 and the hull.
#[test]
#[ignore = "pv3 RED: Lvl ? Pain bursts no wider at a level that is a multiple of six (patch 7.41 says it does; live errs too)"]
fn lvl_pain_bursts_two_thirds_wider_at_a_level_that_is_a_multiple_of_six() {
    let (mut s, [doom, cursed, beside]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(12),
        Seat::dire(HeroId::PUDGE)
            .east(160)
            .level(6)
            .item(ItemId::HEART),
        // 105 away: outside 66 and his hull (90), inside 109 and his hull (133).
        Seat::dire(HeroId::LINA)
            .offset(160, 105)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(doom).attack(cursed).until_hit_on(cursed);
    s.hero(doom).hold();
    s.hero(doom).hit(cursed, 1000, DamageKind::Pure);
    s.advance(2.7.s());
    // Control: the curse has burst.
    s.observe_damage_since(mark, cursed)
        .by_ability(Ab::LVL_PAIN)
        .assert_gt(0);
    s.observe_damage_since(mark, beside)
        .by_ability(Ab::LVL_PAIN)
        .assert_gt(0);
}
