//! Cursed Crown (E) ranks, 4.0s countdown, AoE stun, Gleipnir, SR, dispel, Linken's/Lotus, BKB, Shard (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn cursed_crown_rank_sweep_mana_cd_4s_delay_stun_duration_and_aoe_gleipnir() {
    // Build 7029: mana 80/90/100/110, CD 17/15/13/11s, delay 4.0s,
    // stun_duration 1.5/1.8/2.1/2.4s, stun_radius 360 (+75 w/ Gleipnir = 435).
    let (mut s, [d, primary, near_ally, gleip_ally]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(300).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(600).held().no_auto_attack(), // 300u from primary (< 360u)
        Seat::dire(HeroId::LION).east(705).held().no_auto_attack(), // 405u from primary (> 360u, < 435u)
    ])
    .build();

    let expected: [(i32, u64, u64); 4] = [
        (80, 17, 1500),
        (90, 15, 1800),
        (100, 13, 2100),
        (110, 11, 2400),
    ];
    for (mana_cost, cd_secs, stun_ms) in expected {
        s.hero(d)
            .learn(Ab::CURSED_CROWN, 1)
            .refresh_hero(true, true);
        s.set_mana(d, 300);
        s.hero(d).cast_on(Ab::CURSED_CROWN, primary).until_cast();
        s.observe(d).mana.assert_in(Interval::data(
            "Cursed Crown mana cost + regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(d)
            .ability(Ab::CURSED_CROWN)
            .cooldown
            .assert_in(Interval::data(
                "Cursed Crown CD by rank",
                ((cd_secs * 1000) - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe(primary)
            .has_effect(Ef::CURSED_CROWN)
            .assert_true();

        // 3.7s: still counting down, NOT stunned yet.
        s.advance(3.7.s());
        s.observe(primary).stunned.assert_false();
        s.observe(near_ally).stunned.assert_false();

        // 4.15s: popped! primary & near_ally stunned, gleip_ally (405u) missed bare.
        s.advance(450.ms());
        s.observe(primary).stunned.assert_true();
        s.observe(near_ally).stunned.assert_true();
        s.observe(gleip_ally).stunned.assert_false();

        // Verify exact stun duration (still stunned 250ms before end, unstunned 250ms after end).
        s.advance((stun_ms - 400).ms());
        s.observe(primary).stunned.assert_true();
        s.advance(550.ms());
        s.observe(primary).stunned.assert_false();
        s.observe(near_ally).stunned.assert_false();
    }

    // With Gleipnir (+75 AoE -> 435u), gleip_ally at 405u IS stunned!
    s.hero(d)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast_on(Ab::CURSED_CROWN, primary)
        .until_cast();
    s.advance(4.2.s());
    s.observe(primary).stunned.assert_true();
    s.observe(gleip_ally).stunned.assert_true();
}

#[test]
fn cursed_crown_status_resist_basic_dispel_linkens_lotus_bkb_and_caster_death() {
    let (mut s, [d, foe, ally_near]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::CURSED_CROWN, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .items([
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
                ItemId::SANGE_AND_YASHA,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(550).held().no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks Cursed Crown.
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.observe(foe).has_effect(Ef::CURSED_CROWN).assert_false();

    // 2. Lotus Orb reflects Cursed Crown back onto Dark Willow AND applies to Lion.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.observe(foe).has_effect(Ef::CURSED_CROWN).assert_true();
    s.observe(d).has_effect(Ef::CURSED_CROWN).assert_true();

    // 3. Basic dispel removes Cursed Crown early with NO stun!
    s.basic_dispel_debuffs(d);
    s.basic_dispel_debuffs(foe);
    s.observe(d).has_effect(Ef::CURSED_CROWN).assert_false();
    s.observe(foe).has_effect(Ef::CURSED_CROWN).assert_false();
    s.advance(4.2.s());
    s.observe(foe).stunned.assert_false();
    s.observe(d).stunned.assert_false();

    // 4. Status Resistance (Sange & Yasha 20% SR): countdown stays 4.0s, stun shortened to 2.4 * 0.8 = 1.92s!
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(3.7.s());
    s.observe(foe).stunned.assert_false();
    s.advance(450.ms()); // t=4.15s: stunned
    s.observe(foe).stunned.assert_true();
    s.advance(1.9.s()); // ~2.05s post-trigger (> 1.92s SR stun, < 2.4s base stun)
    s.observe(foe).stunned.assert_false();
    // Nearby ally without SnY is STILL stunned at 2.05s (< 2.4s)!
    s.observe(ally_near).stunned.assert_true();
    s.wait_status_end(ally_near, StatusFlags::STUNNED);

    // 5a. Activating BKB on primary performs Basic Dispel -> removes Cursed Crown with NO stun on anyone!
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(500.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).has_effect(Ef::CURSED_CROWN).assert_false();
    s.advance(3.7.s());
    s.observe(foe).stunned.assert_false();
    s.observe(ally_near).stunned.assert_false();

    // 5b. Cast Cursed Crown on non-BKB ally_near while foe is BKB'd -> ally_near IS stunned, BKB'd foe is NOT!
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, ally_near).until_cast();
    s.advance(4.2.s());
    s.observe(ally_near).stunned.assert_true();
    s.observe(foe).stunned.assert_false();
    s.wait_status_end(ally_near, StatusFlags::STUNNED);

    // 6. Caster dying during 4.0s countdown: Cursed Crown STILL pops and stuns ally_near!
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, ally_near).until_cast();
    s.advance(500.ms());
    s.hero(d).suicide();
    s.wait_death(d);
    s.advance(3.7.s());
    s.observe(ally_near).stunned.assert_true();
}

#[test]
fn cursed_crown_shard_cd_expiry_and_dispel_brambles() {
    // Shard: -1.5s CD (11.0 -> 9.5s), spawns 4 brambles at 175u radius on early dispel AND on expiry.
    let (mut s, [d, foe, bystander]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::BRAMBLE_MAZE, 2), (Ab::CURSED_CROWN, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(525) // exactly 175u east of foe (where Shard bramble spawns!)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Shard CD = 9.5s; early Basic Dispel spawns brambles at 175u (rooting bystander) with NO stun!
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.observe(d)
        .ability(Ab::CURSED_CROWN)
        .cooldown
        .assert_in(Interval::data(
            "Shard Cursed Crown 9.5s CD",
            9.1.s()..=9.55.s(),
        ));
    s.advance(300.ms());
    s.basic_dispel_debuffs(foe);
    s.observe(foe).stunned.assert_false();
    s.advance(500.ms());
    s.observe(bystander).rooted.assert_true();
    s.wait_effect_end(bystander, Ef::BRAMBLE_MAZE_ROOT);
    s.advance(4.2.s()); // wait Shard brambles (4.0s duration) to expire

    // 2. Natural 4.0s expiry: stuns foe AND spawns Shard brambles rooting bystander!
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(4.3.s());
    s.observe(foe).stunned.assert_true();
    s.observe(bystander).rooted.assert_true();
}

#[test]
fn cursed_crown_shard_skips_brambles_when_bramble_maze_unlearned() {
    // Live Dota 7029: when Dark Willow owns Shard + Cursed Crown R4 but Bramble Maze is LEVEL 0,
    // dispelling Cursed Crown spawns NO brambles (bystander.rooted == false).
    let (mut s, [d, foe, bystander]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::CURSED_CROWN, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(525) // 175u east of foe
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Bramble Maze level 0 -> no brambles spawn.
    s.observe(d).ability(Ab::BRAMBLE_MAZE).level.assert_eq(0);
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(300.ms());
    s.basic_dispel_debuffs(foe);
    s.advance(600.ms());
    s.observe(bystander).rooted.assert_false();

    // Positive control: once Bramble Maze L1 is learned, Shard DOES spawn brambles and roots bystander!
    s.hero(d)
        .learn(Ab::BRAMBLE_MAZE, 1)
        .refresh_hero(true, true);
    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(300.ms());
    s.basic_dispel_debuffs(foe);
    s.advance(600.ms());
    s.observe(bystander).rooted.assert_true();
}

#[test]
fn cursed_crown_target_death_does_not_trigger_aoe_stun_or_shard_brambles() {
    // Live Dota 7029: if the Cursed Crown target dies during the 4s countdown, neither the AoE stun
    // nor Aghanim's Shard brambles trigger on nearby allies.
    let (mut s, [d, foe, bystander]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::BRAMBLE_MAZE, 1), (Ab::CURSED_CROWN, 4)])
            .shard()
            .item("item_dagon_5")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(450)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(d).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(500.ms());
    s.hero(d).use_item_on("item_dagon_5", foe).until_cast();
    s.wait_death(foe);
    s.advance(4.2.s());
    s.observe(bystander).stunned.assert_false();
    s.observe(bystander).rooted.assert_false();
}

/// Live 7029: Dark Willow Cursed Crown `4.0s` countdown delay ignores Status
/// Resistance (does NOT detonate early at `3.36s` against Sange & Yasha; already guarded by
/// `Resist::Fixed` on `dark_willow/definition.rs`).
#[test]
fn cursed_crown_delay_ignores_status_resistance() {
    let (mut s, [dw, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .learn(Ab::CURSED_CROWN, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(dw)
        .cast_on(Ab::CURSED_CROWN, foe)
        .until_effect(foe, Ef::CURSED_CROWN);
    // 4.0s fixed countdown: at +3.6s (> 3.36s SR-cut), countdown must still be ticking (NOT stunned yet!).
    s.advance(3.6.s());
    s.observe(foe).has_effect(Ef::CURSED_CROWN).assert_true();
    s.observe(foe).stunned.assert_false();
}

/// The Shard's brambles are Bramble Maze's own and stand for its 12 s.
#[test]
#[ignore = "pv3 RED: Cursed Crown's Shard brambles stand for Bramble Maze's 12 s (live; dotaoss 4 s)"]
fn cursed_crown_shard_brambles_stand_as_long_as_the_mazes() {
    let (mut s, [willow, foe, walker]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::BRAMBLE_MAZE, 2), (Ab::CURSED_CROWN, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1500)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(willow).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(300.ms());
    s.basic_dispel_debuffs(foe);

    // One bramble grows 175 east of the target. Ten seconds on it still catches who steps there.
    s.advance(10.s());
    s.observe(walker).rooted.assert_false();
    s.hero(walker).at(arena_east(525)).hold();
    s.advance(300.ms());
    s.observe(walker).rooted.assert_true();
}

/// A bramble catches whoever stands nearest to it, a creep before a hero farther off.
#[test]
#[ignore = "pv3 RED: a bramble catches the nearest enemy, creep or hero (live the creep 5 away before the hero 70 away; dotaoss the hero)"]
fn a_bramble_catches_the_nearest_enemy_creep_or_hero() {
    let (mut s, [willow, foe, hero]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::BRAMBLE_MAZE, 2), (Ab::CURSED_CROWN, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(595)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    // The Shard's bramble grows 175 east of the target: 5 from the creep, 70 from the hero, and it
    // reaches 90.
    let creep = s.spawn_demo_melee_creep(willow, Team::Dire, arena_east(530));
    s.unit(creep).hold();
    s.hero(willow).cast_on(Ab::CURSED_CROWN, foe).until_cast();
    s.advance(300.ms());
    s.basic_dispel_debuffs(foe);
    s.advance(500.ms());
    s.observe(hero).rooted.assert_false();
    s.observe(creep).rooted.assert_true();
}
