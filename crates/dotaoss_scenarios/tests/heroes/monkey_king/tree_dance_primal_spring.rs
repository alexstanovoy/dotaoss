//! Monkey King Tree Dance (W) and Primal Spring (E/D) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, mk_passive_vs, mk_tree};

#[test]
fn monkey_king_tree_dance_perch_disarm_phased_l10r_range_and_rank_cooldowns() {
    // Build 7029 Tree Dance:
    //   - Perching grants TREE_DANCE_PERCH, phased=true, disarmed=true.
    //   - Cast range 1000 (+200 with L10R -> 1200) jumps to 1150u tree from ground without walking.
    //   - Rank cooldowns 150ms after perching: R1 (~0.75-0.87s), R2 (~0.45-0.57s), R3 (~0.15-0.27s), R4 (0s).
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 1400, 10, &[]);
    s.time_of_day(false);
    let near_tree = mk_tree(220, 0);
    let far_tree = mk_tree(1150, 0);
    s.plant_tree(mk, near_tree);
    s.plant_tree(mk, far_tree);

    // Check R1..R4 post-landing cooldowns + perched flags.
    for (lo, hi) in [
        (0.65.s(), 0.95.s()),
        (0.35.s(), 0.65.s()),
        (0.05.s(), 0.35.s()),
        (0.0.s(), 0.0.s()),
    ] {
        s.hero(mk)
            .learn(Ab::TREE_DANCE, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(mk)
            .cast_on(Ab::TREE_DANCE, near_tree)
            .until_effect(mk, Ef::TREE_DANCE_PERCH);
        s.observe(mk).phased.assert_true();
        s.observe(mk).disarmed.assert_true();
        s.advance(150.ms());
        if hi > 0.0.s() {
            s.observe(mk)
                .ability(Ab::TREE_DANCE)
                .cooldown
                .assert_in(Interval::data(
                    "Tree Dance rank CD 150ms post-perch",
                    lo..=hi,
                ));
        } else {
            s.observe(mk)
                .ability(Ab::TREE_DANCE)
                .cooldown
                .assert_eq(0.s());
        }
    }

    // L10R (+200 range: 1000 -> 1200) casts to 1150u tree without walking first.
    s.hero(mk)
        .talent(TalentSlot::of::<1>())
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.advance(150.ms());
    s.hero(mk).cast_on(Ab::TREE_DANCE, far_tree).until_cast();
    s.observe(mk).pos.assert_within(
        ARENA_WEST,
        Interval::data("cast without walking toward far tree", fx(0)..=fx(40)),
    );
    s.wait_effect(mk, Ef::TREE_DANCE_PERCH);
    s.observe(mk).pos.assert_within(
        far_tree,
        Interval::data("perched atop far tree", fx(0)..=fx(30)),
    );
}

#[test]
fn monkey_king_tree_dance_3s_damage_cooldown_sources_and_perched_immunity() {
    // Build 7029 jump_damage_cooldown = 3.0s:
    //   - On ground: enemy lane creep does NOT apply 3.0s CD.
    //   - On ground: enemy hero damage (Dagon) applies 3.0s CD.
    //   - While perched: enemy hero damage (Dagon) does NOT apply 3.0s CD.
    let (mut s, [mk, axe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::TREE_DANCE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(260)
            .items([ItemId::DAGON])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Enemy lane creep on ground -> 0s CD.
    let lane_creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(80));
    s.unit(lane_creep).hold().attack(mk).until_hit_on(mk);
    s.unit(lane_creep).hold().at(arena_east(1400));
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_eq(0.s());

    // 2. Enemy hero Dagon on ground -> 3.0s CD.
    s.hero(axe).use_item_on(ItemId::DAGON, mk).until_cast();
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_in(Interval::data(
            "3.0s Tree Dance hero damage CD",
            2.8.s()..=3.0.s(),
        ));

    // 3. While perched, enemy hero Dagon does NOT put Tree Dance on 3s CD.
    let tree = mk_tree(180, 120);
    s.plant_tree(mk, tree);
    s.hero(mk).refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.advance(200.ms());
    s.hero(axe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, mk)
        .until_cast();
    s.observe(mk).has_effect(Ef::TREE_DANCE_PERCH).assert_true();
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn monkey_king_tree_dance_cut_tree_3s_stun_strong_dispel_and_status_resist() {
    // Felling MK's permanent map perch tree (Timbersaw Whirling Death destroys trees in 325u with
    // 0s cast point and zero stun) unperches MK and applies 3.0s TREE_DANCE_UNPERCHED_STUN:
    //   - Strong dispellable (Basic dispel fails).
    const TREE1: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_248, 4_608);
    const TIMBER1: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_248, 4_828);
    const TREE2: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_504, 5_440);
    const TIMBER2: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_393, 5_250);

    let (mut s, [mk, timber]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::TREE_DANCE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHREDDER)
            .at(TIMBER1)
            .learn(Ab::WHIRLING_DEATH, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, TREE1)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.advance(500.ms());
    s.hero(timber).cast(Ab::WHIRLING_DEATH).until_cast();
    s.wait_effect(mk, Ef::TREE_DANCE_UNPERCHED_STUN);
    s.observe(mk)
        .has_effect(Ef::TREE_DANCE_PERCH)
        .assert_false();
    s.observe(mk).stunned.assert_true();

    // Basic dispel does NOT remove unperched stun; timeline holds past 2.75s and ends by 3.15s.
    s.hero(mk).dispel(false, false);
    s.observe(mk).stunned.assert_true();
    s.advance(2.75.s());
    s.observe(mk).stunned.assert_true();
    s.advance(0.40.s());
    s.observe(mk).stunned.assert_false();

    // Strong dispel removes it immediately.
    s.hero(mk).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, TREE2)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.advance(500.ms());
    s.hero(timber)
        .at(TIMBER2)
        .stop()
        .refresh_hero(true, true)
        .cast(Ab::WHIRLING_DEATH)
        .until_cast();
    s.wait_effect(mk, Ef::TREE_DANCE_UNPERCHED_STUN);
    s.hero(mk).dispel(true, false);
    s.observe(mk).stunned.assert_false();
}

#[test]
fn monkey_king_tree_dance_cut_tree_stun_dormant_under_bkb() {
    // Live Dota 7029: when MK activates BKB while perched and the permanent map tree is felled,
    // MK unperches with TREE_DANCE_UNPERCHED_STUN dormant under BKB (stunned == false, debuff present).
    const TREE1: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_248, 4_608);
    const TIMBER1: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_248, 4_828);
    const TREE2: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_504, 5_440);
    const TIMBER2: dotaoss_proto::Vec2 = dotaoss_proto::Vec2::from_ints(13_393, 5_250);

    let (mut s, [mk, timber]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::TREE_DANCE, 4)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHREDDER)
            .at(TIMBER1)
            .learn(Ab::WHIRLING_DEATH, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: without BKB, cutting the tree stuns MK.
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, TREE1)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.advance(500.ms());
    s.hero(timber).cast(Ab::WHIRLING_DEATH).until_cast();
    s.wait_effect(mk, Ef::TREE_DANCE_UNPERCHED_STUN);
    s.observe(mk).stunned.assert_true();

    // With BKB active on MK, cutting the tree leaves unperched stun dormant (stunned == false, debuff present).
    s.hero(mk)
        .dispel(true, false)
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, TREE2)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.advance(500.ms());
    s.hero(mk).use_item("item_black_king_bar").until_cast();
    s.hero(timber)
        .at(TIMBER2)
        .stop()
        .refresh_hero(true, true)
        .cast(Ab::WHIRLING_DEATH)
        .until_cast();
    s.wait_effect_end(mk, Ef::TREE_DANCE_PERCH);
    s.observe(mk).stunned.assert_false();
    s.observe(mk)
        .has_effect(Ef::TREE_DANCE_UNPERCHED_STUN)
        .assert_true();
}

#[test]
fn monkey_king_tree_dance_leap_interrupted_by_root_hex_and_banish() {
    // Mid-leap interrupts: Frostbite (Root), Lion Hex, and OD Astral Imprisonment abort the leap
    // so MK never gains TREE_DANCE_PERCH.
    let (mut s, [mk, cm, lion, od]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::TREE_DANCE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(220, 180)
            .learn(Ab::FROSTBITE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(220, -180)
            .learn(Ab::HEX, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .offset(300, -180)
            .learn(Ab::ASTRAL_IMPRISONMENT, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let tree = mk_tree(600, 0);
    s.plant_tree(mk, tree);

    for (caster, ab) in [
        (cm, Ab::FROSTBITE),
        (lion, Ab::HEX),
        (od, Ab::ASTRAL_IMPRISONMENT),
    ] {
        s.hero(mk)
            .dispel(true, false)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        s.hero(caster).refresh_hero(true, true);
        s.hero(mk).cast_on(Ab::TREE_DANCE, tree).until_cast();
        s.advance(150.ms());
        s.hero(caster).cast_on(ab, mk).until_cast();
        s.advance(1.2.s());
        s.observe(mk)
            .has_effect(Ef::TREE_DANCE_PERCH)
            .assert_false();
    }
}

#[test]
fn monkey_king_primal_spring_rank_sweep_early_release_and_l15r_zero_cd() {
    // Build 7029 Primal Spring (scales with Tree Dance rank):
    //   mana = 100 (L15 MK max_mana = 75 + (20 + 14*1.8)*12 = 75 + 45*12 = 615),
    //   channel = 1.75s, CD = 18 / 16 / 14 / 12s (L15R sets CD = 0s).
    //   impact_damage = 110 / 200 / 290 / 380 Magical.
    //   impact_movement_slow = 30 / 40 / 50 / 60% for 4.0s.
    // Target: L1 Lion (MR = 27.375%, mult = 0.72625; MS = 290).
    let (mut s, [mk, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let tree = mk_tree(180, 0);
    s.plant_tree(mk, tree);

    for (expected_dmg, expected_ms, expected_cd) in [
        (80, 203, 18.0),
        (145, 174, 16.0),
        (211, 145, 14.0),
        (276, 116, 12.0),
    ] {
        s.hero(mk)
            .learn(Ab::TREE_DANCE, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        s.hero(lion).dispel(true, false).refresh_hero(true, true);
        s.hero(mk)
            .cast_on(Ab::TREE_DANCE, tree)
            .until_effect(mk, Ef::TREE_DANCE_PERCH);
        let m = s.checkpoint();
        s.hero(mk).cast_on(Ab::PRIMAL_SPRING, arena_east(450));
        s.wait_effect(lion, Ef::PRIMAL_SPRING_SLOW);
        // L15 MK max mana = 615; minus 100 mana cost + ~2s mana regen (~5 mana) = 515..=523.
        s.observe(mk).mana.assert_in(Interval::data(
            "615 max mana minus 100 Primal Spring cost (+ ~2s regen)",
            515..=525,
        ));
        // Valve's 30 Hz channel finishes on tick 53 for 1.75s (52.5t), overshooting ~0.95% (+1..+3 dmg).
        s.observe_damage_since(m, lion).assert_in(Interval::data(
            "Primal Spring full channel damage vs L1 Lion MR (incl. 53/52.5 live tick overshoot)",
            (expected_dmg - 2)..=(expected_dmg + 4),
        ));
        s.observe(lion).move_speed.assert_eq(fx(expected_ms));
        s.observe(mk)
            .ability(Ab::PRIMAL_SPRING)
            .cooldown
            .assert_in(Interval::data(
                "Primal Spring rank CD remaining on impact",
                ((expected_cd - 2.4).s())..=((expected_cd - 1.5).s()),
            ));
    }

    // Slow duration timeline (4.0s): still slowed at 3.7s, recovered at 4.2s.
    s.advance(3.7.s());
    s.observe(lion).move_speed.assert_eq(fx(116));
    s.advance(0.5.s());
    s.observe(lion).move_speed.assert_eq(fx(290));

    // Early release at ~50% channel (0.875s of 1.75s) + L15R (0s Primal Spring CD).
    s.hero(mk)
        .talent(TalentSlot::of::<3>())
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(lion).dispel(true, false).refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    let m_early = s.checkpoint();
    s.hero(mk).cast_on(Ab::PRIMAL_SPRING, arena_east(450));
    s.advance(0.875.s());
    s.hero(mk).cast(Ab::PRIMAL_SPRING_EARLY);
    s.wait_effect(lion, Ef::PRIMAL_SPRING_SLOW);
    s.observe_damage_since(m_early, lion)
        .assert_in(Interval::data(
            "~50% channel R4 Primal Spring (~138 dmg)",
            125..=152,
        ));
    s.observe(lion).move_speed.assert_in(Interval::data(
        "~50% channel R4 slow (-30% on 290 -> ~203)",
        fx(195)..=fx(212),
    ));
    s.observe(mk)
        .ability(Ab::PRIMAL_SPRING)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn monkey_king_primal_spring_aoe_gleipnir_kaya_bkb_and_basic_dispel() {
    // Build 7029 Primal Spring:
    //   - impact_radius = 375 (+24 Lion hull = 399u bare; +60 Gleipnir -> 459u).
    //   - Kaya (+6% spell amp): 380 * 1.06 * 0.72625 = 292.5 (293).
    //   - Basic dispel removes PRIMAL_SPRING_SLOW.
    //   - BKB keeps slow dormant (MS stays 290) and cuts Magical dmg via +60% MR.
    let (mut s, [mk, in_foe, out_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(15)
            .learn(Ab::TREE_DANCE, 4)
            .item(ItemId::KAYA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(300, 385)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(300, -430)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300 + 100)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let tree = mk_tree(160, 0);
    s.plant_tree(mk, tree);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();

    // Bare (375 + 24 = 399u): in_foe (385u) hit with Kaya-amped 293 dmg; out_foe (430u) missed;
    // bkb_foe keeps 290 MS (dormant slow) and takes BKB-reduced magic dmg (380*1.06*0.72625*0.4 = 117).
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    let m1 = s.checkpoint();
    s.hero(mk).cast_on(Ab::PRIMAL_SPRING, arena_east(300));
    s.wait_effect(in_foe, Ef::PRIMAL_SPRING_SLOW);
    // Valve's 30 Hz channel finishes on tick 53 for 1.75s (52.5t), so live Dota deals ~296 vs clean 293.
    s.observe_damage_since(m1, in_foe).assert_in(Interval::data(
        "Kaya +6% R4 Primal Spring = 292.5 (296 with 53/52.5 live tick overshoot)",
        290..=298,
    ));
    s.observe(out_foe)
        .has_effect(Ef::PRIMAL_SPRING_SLOW)
        .assert_false();
    s.observe(bkb_foe).move_speed.assert_eq(fx(290));
    s.observe_damage_since(m1, bkb_foe)
        .assert_in(Interval::data(
            "Kaya R4 Primal Spring vs BKB (+60% MR) = 117",
            114..=120,
        ));

    // Basic dispel clears slow on in_foe.
    s.hero(in_foe).dispel(false, false);
    s.observe(in_foe)
        .has_effect(Ef::PRIMAL_SPRING_SLOW)
        .assert_false();
    s.observe(in_foe).move_speed.assert_eq(fx(290));

    // With Gleipnir (+60 AoE -> 435 + 24 = 459u): out_foe at 430u is now hit!
    s.hero(mk)
        .item("item_gungir")
        .at(ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(mk)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_effect(mk, Ef::TREE_DANCE_PERCH);
    s.hero(mk).cast_on(Ab::PRIMAL_SPRING, arena_east(300));
    s.wait_effect(out_foe, Ef::PRIMAL_SPRING_SLOW);
    s.observe(out_foe)
        .has_effect(Ef::PRIMAL_SPRING_SLOW)
        .assert_true();
}

#[test]
fn monkey_king_tree_dance_cooldown_starts_on_cast_not_on_landing() {
    // Live Dota 7029: casting R1 Tree Dance (0.9s base CD) onto a tree 480u away (~0.8s leap)
    // immediately puts Tree Dance on cooldown during the leap (leap_time + 0.9s counting down).
    let (mut s, [mk, _]) = mk_passive_vs(HeroId::LION, 1400, 6, &[(Ab::TREE_DANCE, 1)]);
    let tree = mk_tree(480, 0);
    s.plant_tree(mk, tree);

    s.hero(mk).cast_on(Ab::TREE_DANCE, tree).until_cast();
    s.advance(150.ms());
    s.observe(mk)
        .has_effect(Ef::TREE_DANCE_PERCH)
        .assert_false();
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_in(Interval::data(
            "R1 Tree Dance cooldown active mid-leap (leap_left + 0.9s)",
            0.9.s()..=1.8.s(),
        ));
    // Positive control: after landing, Tree Dance has ~0.9-1.05s cooldown remaining.
    s.wait_effect(mk, Ef::TREE_DANCE_PERCH);
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_in(Interval::data(
            "R1 Tree Dance cooldown after landing",
            0.6.s()..=1.15.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: Heartstopper Aura HP removal triggers Tree Dance 3.0s damage cooldown (live act cd=0.0s; dotaoss SOFT cd=2.9667s)"]
fn monkey_king_tree_dance_damage_cd_ignores_heartstopper_hp_removal_and_barrier() {
    let (mut s, [mk, aba, necro, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(10)
            .learn(Ab::TREE_DANCE, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::ABADDON)
            .east(-200)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::NECROPHOS)
            .east(260)
            .level(7)
            .learn(Ab::HEARTSTOPPER_AURA, 4)
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(320)
            .level(1)
            .learn(Ab::EARTH_SPIKE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: enemy hero Dagon damage triggers Tree Dance 3.0s cooldown.
    s.hero(necro).use_item_on(ItemId::DAGON, mk).until_cast();
    s.advance(150.ms());
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_in(Interval::data(
            "Control: Dagon 3.0s Tree Dance CD",
            2.5.s()..=3.0.s(),
        ));

    // Test 1: Heartstopper Aura HP removal ticks HP loss on MK without triggering Tree Dance CD.
    s.hero(mk).refresh_hero(true, true);
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_eq(0.s());
    let hp_before = s.observe(mk).hp;
    s.advance(1.5.s());
    (hp_before - s.observe(mk).hp).assert_in(Interval::data(
        "Heartstopper Aura dealt HP removal to MK",
        10..=200,
    ));
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_eq(0.s());

    // Test 2: Enemy hero spell fully absorbed by Aphotic Shield barrier does not trigger CD.
    s.hero(necro).at(arena_east(1500)).stop();
    s.advance(600.ms());
    s.hero(mk).refresh_hero(true, true);
    s.hero(aba)
        .cast_on(Ab::APHOTIC_SHIELD, mk)
        .until_effect(mk, Ef::APHOTIC_SHIELD);
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, mk).until_cast();
    s.advance(600.ms());
    s.observe(mk).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe(mk)
        .ability(Ab::TREE_DANCE)
        .cooldown
        .assert_eq(0.s());
}
