//! Spirit Form (R), Solar Bind (D), and Will-O-Wisp (Scepter F) tests for Keeper of the Light.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{WISP_KEY, fx, kotl_vs};

#[test]
fn kotl_spirit_form_rank_sweep_ms_cast_range_l15r_l20r_and_dispel() {
    // Spirit Form (R): mana 75/125/175, CD 85/80/75, dur 40/45/50s (+15s L20R `TalentSlot::of::<5>()` = 65s),
    // amplifies Bright Speed MS by +50% (+25% L15R `TalentSlot::of::<3>()` = +75%), cast range +100/+150/+200, undispellable.
    // At L20 (INT 86.7): base Bright Speed +28..29 -> Spirit Form +42..44 (352..354), +L15R +49..51 (359..361).
    let (mut s, [kotl, oracle]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(20)
            .skills(&[(Ab::BLINDING_LIGHT, 4)]),
        Seat::dire(HeroId::ORACLE)
            .level(6)
            .east(450)
            .skills(&[(Ab::FORTUNES_END, 4)]),
    ])
    .passive()
    .build();

    let ranks: [(i32, u64); 3] = [(75, 85), (125, 80), (175, 75)];
    for (mana_cost, cd_s) in ranks {
        s.hero(kotl)
            .learn(Ab::SPIRIT_FORM, 1)
            .refresh_hero(true, true);
        s.set_mana(kotl, 400);
        s.hero(kotl)
            .cast(Ab::SPIRIT_FORM)
            .until_effect(kotl, Ef::SPIRIT_FORM);
        s.observe(kotl).mana.assert_in(Interval::data(
            "Spirit Form mana cost",
            (400 - mana_cost - 2)..=(400 - mana_cost + 6),
        ));
        s.observe(kotl)
            .ability(Ab::SPIRIT_FORM)
            .cooldown
            .assert_in(Interval::data(
                "Spirit Form CD",
                (cd_s * 1000 - 250).ms()..=(cd_s * 1000 + 50).ms(),
            ));
        s.observe(kotl).move_speed.assert_in(Interval::data(
            "Spirit Form +50% Bright Speed (352..354)",
            fx(352)..=fx(354),
        ));
    }

    // Undispellable by enemy Basic dispel (Oracle Fortune's End).
    s.hero(oracle).cast_on(Ab::FORTUNES_END, kotl).until_cast();
    s.advance(600.ms());
    s.hero(oracle).stop();
    s.advance(400.ms());
    s.observe(kotl).has_effect(Ef::SPIRIT_FORM).assert_true();

    // Let R1-originated Spirit Form buff expire cleanly, then cast fresh R3 + L15R (+75% Bright Speed) + L20R (+15s = 65s).
    s.advance(51.s());
    s.observe(kotl).has_effect(Ef::SPIRIT_FORM).assert_false();
    s.hero(kotl)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    s.observe(kotl).move_speed.assert_in(Interval::data(
        "Spirit Form + L15R +75% Bright Speed (359..361)",
        fx(359)..=fx(361),
    ));

    // Fresh R3 Spirit Form grants +200 cast range: Blinding Light R4 (725 + 200 = 925) casts at east(860) without walking!
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(860))
        .until_cast();
    s.observe(kotl).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Cast from 860u via R3 +200 Spirit Form range",
            fx(0)..=fx(5),
        ),
    );

    // Duration with L20R = 65s: still active at +55s (> base 50s!), gone by +67s.
    s.advance(55.s());
    s.observe(kotl).has_effect(Ef::SPIRIT_FORM).assert_true();
    s.advance(12.s());
    s.observe(kotl).has_effect(Ef::SPIRIT_FORM).assert_false();
}

#[test]
fn kotl_solar_bind_mr_reduction_l20l_distance_slow_dispel_linkens_lotus_bkb_and_shard() {
    // Solar Bind (D, unlocked in Spirit Form): 120 mana, 14s CD (Shard: 2 charges, 14s restore, 0s CD),
    // 6.0s dur, Basic dispellable, Linken's blocks, Lotus reflects, BKB blocks.
    // MR cut scales with Spirit Form rank: 16/24/32% (+8% L20L `TalentSlot::of::<4>()` = 40%).
    // Slow = 10% per 100 units moved (0% standing still -> intensifies as victim walks).
    let (mut s, [kotl, foe]) = kotl_vs(
        HeroId::SVEN,
        450,
        20,
        &[(Ab::BLINDING_LIGHT, 4), (Ab::SPIRIT_FORM, 3)],
    );
    s.hero(kotl).shard();
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item("item_black_king_bar");

    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    s.observe(kotl).ability(Ab::SOLAR_BIND).charges.assert_eq(2);

    // 1. 1st Shard charge blocked by Linken's -> no Solar Bind, Linken's on CD, 1 Shard charge left.
    s.set_mana(kotl, 400);
    s.hero(kotl).cast_on(Ab::SOLAR_BIND, foe).until_cast();
    s.advance(100.ms());
    s.observe(kotl).mana.assert_in(Interval::data(
        "Solar Bind costs 120 mana (400 -> ~280)",
        278..=286,
    ));
    s.observe(foe).has_effect(Ef::SOLAR_BIND).assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "14 s less the 0.1 s since",
            13.8.s()..=14.s(),
        ));
    s.observe(kotl).ability(Ab::SOLAR_BIND).charges.assert_eq(1);

    // 2. Move Linken's (and its stats) to the backpack; the 2nd charge lands immediately (0s CD between
    //    charges!). A backpack swap resolves on its own tick, where a ground drop can leave the order
    //    unconfirmed on the oracle (`raw_read_count = 1`).
    s.hero(foe).backpack(ItemId::LINKENS_SPHERE, 0);
    s.advance(100.ms());
    s.hero(kotl)
        .cast_on(Ab::SOLAR_BIND, foe)
        .until_effect(foe, Ef::SOLAR_BIND);
    s.observe(kotl).ability(Ab::SOLAR_BIND).charges.assert_eq(0);
    s.observe(foe).move_speed.assert_eq(fx(325)); // 0% slow before moving

    // Test distance slow BEFORE Blinding Light knockback: walk east for 1s -> slows down cleanly (~220..255 MS)!
    s.hero(foe).move_to(arena_east(1200));
    s.advance(1.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Solar Bind distance slow after 1s walk",
        fx(200)..=fx(265),
    ));
    s.hero(foe).stop();

    // R3 MR cut = -32%: L1 Sven MR = 27% -> 1 - 0.73 * 1.32 = 3.64% MR -> Blinding Light 240 * 0.9636 = 231.26!
    s.hero(foe).at(arena_east(450)).hold();
    let m_mr = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(450))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_mr, foe)
        .by_ability(Ab::BLINDING_LIGHT)
        .assert_in(Interval::data(
            "R3 Solar Bind -32% MR: 240 * 0.9636 = 231.3",
            230..=233,
        ));

    // Basic dispel (Lotus self-cast) removes Solar Bind & restores 325 MS; Lotus reflects next cast onto KotL!
    s.advance(600.ms());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::SOLAR_BIND).assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));

    // L20L (`TalentSlot::of::<4>()` +8% MR cut -> -40%): wait 16.5s for 1 charge to restore (R3 charge_restore_time = 16s;
    // Blinding Light 14s CD and Lotus Orb 15s CD also expire naturally). Tests Lotus Orb reflection onto KotL!
    s.advance(16.5.s());
    s.observe(kotl).ability(Ab::SOLAR_BIND).charges.assert_eq(1);
    s.set_mana(kotl, 1000);
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(kotl).talent(TalentSlot::of::<4>());
    s.hero(kotl)
        .cast_on(Ab::SOLAR_BIND, foe)
        .until_effect(foe, Ef::SOLAR_BIND);
    s.observe(kotl).has_effect(Ef::SOLAR_BIND).assert_true();
    let m_l20 = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(450))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_l20, foe)
        .by_ability(Ab::BLINDING_LIGHT)
        .assert_in(Interval::data(
            "R3 + L20L -40% MR: 240 * 1.022 = 245.3",
            244..=247,
        ));

    // BKB Basic-dispels active Solar Bind; Solar Bind cast on a BKB'd enemy stays dormant (no MR cut / slow).
    s.hero(foe)
        .at(arena_east(450))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.observe(foe).has_effect(Ef::SOLAR_BIND).assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));
    // Wait for next Solar Bind charge (16.5s -> BKB & Blinding Light expire; refresh BKB & Spirit Form first).
    s.advance(16.5.s());
    s.hero(foe)
        .at(arena_east(450))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(kotl).cast_on(Ab::SOLAR_BIND, foe).until_cast();
    // Dormant under BKB: 0% MR reduction -> Blinding Light deals 240 * 0.292 = 70.08 (not 98.1!).
    let m_bkb = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(450))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::BLINDING_LIGHT)
        .assert_in(Interval::data(
            "Solar Bind dormant under BKB: 240 * 0.292 = 70.1",
            69..=71,
        ));
}

#[test]
fn kotl_will_o_wisp_scepter_pulse_timeline_pull_creeps_bkb_and_owner_death() {
    // Will-O-Wisp (Scepter F): 150 mana, 55s CD, 800 range, 725 radius, 5 pulses, 85 magic/pulse
    // (85 * 0.73 = 62.05 on L1 Sven -> 5 pulses = 310..=315), 1.0s initial delay, 1.0s ON, 1.85s OFF,
    // 60 fixed MS pull toward beacon. Affects enemy creeps; persists after KotL death; BKB blocks hypnosis/pull.
    let (mut s, [kotl, foe, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .skills(&[(Ab::SPIRIT_FORM, 3)])
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(450, 150)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(kotl, Team::Dire, arena_east(550));
    s.unit(creep).hold().at(arena_east(550));

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.set_mana(kotl, 400);
    let m0 = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast();
    s.observe(kotl).mana.assert_in(Interval::data(
        "Will-O-Wisp costs 150 mana (400 -> ~250)",
        248..=256,
    ));
    s.observe(kotl)
        .ability(Ab::WILL_O_WISP)
        .cooldown
        .assert_in(Interval::data(
            "Will-O-Wisp CD = 55s",
            54750.ms()..=55050.ms(),
        ));

    // Kill KotL immediately after placing beacon -> beacon persists and pulses!
    s.hero(kotl).suicide();
    s.wait_death(kotl);

    // At +0.6s (during 1.0s initial off delay): 0 damage, no hypnosis yet.
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::WILL_O_WISP).assert_false();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WILL_O_WISP)
        .assert_eq(0);

    // Pulse 1 ON (t=1.0s..2.0s): at +1.5s, foe & creep hypnotized & pulled west, BKB unpulled & not rooted!
    s.advance(900.ms());
    s.observe(foe).has_effect(Ef::WILL_O_WISP).assert_true();
    s.observe(creep).has_effect(Ef::WILL_O_WISP).assert_true();
    s.observe(foe_bkb).rooted.assert_false();
    s.observe(foe_bkb).pos.assert_within(
        arena_offset(450, 150),
        Interval::data("BKB not pulled by Will-O-Wisp", fx(0)..=fx(5)),
    );
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WILL_O_WISP)
        .assert_in(Interval::data("Pulse 1 dmg: 85 * 0.73 = 62.05", 61..=63));

    // Between pulse 1 & 2 (OFF window): at +2.6s hypnosis is OFF, foe pulled ~60u west (~east(390)).
    s.advance(1.1.s());
    s.observe(foe).has_effect(Ef::WILL_O_WISP).assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(390),
        Interval::data("Pulled ~60u west during 1s pulse at 60 MS", fx(0)..=fx(15)),
    );

    // Wait through all 5 pulses (+11.5s more = 14.1s total): 5 * 62.05 = 310..=315!
    s.advance(11.5.s());
    s.observe(foe).has_effect(Ef::WILL_O_WISP).assert_false();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WILL_O_WISP)
        .assert_in(Interval::data(
            "All 5 Will-O-Wisp pulses (310..315)",
            308..=316,
        ));
}

#[test]
fn kotl_will_o_wisp_does_not_damage_bkb_targets() {
    // Live Dota 7029: Will-O-Wisp is SPELL_IMMUNITY_ENEMIES_NO; a BKB'd enemy inside the
    // 725u radius takes 0 Will-O-Wisp damage on pulse 1 (while non-BKB control takes 62 dmg).
    let (mut s, [kotl, foe_ctrl, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .skills(&[(Ab::SPIRIT_FORM, 3)])
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(450, 150)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    let m0 = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast();
    s.advance(1.5.s());
    // In-test control (passes both): non-BKB foe takes 85 * 0.73 = 62.05 on pulse 1.
    s.observe_damage_since(m0, foe_ctrl)
        .by_ability(Ab::WILL_O_WISP)
        .assert_in(Interval::data("Control: non-BKB pulse 1 = 62.05", 61..=63));
    // Under test: BKB foe takes 0 damage in Dota 7029.
    s.observe_damage_since(m0, foe_bkb)
        .by_ability(Ab::WILL_O_WISP)
        .assert_eq(0);
}

#[test]
fn kotl_will_o_wisp_beacon_destroyed_in_eight_hero_attacks_and_ends_hypnosis() {
    // Ignis Fatuus beacon requires 8 hero attacks to destroy (`hit_count = 8`).
    // L1 Sven (BAT 1.9, AGI 18 + 2 Hyperstones = 238 AS -> 0.798s/hit, 0.139s attack point)
    // stands beside the beacon at east(270) with BKB (9s, immune to hypnosis). Starting at
    // t=1.6s: 7 hits land by +4.93s (t=6.53s -> alive at 1/8 HP = 0.12..0.125), Pulse 3 starts
    // at t=6.70s (hypnotizing foe_hypno), and hit 8 lands at +5.73s (t=7.33s, mid-Pulse 3),
    // destroying the beacon and immediately ending active hypnosis.
    let (mut s, [kotl, attacker, foe_hypno]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .skills(&[(Ab::SPIRIT_FORM, 3)])
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(270)
            .item("item_black_king_bar")
            .item("item_hyperstone")
            .item("item_hyperstone"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast();
    let beacon = s.summoned(kotl, Ab::WILL_O_WISP, WISP_KEY, 0);
    s.observe(beacon).alive.assert_true();

    // Activate BKB before Pulse 1 (t=0.5s), then begin attacking at t=2.0s.
    // L1 Sven (BAT 1.9, base AS 110 + 18 AGI + 140 two Hyperstones = 268 AS -> 0.709s/hit,
    // 0.149s attack point): hit 7 lands at +4.40s (t=6.40s), hit 8 lands at +5.11s (t=7.11s).
    s.advance(500.ms());
    s.hero(attacker)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(1.5.s());
    s.hero(attacker).attack(beacon);

    // At +4.80s of attacking (t=6.80s): 7 hits landed (between 4.40s and 5.11s), 1/8 HP left,
    // and Pulse 3 (6.70s..7.70s) is actively hypnotizing foe_hypno.
    s.advance(4.8.s());
    s.observe(beacon).alive.assert_true();
    s.observe(beacon).health_fraction.assert_in(Interval::data(
        "7 of 8 hero hits leave 1/8 HP (0.12..0.125)",
        Fixed::from_ratio(11, 100)..=Fixed::from_ratio(14, 100),
    ));
    s.observe(foe_hypno)
        .has_effect(Ef::WILL_O_WISP)
        .assert_true();

    // Hit 8 lands mid-Pulse 3 (~7.11s), destroying the beacon and immediately ending hypnosis!
    s.wait_death(beacon);
    s.advance(100.ms());
    s.observe(beacon).alive.assert_false();
    s.observe(foe_hypno)
        .has_effect(Ef::WILL_O_WISP)
        .assert_false();
}

/// Will-O-Wisp lowers the pulled target's movement speed to 60 (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_will_o_wisp_limits_movement_speed_during_hypnosis() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [keeper, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).scepter().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(keeper)
        .cast_on(Ab::WILL_O_WISP, arena_east(145))
        .until_effect(foe, Ef::WILL_O_WISP);
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fixed!(60));
}

/// The wisp holds the body and gives it no other state: live reads whom it draws as neither
/// silenced, muted nor disarmed.
#[test]
fn will_o_wisp_does_not_silence_whom_it_draws() {
    let (mut s, [kotl, pudge]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).level(18).scepter(),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(200))
        .until_cast();
    s.wait_effect(pudge, Ef::WILL_O_WISP);
    s.advance(200.ms());
    // Control: he is drawn.
    s.observe(pudge).phased.assert_true();
    s.observe(pudge).silenced.assert_false();
}

#[test]
fn kotl_solar_bind_counts_blink_dagger_teleport() {
    let (mut s, [kotl, walker, blinker]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .learn(Ab::SPIRIT_FORM, 3)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 180)
            .item("item_blink"),
    ])
    .passive()
    .build();

    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    s.hero(kotl)
        .cast_on(Ab::SOLAR_BIND, walker)
        .until_effect(walker, Ef::SOLAR_BIND);
    s.hero(kotl)
        .cast_on(Ab::SOLAR_BIND, blinker)
        .until_effect(blinker, Ef::SOLAR_BIND);

    s.hero(walker).move_to(arena_east(900));
    s.advance(1.s());
    s.hero(walker).stop();
    s.observe(walker).move_speed.assert_in(Interval::data(
        "walking 1s under Solar Bind slows Pudge below 240 MS",
        fx(175)..=fx(240),
    ));

    // Blinking 900u with Blink Dagger counts toward Solar Bind distance slow (floor 100 MS).
    s.hero(blinker)
        .use_item_on("item_blink", arena_offset(1200, 180))
        .until_cast();
    s.advance(200.ms());
    s.observe(blinker).move_speed.assert_eq(fx(100));
}

#[test]
#[ignore = "pv3 RED: Solar Bind cast anew forgets the slow that has grown"]
fn solar_bind_cast_again_keeps_the_slow_that_has_grown() {
    // Aghanim's Shard holds two charges: the second bind renews the first, whose slow stays.
    let (mut s, [keeper, lion]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(25)
            .skills(&[(Ab::SPIRIT_FORM, 3)])
            .shard(),
        Seat::dire(HeroId::LION).east(500).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(keeper).cast(Ab::SPIRIT_FORM).until_cast();
    s.hero(keeper).cast_on(Ab::SOLAR_BIND, lion).until_cast();
    s.hero(lion).move_to(arena_offset(500, 1500));
    s.advance(1500.ms());
    let before = s.observe(lion).move_speed.value();
    s.hero(keeper).cast_on(Ab::SOLAR_BIND, lion).until_cast();
    s.advance(66.ms());
    s.observe(lion).move_speed.assert_in(Interval::data(
        "the walk so far still slows him",
        Fixed::from_int(100)..=before,
    ));
}

#[test]
#[ignore = "pv3 RED: Ignis Fatuus disarms whom it hypnotizes"]
fn will_o_wisp_does_not_disarm_whom_it_draws() {
    let (mut s, [keeper, drow]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(25)
            .item(ItemId::HEART)
            .scepter(),
        Seat::dire(HeroId::DROW_RANGER).east(500).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(keeper)
        .cast_on(Ab::WILL_O_WISP, arena_offset(400, 200))
        .until_cast();
    s.hero(drow).attack(keeper);
    s.wait_effect(drow, Ef::WILL_O_WISP);
    s.advance(100.ms());
    s.observe(drow).has_effect(Ef::WILL_O_WISP).assert_true();
    s.observe(drow).disarmed.assert_false();
}

#[test]
#[ignore = "pv3 RED: the Illuminate ghost charges on after Spirit Form has ended"]
fn illuminate_ghost_lets_go_when_spirit_form_ends() {
    let (mut s, [keeper, lion]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(20)
            .skills(&[(Ab::SPIRIT_FORM, 3), (Ab::ILLUMINATE, 4)]),
        Seat::dire(HeroId::LION)
            .east(900)
            .level(20)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(keeper).cast(Ab::SPIRIT_FORM).until_cast();
    // The form lasts 50 s; the ghost gets one of its 3 seconds.
    s.advance(49.s());
    let mark = s.checkpoint();
    s.hero(keeper)
        .cast_on(Ab::ILLUMINATE, arena_east(900))
        .until_cast();
    s.wait_effect_end(keeper, Ef::SPIRIT_FORM);
    // The wave crosses 900 less its 400 radius at 900 a second.
    s.advance(700.ms());
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::ILLUMINATE)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Ignis Fatuus mutes whom it hypnotizes"]
fn will_o_wisp_does_not_mute_whom_it_draws() {
    let (mut s, [keeper, drow]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).level(25).scepter(),
        Seat::dire(HeroId::DROW_RANGER).east(500).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(keeper)
        .cast_on(Ab::WILL_O_WISP, arena_offset(400, 200))
        .until_cast();
    s.wait_effect(drow, Ef::WILL_O_WISP);
    s.advance(100.ms());
    s.observe(drow).has_effect(Ef::WILL_O_WISP).assert_true();
    s.observe(drow).muted.assert_false();
}
