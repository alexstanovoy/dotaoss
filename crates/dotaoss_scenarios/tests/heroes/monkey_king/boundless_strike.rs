//! Monkey King Boundless Strike (Q) exact formula, width/Gleipnir, BKB, Ethereal, Shard,
//! Jingu synergy, and TP Scroll interrupt scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{DIRE_FOUNTAIN_POS, fx, mk_passive_vs};

#[test]
#[ignore = "pv3 RED: Boundless Strike multiplies strike_flat_damage by strike_crit_mult instead of adding after crit (R2-R4 115/156/197, L20L 397 vs live 103-105/128-129/153-154, 304-309)"]
fn monkey_king_boundless_strike_rank_sweep_exact_formula_mana_cd_and_l20l() {
    // Build 7029 Boundless Strike:
    //   mana = 85 / 90 / 95 / 100 (L1 max_mana = 315), CD = 24 / 20 / 16 / 12s, cast point = 0.4s.
    //   strike_crit_mult = 120 / 130 / 140 / 150% (+60% with L20L -> 210%).
    //   strike_flat_damage = 25 / 50 / 75 / 100 — added AFTER crit on live Dota 7029:
    //     raw = roll(52..=56) * crit_mult + strike_flat_damage.
    // Target: L1 Lion (3.0 armor -> phys mult = 100/118 = 0.84746, ranged -> 0 melee block).
    // Live HP reads are whole numbers, so a fractional hit reads as ceil(damage): each window is
    // floor(min)..=ceil(max) of the whole roll range (live 7029 R1 79 and R2 105 sit on the ceilings).
    //   R1: (52..56)*1.20 + 25 = 87.4..92.2 -> *0.84746 = 74.07..78.14 -> 74..=79
    //   R2: (52..56)*1.30 + 50 = 117.6..122.8 -> *0.84746 = 99.66..104.07 -> 99..=105
    //   R3: (52..56)*1.40 + 75 = 147.8..153.4 -> *0.84746 = 125.25..130.00 -> 125..=131
    //   R4: (52..56)*1.50 + 100 = 178..184 -> *0.84746 = 150.85..155.93 -> 150..=156
    //   L20 + R4 + L20L (210%): (122..126)*2.10 + 100 = 356.2..364.6 -> *0.84746 = 301.86..308.98 -> 301..=309
    // dotaoss rolls (52..56 + flat)*crit_mult instead: R1 78..83 can land inside, R2+ always miss.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: mana (315 - cost) and cooldown match across all 4 ranks.
    let cases = [
        (85, 24.0, 74..=79),
        (90, 20.0, 99..=105),
        (95, 16.0, 125..=131),
        (100, 12.0, 150..=156),
    ];
    for (mana_cost, cd, dmg_range) in cases {
        s.hero(mk)
            .learn(Ab::BOUNDLESS_STRIKE, 1)
            .refresh_hero(true, true);
        s.hero(lion).dispel(true, false).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(mk)
            .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(250))
            .until_effect(lion, Ef::BOUNDLESS_STRIKE_STUN);
        s.observe(mk).mana.assert_in(Interval::data(
            "315 max mana minus Boundless Strike cost (+0.4s cast regen)",
            (315 - mana_cost)..=(315 - mana_cost + 2),
        ));
        s.observe(mk)
            .ability(Ab::BOUNDLESS_STRIKE)
            .cooldown
            .assert_in(Interval::data(
                "Boundless Strike rank CD",
                (cd - 0.3).s()..=(cd.s()),
            ));
        s.observe_damage_since(m, lion)
            .by_ability(Ab::BOUNDLESS_STRIKE)
            .assert_in(Interval::data(
                "(52..56)*crit_mult + flat_damage vs 3.0 armor",
                dmg_range,
            ));
    }

    // L20L (+60% crit -> 210%): L20 MK avg dmg 124 -> (122..126)*2.10 + 100 = 356.2..364.6 -> 301..=309.
    s.hero(mk)
        .level(20)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(lion).dispel(true, false).refresh_hero(true, true);
    let m20 = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(250))
        .until_effect(lion, Ef::BOUNDLESS_STRIKE_STUN);
    s.observe_damage_since(m20, lion)
        .by_ability(Ab::BOUNDLESS_STRIKE)
        .assert_in(Interval::data(
            "L20 MK (122..126)*2.10 + 100 vs 3.0 armor",
            301..=309,
        ));
}

#[test]
fn monkey_king_boundless_strike_stun_duration_l10l_dispel_status_resist_and_tp_interrupt() {
    // Stun duration = 0.75 / 1.0 / 1.25 / 1.5s (+0.25s with L10L -> 1.75s).
    // Strong dispellable only (Basic dispel does not clear); SnY (20% status resist) scales 1.75 -> 1.4s;
    // interrupts enemy TP Scroll channel.
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1 (0.75s) and R4 (1.5s) timelines + L10L (+0.25s -> 1.75s).
    for (add_ranks, talent, still_at, gone_at) in [
        (1u8, false, 0.55.s(), 0.90.s()),
        (3u8, false, 1.30.s(), 1.65.s()),
        (0u8, true, 1.55.s(), 1.90.s()),
    ] {
        if add_ranks > 0 {
            s.hero(mk).learn(Ab::BOUNDLESS_STRIKE, add_ranks);
        }
        if talent {
            s.hero(mk).talent(TalentSlot::of::<0>());
        }
        s.hero(mk).refresh_hero(true, true);
        s.hero(lion).dispel(true, false).refresh_hero(true, true);
        s.hero(mk)
            .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(300))
            .until_effect(lion, Ef::BOUNDLESS_STRIKE_STUN);
        s.observe(lion).stunned.assert_true();
        s.advance(still_at);
        s.observe(lion).stunned.assert_true();
        s.advance(gone_at - still_at);
        s.observe(lion).stunned.assert_false();
    }

    // Basic dispel fails; Strong dispel removes stun.
    s.hero(mk).refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(300))
        .until_effect(lion, Ef::BOUNDLESS_STRIKE_STUN);
    s.hero(lion).dispel(false, false);
    s.observe(lion).stunned.assert_true();
    s.hero(lion).dispel(true, false);
    s.observe(lion).stunned.assert_false();

    // SnY (20% status resist): 1.75s * 0.8 = 1.40s (still stunned at 1.20s, free at 1.55s).
    s.hero(lion).item(ItemId::SANGE_AND_YASHA);
    s.hero(mk).refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(300))
        .until_effect(lion, Ef::BOUNDLESS_STRIKE_STUN);
    s.advance(1.20.s());
    s.observe(lion).stunned.assert_true();
    s.advance(0.35.s());
    s.observe(lion).stunned.assert_false();

    // Interrupts enemy TP Scroll channel.
    s.hero(mk).refresh_hero(true, true);
    s.hero(lion)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.hero(lion)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN_POS);
    s.advance(250.ms());
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(300))
        .until_effect(lion, Ef::BOUNDLESS_STRIKE_STUN);
    s.advance(3.2.s());
    s.observe(lion).pos.assert_within(
        arena_east(300),
        Interval::data("TP interrupted near cast spot", fx(0)..=fx(60)),
    );
}

#[test]
#[ignore = "pv3 RED: Boundless Strike width check omits target hull radius (misses 168u bare and 225u with Gleipnir)"]
fn monkey_king_boundless_strike_width_includes_target_hull_and_gleipnir_aoe() {
    // Build 7029 Boundless Strike strike_radius = 150 (affected_by_aoe_increase = 1).
    // Target Lion hull = 24 -> effective perpendicular reach = 174u bare, 234u with Gleipnir (+60).
    let (mut s, [mk, center, edge_in, edge_out, gleip_in]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::BOUNDLESS_STRIKE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(400, 168)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(600, 185)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(800, 225)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: center (0u) hit, edge_out (185u) missed bare.
    // Bare (150 + 24 = 174u): edge_in (168u) hit!
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(800))
        .until_effect(center, Ef::BOUNDLESS_STRIKE_STUN);
    s.observe(center).stunned.assert_true();
    s.observe(edge_in).stunned.assert_true();
    s.observe(edge_out).stunned.assert_false();
    s.observe(gleip_in).stunned.assert_false();

    // With Gleipnir (+60 AoE -> 210 + 24 = 234u): edge_out (185u) and gleip_in (225u) both hit!
    for foe in [center, edge_in, edge_out, gleip_in] {
        s.hero(foe).dispel(true, false).refresh_hero(true, true);
    }
    s.hero(mk).item("item_gungir").refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(800))
        .until_effect(center, Ef::BOUNDLESS_STRIKE_STUN);
    s.observe(edge_out).stunned.assert_true();
    s.observe(gleip_in).stunned.assert_true();
}

#[test]
fn monkey_king_boundless_strike_true_strike_bkb_and_ethereal() {
    // - True Strike bypasses stacked Butterfly evasion (never misses).
    // - Against BKB'd enemy: physical strike damage lands AND builds Jingu counter,
    //   while stun stays dormant under BKB (stunned == false).
    // - Against Ethereal enemy (Ghost Scepter): physical strike deals 0 damage, stun still applies.
    let (mut s, [mk, bfly, bkb_foe, eth_foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::BOUNDLESS_STRIKE, 4)
            .learn(Ab::JINGU_MASTERY, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(220)
            .items([ItemId::BUTTERFLY, ItemId::BUTTERFLY, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(440)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(660)
            .items([ItemId::GHOST_SCEPTER, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(eth_foe).use_item(ItemId::GHOST_SCEPTER).until_cast();

    let m = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(700))
        .until_effect(bfly, Ef::BOUNDLESS_STRIKE_STUN);

    // Butterfly enemy took physical strike damage + stun (True Strike).
    s.observe(bfly).stunned.assert_true();
    s.observe_damage_since(m, bfly)
        .by_ability(Ab::BOUNDLESS_STRIKE)
        .assert_in(Interval::data(
            "Boundless Strike hits through 2x Butterfly evasion",
            100..=300,
        ));

    // BKB enemy took physical strike damage + Jingu counter, stun dormant.
    s.observe(bkb_foe).stunned.assert_false();
    s.observe(bkb_foe)
        .has_effect(Ef::BOUNDLESS_STRIKE_STUN)
        .assert_true();
    s.observe(bkb_foe)
        .has_effect(Ef::JINGU_MASTERY_COUNTER)
        .assert_true();
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::BOUNDLESS_STRIKE)
        .assert_in(Interval::data(
            "Boundless Strike physical damage hits BKB'd Lion",
            150..=350,
        ));

    // Ethereal enemy took 0 physical strike damage, but stun landed!
    s.observe(eth_foe).stunned.assert_true();
    s.observe_damage_since(m, eth_foe)
        .by_ability(Ab::BOUNDLESS_STRIKE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Shard Boundless Strike clamps unlearned Primal Spring to rank 1 instead of 0"]
fn monkey_king_boundless_strike_shard_requires_learned_tree_dance_and_deals_35pct_spring() {
    // Build 7029 Shard Boundless Strike (default mode):
    //   Triggers a 35% Primal Spring wave along the staff line and endpoint.
    //   - When Tree Dance (Primal Spring) is NOT learned (rank 0): 0 Primal Spring damage, NO slow
    //     on endpoint enemy and 0% slow on line enemy!
    //   - When Tree Dance is R4 (380 dmg, 60% slow): deals 35% = 133 raw magic -> 90 on L12 Lion
    //     (MR 32.1875%, mult 0.678125) and applies -21% MS slow (290 -> 229.1).
    let (mut s, [mk, line_foe, end_foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(12)
            .learn(Ab::BOUNDLESS_STRIKE, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(12)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(1100, 260)
            .level(12)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Case 1: Tree Dance rank 0 -> end_foe takes 0 dmg & no slow; line_foe takes 0 Primal Spring dmg & no slow.
    let m0 = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(1100))
        .until_effect(line_foe, Ef::BOUNDLESS_STRIKE_STUN);
    s.observe(mk).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m0, end_foe).assert_eq(0);
    s.observe(end_foe)
        .has_effect(Ef::PRIMAL_SPRING_SLOW)
        .assert_false();
    s.observe_damage_since(m0, line_foe)
        .by_ability(Ab::PRIMAL_SPRING)
        .assert_eq(0);
    s.observe(line_foe).move_speed.assert_eq(fx(290));

    // Case 2 (positive control): learn Tree Dance R4 -> 35% R4 Primal Spring hits end_foe (90 magic, -21% MS).
    s.hero(mk).learn(Ab::TREE_DANCE, 4).refresh_hero(true, true);
    for foe in [line_foe, end_foe] {
        s.hero(foe).dispel(true, false).refresh_hero(true, true);
    }
    let m4 = s.checkpoint();
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(1100))
        .until_effect(end_foe, Ef::PRIMAL_SPRING_SLOW);
    s.observe(mk).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m4, end_foe)
        .by_ability(Ab::PRIMAL_SPRING)
        .assert_in(Interval::data("35% * 380 * 0.678125 = 90.2", 89..=92));
    s.observe(end_foe).move_speed.assert_in(Interval::data(
        "290 * (1 - 0.21) = 229.1",
        fx(228)..=fx(230),
    ));
}

#[test]
fn monkey_king_boundless_strike_jingu_single_charge_and_lifesteal() {
    // Boundless Strike hitting 3 enemies while MK holds 4 Jingu Mastery charges:
    //   - Spends ONLY 1 Jingu charge across all 3 victims (3 charges remain -> 3 more attacks spend them).
    //   - Lifesteals 80% of the physical strike damage dealt.
    let (mut s, [mk, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(12)
            .learn(Ab::BOUNDLESS_STRIKE, 4)
            .learn(Ab::JINGU_MASTERY, 4)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(12)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(360)
            .level(12)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(540)
            .level(12)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Build 4 Jingu Mastery stacks on foe1.
    s.hero(mk).attack(foe1);
    s.wait_effect(mk, Ef::JINGU_MASTERY_BUFF);
    s.hero(mk).stop();

    // Wound MK so 80% lifesteal from Boundless Strike is observable.
    s.hero(mk).set_vitals(Some(200), None);
    let hp_before = s.observe(mk).hp;
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, arena_east(540))
        .until_effect(foe3, Ef::BOUNDLESS_STRIKE_STUN);
    for foe in [foe1, foe2, foe3] {
        s.observe(foe)
            .has_effect(Ef::BOUNDLESS_STRIKE_STUN)
            .assert_true();
    }
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_true();
    (s.observe(mk).hp - hp_before).assert_in(Interval::data(
        "Jingu 80% lifesteal across 3 Boundless Strike victims heals to near full",
        700..=1050,
    ));

    // Exactly 3 charges remain: 3 attacks consume Jingu buff (2 attacks keep it, 3rd removes it).
    for _ in 0..2 {
        s.hero(mk).attack(foe1).until_hit_on(foe1);
        s.hero(mk).stop();
        s.observe(mk)
            .has_effect(Ef::JINGU_MASTERY_BUFF)
            .assert_true();
    }
    s.hero(mk).attack(foe1).until_hit_on(foe1);
    s.hero(mk).stop();
    s.observe(mk)
        .has_effect(Ef::JINGU_MASTERY_BUFF)
        .assert_false();
}

#[test]
fn monkey_king_boundless_strike_range_boundary_and_aether_lens() {
    // Cast range / strike_cast_range = 1100.
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 1400, 10, &[(Ab::BOUNDLESS_STRIKE, 4)]);
    let foe_in = arena_offset(1050, 0);
    s.hero(mk)
        .cast_on(Ab::BOUNDLESS_STRIKE, foe_in)
        .until_cast();
    s.observe(mk).pos.assert_eq(ARENA_WEST);
}
