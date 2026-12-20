//! Bramble Maze (Q) ranks, DoT tick counts, arming/stagger timeline, consumption, Gleipnir, BKB, dispel, invis (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::fx;

#[test]
fn bramble_maze_rank_sweep_mana_cd_root_duration_dot_and_l20l_talent() {
    // Build 7029: mana 100/120/140/160, CD 22s (-7s L20L -> 15s), cast range 1000/1100/1200/1300,
    // latch_duration 1.0/1.5/2.0/2.5s, damage_per_tick 50/55/60/65 Magical (0.5s tick).
    // Inner cardinal bramble sits 200u east of maze center (cast at arena_east(200) -> bush at 400u).
    // Dire L1 Lion (18 INT -> 26.8% MR -> 0.732 mult, Heart for HP):
    //   R1 (1.0s, 50/tick): 2 ticks = 100 raw -> 74 dmg (37/tick)
    //   R2 (1.5s, 55/tick): 3 ticks = 165 raw -> 120 dmg (40/tick)
    //   R3 (2.0s, 60/tick): 4 ticks = 240 raw -> 176 dmg (44/tick)
    //   R4 (2.5s, 65/tick): 5 ticks = 325 raw -> 240 dmg (48/tick)
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let expected: [(i32, u64, i32); 4] = [
        (100, 1000, 74),
        (120, 1500, 120),
        (140, 2000, 176),
        (160, 2500, 240),
    ];
    for (mana_cost, dur_ms, exp_dmg) in expected {
        s.hero(d)
            .learn(Ab::BRAMBLE_MAZE, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.set_mana(d, 300);
        let m = s.checkpoint();
        s.hero(d)
            .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
            .until_cast();
        s.observe(d).mana.assert_in(Interval::data(
            "Bramble Maze mana cost + regen",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        s.observe(d)
            .ability(Ab::BRAMBLE_MAZE)
            .cooldown
            .assert_in(Interval::data("Bramble Maze 22s CD", 21.5.s()..=22.s()));

        s.wait_effect(foe, Ef::BRAMBLE_MAZE_ROOT);
        s.observe(foe).rooted.assert_true();

        // Still rooted 200ms before latch_duration ends, unrooted 250ms after.
        s.advance((dur_ms - 200).ms());
        s.observe(foe).rooted.assert_true();
        s.advance(450.ms());
        s.observe(foe).rooted.assert_false();
        s.observe_damage_since(m, foe)
            .by(Ab::BRAMBLE_MAZE)
            .assert_eq(exp_dmg);

        // Wait remaining maze duration (12s total) so old bushes expire cleanly before next rank.
        s.advance(12.s());
    }

    // L20L (-7s CD -> 15.0s).
    s.hero(d)
        .talent("special_bonus_unique_dark_willow_3")
        .refresh_hero(true, true);
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_cast();
    s.observe(d)
        .ability(Ab::BRAMBLE_MAZE)
        .cooldown
        .assert_in(Interval::data(
            "Bramble Maze L20L 15s CD",
            14.5.s()..=15.s(),
        ));
}

#[test]
fn bramble_maze_arm_delay_and_bush_consumption() {
    // initial_creation_delay = 0.3s: at t=0.15s NOT rooted yet.
    // Once enemy 1 latches a bush, that bush is consumed (enemy 2 stepping onto exact same spot
    // after enemy 1 leaves is NOT rooted).
    let (mut s, [d, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .skills(&[(Ab::BRAMBLE_MAZE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(900)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_cast();
    s.advance(150.ms());
    s.observe(foe1).rooted.assert_false();

    s.wait_effect(foe1, Ef::BRAMBLE_MAZE_ROOT);
    s.observe(foe1).rooted.assert_true();

    // Move foe1 away once root ends, teleport foe2 onto exact same bush spot (400u): bush is gone!
    s.wait_effect_end(foe1, Ef::BRAMBLE_MAZE_ROOT);
    s.hero(foe1).at(arena_east(1100)).hold();
    s.hero(foe2).at(arena_east(400)).hold();
    s.advance(400.ms());
    s.observe(foe2).rooted.assert_false();
}

#[test]
#[ignore = "pv3 RED: Bramble Maze ignores latch_creation_delay (0.1s) and latch_creation_interval (0.075s)"]
fn bramble_maze_latch_creation_delay_and_stagger_timeline() {
    // Unwired KV check: initial_creation_delay = 0.3s, latch_creation_delay = 0.1s,
    // latch_creation_interval = 0.075s.
    // Check live Dota 7029 vs dotaoss at t=0.35s (after 0.30s initial delay, before 0.40s arm)
    // and t=1.2s (all bushes armed, control).
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .skills(&[(Ab::BRAMBLE_MAZE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_cast();
    // At t=0.36s: after 0.30s initial_creation_delay, still before 0.30 + 0.10 = 0.40s latch arm!
    s.advance(360.ms());
    s.observe(foe).rooted.assert_false();

    // Control: by t=1.2s the bush has armed and rooted foe!
    s.advance(840.ms());
    s.observe(foe).rooted.assert_true();
}

#[test]
fn bramble_maze_bkb_basic_dispel_and_invis_true_sight_reveal() {
    // 1. Basic dispel removes Bramble Maze root & stops DoT immediately.
    // 2. BKB (Debuff Immunity +60% MR): Bramble Maze latches (root suppressed while BKB active),
    //    dealing BKB-reduced Magical DoT (65 * 0.732 * 0.40 = 19 dmg on tick 1 within 1.0s).
    // 3. Invisible Bounty Hunter: Bramble Maze roots & reveals him so Cursed Crown can target him.
    let (mut s, [d, foe, bh]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .skills(&[(Ab::BRAMBLE_MAZE, 4), (Ab::CURSED_CROWN, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(1200)
            .skills(&[(Ab::SHADOW_WALK, 1)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Basic dispel removes root & stops further ticks.
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_effect(foe, Ef::BRAMBLE_MAZE_ROOT);
    s.basic_dispel_debuffs(foe);
    s.observe(foe).rooted.assert_false();
    let m_after = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_after, foe)
        .by(Ab::BRAMBLE_MAZE)
        .assert_eq(0);

    // 2. BKB active when Bramble Maze spawns: root suppressed, 60% MR DoT deals 19 dmg on tick 1.
    s.advance(11.s()); // clear previous maze
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(d).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_cast();
    s.advance(1.s());
    s.observe(foe).rooted.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::BRAMBLE_MAZE)
        .assert_eq(19);

    // 3. Invisible Bounty Hunter: revealed by Bramble Maze root so unit-targeted Cursed Crown succeeds!
    s.hero(foe).at(arena_east(1400)).hold();
    s.hero(bh).at(arena_east(400)).hold();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(1.5.s());
    s.observe(bh).invisible.assert_true();
    s.advance(11.s()); // clear old maze
    s.hero(d).refresh_hero(true, true);
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_effect(bh, Ef::BRAMBLE_MAZE_ROOT);
    s.observe(bh).rooted.assert_true();
    s.hero(d).cast_on(Ab::CURSED_CROWN, bh).until_cast();
    s.observe(bh).has_effect(Ef::CURSED_CROWN).assert_true();
}

#[test]
fn bramble_maze_cast_range_scales_with_rank() {
    // Cast range: 1000/1100/1200/1300. At R1, casting at 1150u forces Dark Willow to walk;
    // at R4 (1300u), casts immediately from ARENA_WEST!
    let (mut s, [d, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .skills(&[(Ab::BRAMBLE_MAZE, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1350).held().no_auto_attack(),
    ])
    .build();

    s.hero(d).face_toward(arena_east(1150));
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(1150))
        .until_cast();
    s.observe(d).pos.assert_outside(ARENA_WEST, fx(10));

    s.hero(d)
        .at(ARENA_WEST)
        .face_toward(arena_east(1150))
        .learn(Ab::BRAMBLE_MAZE, 3) // R4 = 1300 range
        .refresh_hero(true, true)
        .hold();
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(1150))
        .until_cast();
    s.observe(d).pos.assert_eq(ARENA_WEST);
}

#[test]
#[ignore = "pv3 RED: Gleipnir wrongly widens Bramble Maze placement and latch radius"]
fn bramble_maze_gleipnir_does_not_widen_bushes() {
    // Build 7029 KV has NO affected_by_aoe_increase on Bramble Maze placement_range or latch_range.
    // Live Dota 7029: with Gleipnir (+75 AoE), foe at 370u from center (east 570 when cast at 200)
    // is NOT rooted; dotaoss wrongly calls widened_of + Radius::aoe so foe IS rooted.
    let (mut s, [d, near_foe, far_foe, cc_edge]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::BRAMBLE_MAZE, 4), (Ab::CURSED_CROWN, 1)])
            .items([item("item_gungir")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(dotaoss_testkit::arena_offset(200, 200)) // on inner NORTH bush (200u north of center 200u) -> control 1: rooted without consuming east bush!
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(570) // 370u east of center 200u -> outside bare 200+90+24=314u, inside widened east bush!
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(dotaoss_testkit::arena_offset(605, 200)) // 405u east of near_foe (200, 200) -> control 2: Gleipnir widens Cursed Crown (360+75=435)!
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control 2: Gleipnir IS live — Cursed Crown on near_foe stuns cc_edge at 405u (> 360u bare).
    s.hero(d).cast_on(Ab::CURSED_CROWN, near_foe).until_cast();
    s.advance(4.2.s());
    s.observe(cc_edge).stunned.assert_true();
    s.advance(2.s());
    s.hero(cc_edge).at(arena_east(1200)).hold();

    // Control 1 + RED: Bramble Maze at east(200) roots near_foe (200u) but NOT far_foe (370u)!
    s.hero(d)
        .cast_on(Ab::BRAMBLE_MAZE, arena_east(200))
        .until_cast();
    s.advance(1.2.s());
    s.observe(near_foe).rooted.assert_true();
    s.observe(far_foe).rooted.assert_false();
}
