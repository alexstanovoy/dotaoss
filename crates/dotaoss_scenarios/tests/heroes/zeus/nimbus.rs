//! Nimbus (D, Scepter) interval, global cast, target selection, talent/Static Field inheritance, and hit count tests.

use super::*;
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

#[test]
fn nimbus_scepter_cost_cooldown_global_range_and_unlearned_bolt() {
    // Scepter grants Nimbus: 275 mana, 45s CD, global range, 0 dmg when Lightning Bolt is unlearned.
    // L6 Zeus: INT = 23 + floor(5*3.3 = 16.5) = 39 -> 75 + 39*12 = 543 max_mana.
    let (mut s, [z, foe]) = duel(me().level(6).scepter(), target_pudge(2500));
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(2500)).until_cast();
    s.observe(z).mana.assert_eq(543 - 275);
    s.observe(z).ability(Ab::NIMBUS).cooldown.assert_eq(45.s());
    s.advance(700.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
}

#[test]
fn nimbus_strikes_immediately_then_every_2_5s_unchanged_by_octarine_core() {
    // Nimbus fires immediately on spawn (0s), then at 2.5s (not before 2.2s even with Octarine Core).
    let (mut s, [z, axe]) = duel(
        me().level(12)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .scepter()
            .item("item_octarine_core"),
        target_axe(250).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(250)).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("1 strike: 380 * 0.7275 = 276.45", 276..=277));
    s.advance(600.ms());
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("2 strikes: 2 * 276.45 = 552.9", 552..=554));
}

#[test]
fn nimbus_strikes_nearer_enemy_creep_before_farther_enemy_hero() {
    let (mut s, [z, axe]) = duel(
        me().level(12).learn(Ab::LIGHTNING_BOLT, 4).scepter(),
        target_axe(350),
    );
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(100));
    s.advance(33.ms());

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, ARENA_WEST).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(380);
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
}

#[test]
fn nimbus_inherits_l20_ministun_static_field_and_bolt_level_up_mid_cloud() {
    // Nimbus inherits Lightning Bolt rank dynamically (including leveling mid-cloud),
    // L20L (+0.5s ministun -> 0.85s), and Static Field.
    let (mut s, [z, foe]) = duel(
        me().level(20)
            .learn(Ab::LIGHTNING_BOLT, 1)
            .talent("special_bonus_unique_zeus_3")
            .scepter(),
        target_pudge(400).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    // 1st strike at R1 (140 * 0.73 = 102.2 -> 102..=103) + Static Field + 0.85s ministun.
    let mark1 = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(400)).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("R1: 140 * 0.73 = 102.2", 102..=103));
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "cast-time strike reads HP before its bolt: 4.45% * 1700 * 0.73 = 55.22 (Dota 7029: 56)",
            55..=56,
        ));
    s.advance(250.ms()); // t=0.55s > 0.35s base ministun -> proves L20L inherited!
    s.observe(foe).stunned.assert_true();

    // Level Lightning Bolt to R4 mid-cloud: 2nd strike at t=2.5s deals R4 (380 * 0.73 = 277.4).
    s.hero(z).learn(Ab::LIGHTNING_BOLT, 3);
    let mark2 = s.checkpoint();
    s.advance(2.3.s());
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("R4: 380 * 0.73 = 277.4", 277..=278));
}

/// Live Dota 7.42a (build 7029): Scepter Nimbus fires single-target Lightning Bolts even when Zeus
/// has L25R (`special_bonus_unique_zeus_5`, `325 AoE Lightning Bolt`) — nearby creep takes `0`.
/// `dotaoss` calls `strike_lightning_bolt` directly (`systems/zeus.rs:390`) and deals `380` AoE to
/// the nearby creep.
#[test]
fn nimbus_does_not_inherit_l25_aoe_lightning_bolt() {
    let (mut s, [z, foe]) = duel(
        me().level(25)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .talent("special_bonus_unique_zeus_5")
            .scepter(),
        target_pudge(400).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(550)); // 150u from foe
    s.advance(33.ms());

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(400)).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
}

#[test]
fn nimbus_strike_does_not_trigger_linkens_sphere() {
    // Nimbus's bolt is no targeted cast: Linken's Sphere stays ready and the bolt lands
    // (Linken's +16 INT -> 29% MR: 380 * 0.71 = 269.8).
    let (mut s, [z, foe]) = duel(
        me().level(12).learn(Ab::LIGHTNING_BOLT, 4).scepter(),
        target_pudge(400).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_sphere",
        ]),
    );
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(400)).until_cast();
    s.advance(400.ms());
    s.observe(foe).item("item_sphere").cooldown.assert_eq(0.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.71 = 269.8", 269..=271));
}

/// Live Dota 7.42a (build 7029): Nimbus's Static Field reads the target's HP AFTER its bolt lands,
/// unlike a cast Lightning Bolt (which reads it before): L12 Zeus, full 1700 HP Pudge, bolt
/// `380 * 0.73 = 277.4`, then `4.05% * 1422.6 * 0.73 = 42.06` (Dota reports `41`). `dotaoss`
/// reuses `strike_lightning_bolt`, which applies Static Field before the bolt
/// (`systems/zeus.rs:178`): `4.05% * 1700 * 0.73 = 50.26`.
#[test]
fn nimbus_static_field_reads_target_hp_after_the_bolt() {
    let (mut s, [z, foe]) = duel(
        me().level(12).learn(Ab::LIGHTNING_BOLT, 4).scepter(),
        target_pudge(1500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    // The cloud's first strike at cast finds nobody; Pudge walks in at full HP for the second.
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(1000)).until_cast();
    s.hero(foe).at(arena_east(1150));
    let mark = s.checkpoint();
    s.advance(2.8.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "4.05% * (1700 - 277.4) * 0.73 = 42.06 (Dota 7029: 41)",
            41..=42,
        ));
}

/// Live Dota 7.42a (build 7029): Static Field keeps proccing on Nimbus strikes after Zeus dies
/// (`41`, read after the bolt as in `nimbus_static_field_reads_target_hp_after_the_bolt`).
/// `dotaoss` returns early from `apply_static_field` when the caster is dead
/// (`systems/zeus.rs:23`, `!self.alive(caster)`) and deals `0`.
#[test]
fn nimbus_static_field_still_procs_after_zeus_dies() {
    let (mut s, [z, foe]) = duel(
        me().level(12).learn(Ab::LIGHTNING_BOLT, 4).scepter(),
        target_pudge(1500).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(1000)).until_cast();
    s.hero(z).suicide();
    s.wait_death(z);
    s.hero(foe).at(arena_east(1150));
    let mark = s.checkpoint();
    s.advance(2.8.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data(
            "4.05% * (1700 - 277.4) * 0.73 = 42.06 (Dota 7029: 41)",
            41..=42,
        ));
}

#[test]
fn nimbus_strikes_invisible_enemy_and_continues_after_zeus_dies() {
    let (mut s, [z, foe]) = duel(
        me().level(12).learn(Ab::LIGHTNING_BOLT, 4).scepter(),
        target_pudge(400).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_invis_sword",
        ]),
    );
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);

    let mark1 = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(400)).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));

    // Kill Zeus; Nimbus continues delivering its 2.5s strike while Zeus is dead.
    s.hero(z).suicide();
    s.wait_death(z);
    let mark2 = s.checkpoint();
    s.advance(2.7.s());
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
}

#[test]
fn nimbus_bkb_reduced_damage_no_stun_and_refresher_stacks_two_clouds() {
    // Under BKB (60% MR), Nimbus strikes for 380 * 0.73 * 0.40 = 110.96 -> 110..=111 without stunning.
    let (mut s, [z, foe]) = duel(
        me().level(18)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .scepter()
            .item("item_refresher"),
        target_pudge(400).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
        ]),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let mark_bkb = s.checkpoint();
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(400)).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(mark_bkb, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 * 0.40 = 110.96", 110..=111));
    s.observe(foe).stunned.assert_false();

    // Refresher Orb spawns a second independent Nimbus cloud; both strike immediately after BKB.
    let (mut s2, [z2, foe2]) = duel(
        me().level(20)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .scepter()
            .item("item_refresher"),
        target_pudge(400).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    );
    let mark = s2.checkpoint();
    s2.hero(z2)
        .cast_on(Ab::NIMBUS, arena_east(400))
        .until_cast();
    s2.hero(z2).use_item("item_refresher").until_cast();
    s2.hero(z2)
        .cast_on(Ab::NIMBUS, arena_east(400))
        .until_cast();
    s2.advance(500.ms());
    s2.observe_damage_since(mark, foe2)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("2 clouds: 2 * 277.4 = 554.8", 554..=556));
}

#[test]
fn nimbus_melee_destroys_in_4_hits_and_ranged_destroys_in_8_hits() {
    // Melee hero deals 2 pips/hit to 8-pip Nimbus -> 4 hits total.
    // Axe L1 + Moon Shard (+140 AS): total AS = 100 + 18 + 140 = 258 -> 1.7 / 2.58 = 0.659s/hit.
    // Hit 1 at ~0.16s, Hit 2 at ~0.82s, Hit 3 at ~1.48s, Hit 4 (kill) at ~2.14s.
    let (mut s, [z, axe]) = duel(
        me().level(12).scepter().east(-800),
        target_axe(200).item("item_moon_shard"),
    );
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(300)).until_cast();
    let cloud = s.summoned(z, Ab::NIMBUS, "npc_dota_zeus_cloud", 0);
    let _ = s.hero(axe).attack(cloud);
    s.advance(1.8.s()); // After 3 hits, cloud is still alive (2 pips left).
    s.observe(cloud).alive.assert_true();
    s.wait_for_death(cloud, 2.s()); // 4th hit kills it.
    s.observe(cloud).alive.assert_false();

    // Ranged hero deals 1 pip/hit to 8-pip Nimbus -> 8 hits total.
    // Sniper L1 (27 AGI, 1.7 BAT) + Moon Shard (+140 AS) = 267 AS -> 0.637s/hit -> 7 hits ~4.0s, 8th ~4.65s.
    let (mut s2, [z2, sniper]) = duel(
        me().level(12).scepter().east(-800),
        dire(Hero::SNIPER, 200).item("item_moon_shard").passive(),
    );
    s2.hero(z2)
        .cast_on(Ab::NIMBUS, arena_east(350))
        .until_cast();
    let cloud2 = s2.summoned(z2, Ab::NIMBUS, "npc_dota_zeus_cloud", 0);
    let _ = s2.hero(sniper).attack(cloud2);
    s2.advance(3.5.s()); // Still alive after ~5-6 ranged hits.
    s2.observe(cloud2).alive.assert_true();
    s2.wait_for_death(cloud2, 4.s()); // 8th ranged hit kills it.
    s2.observe(cloud2).alive.assert_false();
}

#[test]
fn nimbus_kill_grants_zero_xp() {
    // Dota 7.42a build 7029 (`npc_dota_zeus_cloud`): BountyXP = 0; its gold is beside this in
    // `legacy_non_vscript.rs`.
    let (mut s, [z, axe]) = duel(
        me().level(12).scepter().east(-800),
        target_axe(200)
            .item("item_moon_shard")
            .item("item_moon_shard"),
    );
    s.hero(z).cast_on(Ab::NIMBUS, arena_east(300)).until_cast();
    let cloud = s.summoned(z, Ab::NIMBUS, "npc_dota_zeus_cloud", 0);
    let _ = s.hero(axe).attack(cloud);
    s.wait_for_death(cloud, 3.s());
    s.observe(axe).xp.assert_eq(0);
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// A Spirit Bear breaks a Nimbus as a melee hero does: two of its eight pips with a blow.
#[test]
#[ignore = "pv3 RED: a Spirit Bear breaks a quarter of a pip of a Nimbus with a blow"]
fn a_spirit_bears_blow_breaks_two_pips_of_a_nimbus() {
    let (mut s, [zeus, druid]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(20).scepter().no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(900)
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(zeus).cast_on(Ab::NIMBUS, arena_east(400));
    s.advance(400.ms());
    let cloud = s.summoned(zeus, Ab::NIMBUS, "npc_dota_zeus_cloud", 0);
    s.observe(cloud).hp.assert_eq(32);
    s.unit(bear).at(arena_east(520));
    s.unit(bear).attack(cloud);
    // Time for one blow: the next falls 23 ticks after it.
    s.advance(700.ms());
    s.observe(cloud).hp.assert_eq(24);
}

/// Static Field takes its share of the health a unit has as the spell finds it, under a Nimbus as
/// anywhere: 4% of 1440 with the first bolt, and 4% of what is left with the second.
#[test]
#[ignore = "pv3 RED: under a Nimbus, Static Field is reckoned after the bolt from its second strike on"]
fn nimbus_static_field_takes_its_share_before_every_bolt() {
    let (mut s, [zeus, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .level(12)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .scepter()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(1150)
            .level(12)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(zeus).cast_on(Ab::NIMBUS, arena_east(1000));
    s.advance(3.s());
    s.observe_damage(sven)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("two bolts of 380 less 29%", 535..=545));
    s.observe_damage(sven)
        .by_ability(Ab::STATIC_FIELD)
        .assert_in(Interval::data("42 and 33", 73..=77));
}

/// The 2.5 s of a Nimbus are the cooldown of its bolt: a cloud that has found nobody strikes the
/// first enemy to come under it at once.
#[test]
#[ignore = "pv3 RED: a Nimbus strikes on a beat of 2.5 s and not as an enemy comes under it"]
fn an_idle_nimbus_strikes_an_enemy_as_he_comes_under_it() {
    let (mut s, [zeus, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .level(12)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .scepter()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(2000)
            .level(12)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(zeus).cast_on(Ab::NIMBUS, arena_east(1000));
    s.advance(1400.ms());
    s.observe_damage(sven).assert_eq(0);
    s.hero(sven).at(arena_east(1150));
    s.advance(400.ms());
    s.observe_damage(sven)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_gt(0);
}
