//! Spirit Siphon (`death_prophet_spirit_siphon`) tests (7.42a build 7029).

use dotaoss_core::Talent;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{dp_passive_vs, dp_vs};

#[test]
fn spirit_siphon_all_four_ranks_charges_and_r4_hero_damage() {
    // Ranks 1..=4: charges [1, 2, 3, 4], DPS [25, 50, 75, 100], duration 6.0s, 0.25s tick interval.
    let (mut s, [d, axe]) = dp_passive_vs(HeroId::AXE, 300, 15, &[(Ab::SPIRIT_SIPHON, 1)]);
    s.hero(axe).item(ItemId::HEART);
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(1);
    s.hero(d).learn(Ab::SPIRIT_SIPHON, 1);
    s.hero(d).refresh();
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(2);
    s.hero(d).learn(Ab::SPIRIT_SIPHON, 1);
    s.hero(d).refresh();
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(3);
    s.hero(d).learn(Ab::SPIRIT_SIPHON, 1);
    s.hero(d).refresh();
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(4);

    // R4 100 DPS over 2.1s on L1 Axe: 8 ticks * ~18.4 = ~147..=168.
    let m4 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, axe)
        .until_effect(axe, Ef::SPIRIT_SIPHON_SLOW);
    s.advance(2.1.s());
    s.observe_damage_since(m4, axe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_in(Interval::data("R4 Siphon 2.1s on L1 Axe", 144..=168));
}

#[test]
fn spirit_siphon_r1_creep_full_six_second_timeline() {
    // Full 6.0s timeline on 0% MR melee creep at R1 (25 DPS -> ceil(6.25)=7/tick * 24 ticks = 168 total).
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 1500, 15, &[(Ab::SPIRIT_SIPHON, 1)]);
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::SPIRIT_SIPHON, creep).until_cast();
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(0);

    // Mid-beat reads: 0.85s (3 ticks = 21), 2.35s (9 ticks = 63), 4.35s (17 ticks = 119), 6.55s (24 ticks = 168).
    s.advance(850.ms());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_eq(21);

    s.advance(1.5.s()); // 2.35s
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_eq(63);

    s.advance(2.s()); // 4.35s
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_eq(119);

    s.advance(2.2.s()); // 6.55s (past 6.0s expiry)
    s.observe(creep)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_false();
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_eq(168);
}

#[test]
fn spirit_siphon_heals_pre_mitigation_and_pierces_bkb() {
    // Live Dota 7029: Spirit Siphon pierces BKB for reduced magical damage (~64 in 2.1s R4)
    // AND heals DP for full pre-mitigation damage (200 HP + ~14 L15 natural regen = 214 HP)!
    let (mut s, [d, axe]) = dp_passive_vs(HeroId::AXE, 300, 15, &[(Ab::SPIRIT_SIPHON, 4)]);
    s.hero(axe).item(ItemId::HEART).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.set_hp(d, 400);
    let hp0 = s.observe(d).hp;
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, axe)
        .until_effect(axe, Ef::SPIRIT_SIPHON_SLOW);
    s.advance(2.1.s());

    s.observe_damage_since(m, axe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_in(Interval::data("R4 Siphon 2.1s through BKB (~64)", 54..=70));

    (s.observe(d).hp - hp0).assert_in(Interval::data(
        "DP pre-mitigation heal (200) + 2.1s L15 regen (~14) = 214",
        208..=222,
    ));
}

#[test]
fn spirit_siphon_break_range_aether_lens_and_invisible_target() {
    // Cast range = 500, buffer = 250 -> break range = 750u.
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 350, 15, &[(Ab::SPIRIT_SIPHON, 4)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::SHADOW_BLADE);

    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);

    // 1. Inside break range (720u): link stays active; past 750u (780u): breaks!
    s.hero(foe).at(arena_east(720)).hold();
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();
    s.hero(foe).at(arena_east(780)).hold();
    s.wait_effect_end(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.observe(foe)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_false();

    // 2. With Aether Lens (+225 cast range): break range becomes 500 + 225 + 250 = 975u.
    s.hero(d).item(ItemId::AETHER_LENS).refresh();
    s.hero(foe).at(arena_east(680)).hold();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.hero(foe).at(arena_east(940)).hold();
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();

    // 3. Shadow Blade invisibility does NOT break Spirit Siphon.
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(400.ms());
    s.observe(foe).invisible.assert_true();
    s.observe(foe)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();

    // 4. Past 975u (1020u): link breaks!
    s.hero(foe).at(arena_east(1020)).hold();
    s.wait_effect_end(foe, Ef::SPIRIT_SIPHON_SLOW);
}

#[test]
fn spirit_siphon_scepter_max_hp_dps_and_attack_speed_steal_cadence() {
    // Use ranged Lion (0 damage block, 3 armor) with 2x Heart (1960 HP -> 2% = 39.2 extra DPS) + Moon Shard.
    let (mut s, [d, foe]) = dp_vs(HeroId::LION, 250, 15, &[(Ab::SPIRIT_SIPHON, 4)]);
    s.hero(d).scepter();
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_moon_shard");
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.observe(d).has_effect(Ef::SPIRIT_SIPHON).assert_true();
    s.advance(2.1.s());
    // 8 ticks of (100 + 2% * 1960 = 139.2 DPS) / 4 * 0.73 = 203..=236.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_in(Interval::data(
            "R4 Scepter Siphon 2.1s (139.2 DPS * 0.73) on 1960-HP Lion",
            195..=240,
        ));

    // Attack cadence check on DP (+120 stolen AS!): L15 DP hits Lion (~84..=92 post-3-armor) 4 times in 2.1s.
    let m_atk = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.advance(2.1.s());
    s.hero(d).stop();
    s.observe_damage_since(m_atk, foe)
        .by_attack()
        .assert_in(Interval::data(
            "DP with +120 stolen AS lands 4 attacks (~85 each) on Lion in 2.1s after first hit",
            320..=385,
        ));
}

#[test]
fn spirit_siphon_victim_cyclone_pauses_and_resumes_drain() {
    let (mut s, [d, axe]) = dp_passive_vs(HeroId::AXE, 250, 15, &[(Ab::SPIRIT_SIPHON, 4)]);
    s.hero(axe).item(ItemId::CYCLONE).item(ItemId::HEART);

    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, axe)
        .until_effect(axe, Ef::SPIRIT_SIPHON_SLOW);
    s.hero(axe).use_item_on(ItemId::CYCLONE, axe).until_cast();
    s.wait_status(axe, StatusFlags::INVULNERABLE);
    let m_inv = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_inv, axe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_eq(0);
    s.wait_status_end(axe, StatusFlags::INVULNERABLE);
    let m_after = s.checkpoint();
    s.advance(1.1.s());
    s.observe_damage_since(m_after, axe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_in(Interval::data(
            "Siphon resumes after victim Cyclone",
            68..=95,
        ));
}

#[test]
fn spirit_siphon_continues_draining_during_caster_self_cyclone() {
    // Control: while DP is on the ground, R4 Siphon drains Axe over 1.0s (~73..=95).
    // While DP self-Cyclones (Eul's): live Dota 7029 keeps draining Axe (~110 over 1.6s);
    // dotaoss suppresses ticks whenever caster is invulnerable (0 damage).
    let (mut s, [d, axe]) = dp_passive_vs(HeroId::AXE, 250, 15, &[(Ab::SPIRIT_SIPHON, 4)]);
    s.hero(d).item(ItemId::CYCLONE);
    s.hero(axe).item(ItemId::HEART);

    let m_ctrl = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, axe)
        .until_effect(axe, Ef::SPIRIT_SIPHON_SLOW);
    s.advance(1.1.s());
    s.observe_damage_since(m_ctrl, axe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_in(Interval::data(
            "Control: R4 Siphon drains while DP grounded",
            68..=95,
        ));

    s.hero(d).use_item_on(ItemId::CYCLONE, d).until_cast();
    s.wait_status(d, StatusFlags::INVULNERABLE);
    let m_self_cyc = s.checkpoint();
    s.advance(1.6.s());
    s.observe_damage_since(m_self_cyc, axe)
        .by_ability(Ab::SPIRIT_SIPHON)
        .assert_in(Interval::data(
            "DP self-Cyclone keeps draining victim during Eul's",
            90..=135,
        ));
}

#[test]
fn spirit_siphon_undispellable_linkens_lotus_l15_restore_and_dual_targets() {
    let (mut s, [d, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(15)
            .learn(Ab::SPIRIT_SIPHON, 2)
            .talent(Talent::SpiritSiphonChargeRestore), // 35s - 8s = 27s restore
        Seat::dire(HeroId::AXE)
            .east(300)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).offset(300, 150).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Linken's blocks Siphon and spends 1 charge (2 -> 1).
    s.hero(d).cast_on(Ab::SPIRIT_SIPHON, foe1).until_cast();
    s.advance(200.ms());
    s.observe(foe1)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_false();
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(1);

    // 2. L15 talent -8s restore time (27s): 26.5s still 1 charge, 27.7s back to 2 charges.
    s.advance(26.3.s());
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(1);
    s.advance(1.2.s());
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(2);

    // 3. Lotus Orb reflects Siphon back onto DP.
    s.hero(foe1).backpack(ItemId::LINKENS_SPHERE, 0);
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe1)
        .until_effect(foe1, Ef::SPIRIT_SIPHON_SLOW);
    s.advance(200.ms());
    s.observe(d)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();

    // 4. Strong dispel does NOT remove Spirit Siphon.
    s.strong_dispel_debuffs(foe1);
    s.advance(100.ms());
    s.observe(foe1)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();

    // 5. Can siphon foe2 simultaneously while siphoning foe1.
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe2)
        .until_effect(foe2, Ef::SPIRIT_SIPHON_SLOW);
    s.observe(foe1)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();
    s.observe(foe2)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();
}

#[test]
fn spirit_siphon_death_breaks_link_and_charges_tick_while_dead() {
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 300, 15, &[(Ab::SPIRIT_SIPHON, 1)]);
    s.hero(d)
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(0);

    // DP dies: link immediately breaks on foe.
    s.hero(d).suicide();
    s.wait_death(d);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_false();

    // Wait 10s while dead, respawn, then 25.5s later (35.5s total) charge restores to 1!
    s.advance(10.s());
    s.hero(d).respawn();
    s.advance(200.ms());
    s.observe(d).alive.assert_true();
    s.advance(24.3.s());
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(0);
    s.advance(1.2.s());
    s.observe(d).ability(Ab::SPIRIT_SIPHON).charges.assert_eq(1);
}

/// Live 7029 (`P28`–`P39`): Death Prophet Spirit Siphon tether (`6.0s`) ignores Status Resistance
/// (`death_prophet/definition.rs` omits `.with_fixed_duration()`).
#[test]
#[ignore = "pv3 RED: R4-068 Death Prophet Spirit Siphon tether duration is shortened by Status Resistance (death_prophet/definition.rs)"]
fn spirit_siphon_tether_ignores_status_resistance() {
    let (mut s, [dp, foe]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(7)
            .learn(Ab::SPIRIT_SIPHON, 4),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(dp)
        .cast_on(Ab::SPIRIT_SIPHON, foe)
        .until_effect(foe, Ef::SPIRIT_SIPHON_SLOW);
    // 6.0s fixed duration: at +5.4s (> 5.04s SR-cut), Spirit Siphon must still be active!
    s.advance(5.4.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_SIPHON_SLOW)
        .assert_true();
}
