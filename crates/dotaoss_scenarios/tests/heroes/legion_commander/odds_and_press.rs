//! Overwhelming Odds (`legion_commander_overwhelming_odds`) and
//! Press the Attack (`legion_commander_press_the_attack`) tests (7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn overwhelming_odds_ranks_scaling_illusions_slow_bkb_gleipnir_shard_and_talents() {
    // Ranks 1..=4: base [40, 70, 100, 130], per_hero [40, 70, 100, 130], per_unit [14, 16, 18, 20],
    // bonus AS [50, 75, 100, 125] for 6s, 100% slow (ms=100) for 0.3s, radius 600 (+60 Gleipnir, +100 Shard), CD 18s.
    // Shard: +100 radius & 50% post-MR hero damage as All-damage barrier for 6s.
    // L10R (Slot 1): +30 bonus AS (125 -> 155). L15L (Slot 2): +35 dmg/hero (130 -> 165).
    let (mut s, [lc, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(15)
            .learn(Ab::OVERWHELMING_ODDS, 1),
        Seat::dire(HeroId::LION)
            .east(250)
            .item("item_black_king_bar")
            .item("item_manta")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(640).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=4 damage scaling (1 enemy hero + 1 enemy creep) on 0% MR melee creep & 18s CD!
    // R1: 40 + 40 + 14 = 94; R2: 70 + 70 + 16 = 156; R3: 100 + 100 + 18 = 218; R4: 130 + 130 + 20 = 280.
    let creep = s.spawn_demo_melee_creep(lc, Team::Dire, arena_offset(150, 80));
    s.unit(creep).hold();
    for (rank, raw) in [(1u8, 94), (2, 156), (3, 218), (4, 280)] {
        if rank > 1 {
            s.hero(lc).learn(Ab::OVERWHELMING_ODDS, 1);
        }
        s.hero(lc).refresh();
        s.set_hp(creep, 550);
        let m = s.checkpoint();
        s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
        s.observe(lc)
            .ability(Ab::OVERWHELMING_ODDS)
            .cooldown
            .assert_eq(18.s());
        s.advance(100.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::OVERWHELMING_ODDS)
            .assert_eq(raw);
    }
    // At R4: victim is slowed 100% -> minimum MS 100, and foe_edge at 640u misses bare 600 (+24 hull = 624)!
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.observe(lc)
        .has_effect(Ef::OVERWHELMING_ODDS)
        .assert_true();

    // 2. Enemy Manta illusions count as non-hero units (+20 each), NOT heroes (+130 each)!
    // 1 hero + 1 creep + 2 illusions = 130 + 130 + 3*20 = 320 raw (vs 540 if illusions counted as heroes)!
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    s.hero(lc).refresh();
    s.set_hp(creep, 550);
    let m_ill = s.checkpoint();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ill, creep)
        .by_ability(Ab::OVERWHELMING_ODDS)
        .assert_eq(320);
    // Clean up creep and wait/clear illusions? Move ahead: check Gleipnir widening (600 -> 660) hits edge_foe at 640u!
    s.hero(lc).destroy(creep);
    s.hero(lc).item("item_gungir").refresh();
    let m_gl = s.checkpoint();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_gl, edge_foe)
        .by_ability(Ab::OVERWHELMING_ODDS)
        .assert_in(Interval::data(
            "Gleipnir widens OO 600 -> 660 to hit 640u (2 heroes + 2 illus = 430 raw -> ~312)",
            280..=340,
        ));

    // 3. BKB: Magical damage still lands (reduced by BKB +60% MR), 100% slow suppressed!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let ms_bkb = s.observe(foe).move_speed;
    s.hero(lc).refresh();
    let m_bkb = s.checkpoint();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::OVERWHELMING_ODDS)
        .assert_in(Interval::data(
            "R4 OO hits BKB Lion (reduced by +60% MR)",
            80..=145,
        ));
    s.observe(foe).move_speed.assert_ratio(
        1537,
        5,
        "BKB suppresses OO slow: Manta Lion MS 290 * 1.06 = 307.4",
    );
    let _ = ms_bkb;
}

#[test]
fn overwhelming_odds_shard_barrier_and_l10r_l15l_talents() {
    // Shard: +100 radius (600 -> 700, hits 670u) & 50% of post-MR hero damage as All-damage barrier for 6s!
    // L10R (Slot 1): +30 bonus AS (125 -> 155). L15L (Slot 2): +35 dmg/hero (130 -> 165).
    // 1 Lion (27.375% MR) at 670u: R4 + L15L = 130 + 165 = 295 raw -> 214 post-MR -> barrier = ~107!
    // Check barrier by having Lion cast Dagon 1 (400 raw -> ~276 on L15 LC with ~31% MR) -> HP lost drops by ~107!
    let (mut s, [lc, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(15)
            .learn(Ab::OVERWHELMING_ODDS, 4)
            .shard()
            .talent(TalentSlot::of::<1>())
            .talent(TalentSlot::of::<2>()),
        Seat::dire(HeroId::LION)
            .east(670)
            .item("item_dagon")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Baseline Dagon 1 damage on L15 LC without Shard barrier!
    let hp_base0 = s.observe(lc).hp;
    s.hero(foe).use_item_on("item_dagon", lc).until_cast();
    s.advance(100.ms());
    let base_dagon_loss = hp_base0 - s.observe(lc).hp;
    // L15 LC INT = 20 + 14*2.2 = 50.8 -> MR = 25% + 50.8*0.125% = 31.35% -> 400 * 0.6865 = ~275 HP lost.
    base_dagon_loss.assert_in(Interval::data(
        "Control: Dagon 1 on unshielded L15 LC (~275 HP)",
        268..=282,
    ));

    // Cast Shard Overwhelming Odds hitting foe at 670u (inside 700u Shard radius): grants ~107 barrier + 155 AS!
    s.hero(lc).refresh();
    s.hero(foe).refresh();
    let m_oo = s.checkpoint();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_oo, foe)
        .by_ability(Ab::OVERWHELMING_ODDS)
        .assert_in(Interval::data(
            "Shard + L15L OO hits 670u for 295 raw (~214)",
            208..=220,
        ));
    s.observe(lc)
        .has_effect(Ef::OVERWHELMING_ODDS_SHIELD)
        .assert_true();

    // Dagon 1 into Shard barrier loses ~107 LESS HP (~168 instead of ~275)!
    let hp_sh0 = s.observe(lc).hp;
    s.hero(foe).use_item_on("item_dagon", lc).until_cast();
    s.advance(100.ms());
    (hp_sh0 - s.observe(lc).hp).assert_in(Interval::data(
        "Shard barrier (~107) absorbs Dagon 1 down from ~275 to ~168",
        158..=178,
    ));
}

#[test]
fn overwhelming_odds_zero_enemies_still_grants_attack_speed_buff() {
    // On live Dota 7029, casting Overwhelming Odds with zero enemies in 600u STILL grants the base
    // attack speed buff (`modifier_legion_commander_overwhelming_odds == true`)!
    // Control: casting with an enemy hero inside 600u grants `modifier_legion_commander_overwhelming_odds == true`
    // in both engines.
    let (mut s, [lc, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(10)
            .learn(Ab::OVERWHELMING_ODDS, 4),
        Seat::dire(HeroId::LION).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Empty cast (foe at 900u > 600u): live 7029 grants OO attack speed buff!
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe(lc)
        .has_effect(Ef::OVERWHELMING_ODDS)
        .assert_true();

    // 2. Positive control: move foe to 300u, wait past 6s buff, cast OO -> grants OO buff in both engines!
    s.advance(6.2.s());
    s.hero(lc).refresh();
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe(lc)
        .has_effect(Ef::OVERWHELMING_ODDS)
        .assert_true();
}

#[test]
fn press_the_attack_ranks_strong_dispel_overlapping_ms_l15r_and_scepter() {
    // Ranks 1..=4: CD [16, 15, 14, 13]s, MS [13, 16, 19, 22]%, HP regen [24, 36, 48, 60] for 5s.
    // Strong dispel clears stun; overlapping casts stack MS (+22% -> +44% -> 290 * 1.44 = 417.6).
    // L15R (Slot 3): +40 HP regen -> +100 HP/s.
    // Scepter: +12% MS (34%), 500 AoE ground cast cleanses ally, AND targeting ally 600u away always buffs LC!
    let (mut s, [lc, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(15)
            .learn(Ab::PRESS_THE_ATTACK, 1),
        Seat::rad(HeroId::LION).offset(250, 260),
        Seat::dire(HeroId::LION)
            .offset(450, 260)
            .level(10)
            .learn(Ab::EARTH_SPIKE, 4),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=4 CD & MS on L1 Lion (base MS 290)!
    for (rank, cd_s, ms_num) in [
        (1u8, 16u64, 3277),
        (2, 15, 3364),
        (3, 14, 3451),
        (4, 13, 3538),
    ] {
        if rank > 1 {
            s.hero(lc).learn(Ab::PRESS_THE_ATTACK, 1);
        }
        s.advance(5.2.s()); // expire previous overlapping PtA stack
        s.hero(lc).refresh();
        s.hero(lc)
            .cast_on(Ab::PRESS_THE_ATTACK, ally)
            .until_effect(ally, Ef::PRESS_THE_ATTACK);
        s.observe(lc)
            .ability(Ab::PRESS_THE_ATTACK)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));
        s.observe(ally)
            .move_speed
            .assert_ratio(ms_num, 10, "Press the Attack rank MS bonus");
    }

    // 2. Overlapping cast stacks MS (+22% + +22% = +44% -> 290 * 1.44 = 417.6)!
    s.hero(lc).refresh();
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).move_speed.assert_ratio(
        2088,
        5,
        "Two overlapping R4 PtA stacks: 290 * 1.44 = 417.6",
    );

    // 3. Strong dispel clears Lion Earth Spike stun!
    s.advance(5.2.s());
    s.hero(foe)
        .cast_on(Ab::EARTH_SPIKE, ally)
        .until_damage_on(ally);
    s.observe(ally).stunned.assert_true();
    s.hero(lc).refresh();
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, ally)
        .until_effect(ally, Ef::PRESS_THE_ATTACK);
    s.observe(ally).stunned.assert_false();

    // 4. L15R (+40 regen -> +100 HP/s) + Scepter (+12% MS -> +34%, ground-target 500 AoE, always buffs LC at 600u)!
    s.advance(5.2.s());
    s.hero(lc)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .scepter()
        .refresh();
    // Move ally to 600u (>500u Scepter AoE): unit-targeting ally still buffs LC herself AND grants +100 HP/s!
    s.hero(ally).at(arena_east(600)).hold();
    s.set_hp(lc, 500);
    let hp0 = s.observe(lc).hp;
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, ally)
        .until_effect(lc, Ef::PRESS_THE_ATTACK);
    // Scepter R4 MS on LC (base 325 * 1.34 = 435.5) and ally (290 * 1.34 = 388.6)!
    s.observe(ally)
        .move_speed
        .assert_ratio(1943, 5, "Scepter R4 PtA ally MS 290 * 1.34 = 388.6");
    s.advance(2.s());
    // Over 2s: +200 from L15R PtA + ~14 base LC regen = ~214 HP!
    (s.observe(lc).hp - hp0).assert_in(Interval::data(
        "Scepter always buffs LC at 600u with L15R +100 HP/s over 2s (~214)",
        202..=226,
    ));

    // 5. Scepter ground-target cast cleanses stunned ally within 500u!
    s.advance(3.5.s());
    s.hero(ally).at(arena_offset(250, 260)).hold();
    s.hero(foe).refresh();
    s.hero(foe)
        .cast_on(Ab::EARTH_SPIKE, ally)
        .until_damage_on(ally);
    s.observe(ally).stunned.assert_true();
    s.hero(lc).refresh();
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, arena_offset(220, 240))
        .until_effect(ally, Ef::PRESS_THE_ATTACK);
    s.observe(ally).stunned.assert_false();

    // 6. Negative control LAST: casting PtA on enemy hero is rejected!
    s.hero(lc).refresh();
    s.hero(lc)
        .try_cast_on(Ab::PRESS_THE_ATTACK, foe)
        .expect_any_rejected();
}

#[test]
fn overwhelming_odds_shard_barrier_tracks_actual_hero_damage_past_pipe() {
    // Aghanim's Shard Overwhelming Odds barrier is 50% of actual damage dealt to enemy heroes.
    // Control: hitting an unshielded enemy hero grants ~100 Shard barrier, cutting Dagon 1 HP loss
    // from ~274 down to ~174.
    // Probe: when Pipe of Insight absorbs 100% of Overwhelming Odds's damage (0 actual hero damage),
    // live 7029 grants a 0-point barrier so Dagon 1 still deals full ~274 HP loss!
    let (mut s, [lc, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(15)
            .learn(Ab::OVERWHELMING_ODDS, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .item("item_pipe")
            .item("item_dagon")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: unshielded Pudge takes OO damage and LC's Shard barrier absorbs ~95 of Dagon 1 (~180 loss).
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    let hp_ctrl = s.observe(lc).hp;
    s.hero(foe).use_item_on("item_dagon", lc).until_cast();
    s.advance(100.ms());
    (hp_ctrl - s.observe(lc).hp).assert_in(Interval::data(
        "Control: unshielded OO Shard barrier cuts Dagon 1 loss to ~205",
        196..=214,
    ));

    // Wait out the 6s barrier, activate Pipe on Pudge, cast OO again, then measure Dagon 1 HP loss!
    s.advance(6.3.s());
    s.hero(lc).refresh();
    s.hero(foe).refresh();
    s.hero(foe).use_item("item_pipe").until_cast();
    let m = s.checkpoint();
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    // Control: Pipe absorbed 100% of Overwhelming Odds damage on Pudge.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::OVERWHELMING_ODDS)
        .assert_eq(0);
    // Probe: 0 actual hero damage -> 0 barrier -> Dagon 1 deals full ~274 HP loss (400 * 0.6865)!
    let hp_pipe = s.observe(lc).hp;
    s.hero(foe).use_item_on("item_dagon", lc).until_cast();
    s.advance(100.ms());
    (hp_pipe - s.observe(lc).hp).assert_in(Interval::data(
        "Pipe absorbed OO -> 0 Shard barrier -> full Dagon 1 loss (~274)",
        262..=284,
    ));
}

#[test]
fn overwhelming_odds_shard_barrier_counts_full_damage_on_killing_blow() {
    // Live Dota 7.42a (build 7029): hitting 2 L1 enemy Lions (390 raw -> ~283.24 post-MR each)
    // grants the full ~283-point Shard barrier even when one hero has 50 HP and dies to the spell
    // (full post-mitigation damage past barriers, not capped to the dying target's 50 HP lost).
    let (mut s, [lc, survivor, doomed]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(15)
            .learn(Ab::OVERWHELMING_ODDS, 4)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(200)
            .item("item_dagon_5")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(-200),
    ])
    .passive()
    .build();

    s.set_hp(doomed, 50);
    s.hero(lc).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    s.observe(doomed).alive.assert_false();
    s.observe(lc)
        .has_effect(Ef::OVERWHELMING_ODDS_SHIELD)
        .assert_true();

    // Dagon 5 (800 raw -> ~549 post-MR on L15 LC with 31.35% MR):
    // full ~283 barrier reduces HP loss to ~266 (vs ~380 if the killing blow were capped at 50 HP).
    let hp_before = s.observe(lc).hp;
    s.hero(survivor)
        .use_item_on("item_dagon_5", lc)
        .until_cast();
    s.advance(100.ms());
    (hp_before - s.observe(lc).hp).assert_in(Interval::data(
        "Full ~283 Shard barrier from 1 surviving + 1 killed Lion cuts Dagon 5 loss to ~266",
        255..=280,
    ));
}

/// Stonehall Plate is half of what Overwhelming Odds deals to heroes. Live a creep-hero is one of
/// them: 150 on the Spirit Bear, 112 after its magic resistance, is a barrier of 56.
#[test]
#[ignore = "pv3 RED: Overwhelming Odds raises no barrier from the damage to a creep-hero"]
fn overwhelming_odds_barrier_counts_the_damage_to_a_spirit_bear() {
    let (mut s, [legion, foe, druid]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(10)
            .learn(Ab::OVERWHELMING_ODDS, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(1500),
        Seat::dire(HeroId::LONE_DRUID).east(1400).level(4),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_offset(200, 200));
    let cast = s.checkpoint();
    s.hero(legion).cast(Ab::OVERWHELMING_ODDS).until_cast();
    s.advance(100.ms());
    // Control: the bear was hit.
    s.observe_damage_since(cast, bear)
        .by_ability(Ab::OVERWHELMING_ODDS)
        .assert_in(Interval::data(
            "150 through 25% magic resistance",
            110..=114,
        ));
    s.observe(legion)
        .has_effect(Ef::OVERWHELMING_ODDS_SHIELD)
        .assert_true();
    let struck = s.checkpoint();
    s.hero(foe).hit(legion, 300, DamageKind::Pure);
    s.advance(66.ms());
    s.observe_damage_since(struck, legion)
        .total()
        .assert_in(Interval::data("300 less the barrier of 56", 242..=246));
}

/// Aghanim's Scepter makes Press the Attack an area ability on friendly units. Live an allied
/// courier in the area gets it.
#[test]
#[ignore = "pv3 RED: Press the Attack with Aghanim's Scepter passes an allied courier by"]
fn scepter_press_the_attack_reaches_an_allied_courier() {
    let (mut s, [legion, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(10)
            .learn(Ab::PRESS_THE_ATTACK, 1)
            .scepter(),
        Seat::rad(HeroId::LICH).offset(0, 200),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();
    let courier = s.bind_courier(legion);
    s.unit(courier)
        .at(dotaoss_testkit::arena_offset(200, 0))
        .hold();
    s.hero(legion)
        .cast_on(Ab::PRESS_THE_ATTACK, legion)
        .until_effect(legion, Ef::PRESS_THE_ATTACK);
    // Control: an ally as near gets it.
    s.observe(ally)
        .has_effect(Ef::PRESS_THE_ATTACK)
        .assert_true();
    s.observe(courier)
        .has_effect(Ef::PRESS_THE_ATTACK)
        .assert_true();
}
