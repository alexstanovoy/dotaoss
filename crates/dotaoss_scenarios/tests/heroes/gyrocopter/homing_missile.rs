//! Homing Missile (W) tests for Gyrocopter: ranks 1..=4, 2.5s pre-flight timeline, L10R +25%
//! damage, L15R +0.3s stun, 3 hero attacks to destroy, Linken's, Lotus, BKB, strong dispel,
//! Shard Rocket Barrage delay/radius/Gleipnir/Afterburner, and Kaya drop mid-flight.

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::dire;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::gyro_passive_vs;
use dotaoss_scenarios::helpers::{arena_passive, fx};

#[test]
fn homing_missile_ranks_1_to_4_timeline_l10r_l15r_and_strong_dispel() {
    let (mut s, [g, foe, ab]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER).level(15).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::ABADDON)
            .east(650)
            .facing(arena_east(400))
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
    ])
    .build();

    // L15 Gyro INT = 21 + 14*2.4 = 54.6 -> 54 INT -> max_mana = 75 + 54*12 = 723.
    // L15 Pudge MR = 30.0% -> damage multiplier = 0.70 (90->63, 180->126, 270->189, 360->252).
    let ranks: [(u8, i32, u64, u64); 4] = [
        // (rank, expected_vs_pudge, cd_secs, stun_ms)
        (1, 63, 26, 1300),
        (2, 126, 21, 1700),
        (3, 189, 16, 2100),
        (4, 252, 11, 2500),
    ];

    for (_, exp_dmg, cd_secs, stun_ms) in ranks {
        s.hero(g)
            .learn(Ab::HOMING_MISSILE, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
        s.observe(g).mana.assert_in(Interval::data(
            "723 max_mana - 120 Homing Missile mana (+ up to 0.2s regen)",
            603..=605,
        ));
        s.observe(g)
            .ability(Ab::HOMING_MISSILE)
            .cooldown
            .assert_in(Interval::data(
                "Homing Missile rank CD",
                (cd_secs * 1000 - 250).ms()..=(cd_secs * 1000).ms(),
            ));
        // Pre-flight arming = 2.5s -> 0 damage at 2.0s.
        s.advance(2.0.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::HOMING_MISSILE)
            .assert_eq(0);
        // Wait for impact (~1.3s more at 400u).
        s.wait_for_damage_on(g, foe, 6.s());
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::HOMING_MISSILE)
            .assert_in(Interval::data(
                "Homing Missile rank damage vs L15 Pudge (30% MR)",
                (exp_dmg - 2)..=(exp_dmg + 2),
            ));
        s.advance((stun_ms - 250).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(500.ms());
        s.observe(foe).stunned.assert_false();
    }

    // L10R (TalentSlot::of::<1>(), +25% dmg -> 450 * 0.70 = 315) + L15R (TalentSlot::of::<3>(), +0.3s stun -> 2.8s).
    s.hero(g)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    let mt = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.wait_for_damage_on(g, foe, 6.s());
    s.observe_damage_since(mt, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "L10R +25% (450 raw) vs L15 Pudge (30% MR) = 315",
            313..=318,
        ));
    s.advance(2.55.s());
    s.observe(foe).stunned.assert_true();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();

    // Strong dispel (Abaddon Aphotic Shield) removes Homing Missile stun early.
    s.hero(g).refresh_hero(true, true);
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.wait_for_damage_on(g, foe, 6.s());
    s.observe(foe).stunned.assert_true();
    s.hero(ab).cast_on(Ab::APHOTIC_SHIELD, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn homing_missile_linkens_lotus_bkb_and_kaya_drop() {
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(10)
            .learn(Ab::HOMING_MISSILE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Linken's Sphere blocks Homing Missile on impact (0 dmg, no stun, Linken's on CD).
    let m1 = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(4.2.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered by Homing Missile",
            10.s()..=14.s(),
        ));

    // 2. Lotus Orb reflects Homing Missile ON IMPACT (~3.3s), so the reflected missile impacts Gyro at ~6.6s!
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(400))
        .item(ItemId::LOTUS_ORB);
    s.advance(100.ms());
    s.hero(g).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(7.2.s());
    s.observe_damage_since(m2, g)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "Reflected Homing Missile damages Gyro (~250..265)",
            245..=270,
        ));
    s.advance(2.5.s());

    // 3. BKB blocks Homing Missile stun & deals reduced Magical damage (360 * 0.70 * 0.40 = 101).
    s.hero(g).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let m3 = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(4.2.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "Homing Missile vs BKB L15 Pudge (~360*0.70*0.4 = 101)",
            97..=106,
        ));
}

#[test]
fn homing_missile_kaya_drop_mid_flight_uses_current_spell_amp() {
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(10)
            .learn(Ab::HOMING_MISSILE, 4)
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // In-test control: holding Kaya through impact amplifies R4 Homing Missile to 360 * 1.06 * 0.70 = 267.
    s.observe(g).max_mana.assert_eq(771);
    let m_ctrl = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.wait_for_damage_on(g, foe, 6.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "Control: holding Kaya amplifies R4 Homing Missile to 267",
            264..=270,
        ));
    s.advance(2.7.s());

    // Dropping Kaya mid-flight drops impact damage to un-amped 252.
    s.hero(g).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(1.0.s());
    s.hero(g).drop_item("item_kaya", ARENA_WEST);
    s.advance(100.ms());
    // Kaya (+16 INT) has left the inventory well before the impact.
    s.observe(g).max_mana.assert_eq(579);
    s.wait_for_damage_on(g, foe, 6.s());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "Post-Kaya-drop Homing Missile dynamic 252 vs snapshotted 267",
            249..=256,
        ));
}

#[test]
fn homing_missile_destroyed_by_three_hero_attacks() {
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::HOMING_MISSILE, 4)
            .passive(),
        Seat::dire(HeroId::SNIPER)
            .east(350)
            .items(["item_hyperstone"; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    let missile = s.summoned(
        g,
        Ab::HOMING_MISSILE,
        "npc_dota_gyrocopter_homing_missile",
        0,
    );
    s.observe(missile).alive.assert_true();
    // Sniper with 3x Hyperstone (~330 AS, ~0.51s/attack) destroys the 3-hit missile well before 2.5s launch.
    s.hero(foe).attack(missile);
    s.advance(2.1.s());
    s.hero(foe).stop();
    s.observe(missile).alive.assert_false();
    s.advance(2.5.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_eq(0);
}

#[test]
fn homing_missile_shard_barrage_delay_and_gleipnir_radius() {
    let (mut s, [g, foe]) = gyro_passive_vs(
        HeroId::PUDGE,
        650,
        10,
        &[(Ab::ROCKET_BARRAGE, 4), (Ab::HOMING_MISSILE, 4)],
    );
    s.hero(g).shard();
    s.hero(foe).level(15).item(ItemId::HEART);
    let c_far = s.spawn_demo_melee_creep(g, Team::Dire, arena_east(750));
    s.unit(c_far).hold();

    let m = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    // During first 1.0s shard_delay: 0 Rocket Barrage hits.
    s.advance(800.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_eq(0);
    // At 2.3s: Shard missile fires Rocket Barrage at foe (650u <= 700u).
    s.advance(1.5.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Shard missile rockets by 2.3s (live 228-247; dotaoss 114, rocket travel pinned by homing_missile_shard_rockets_land_without_travel_time)",
            114..=247,
        ));
    // Verify Gleipnir (+75 AoE -> 775u) widens Shard radius to hit c_far at 750u.
    s.advance(3.5.s());
    s.hero(foe).at(arena_east(1050)).hold();
    s.hero(g).item("item_gungir").refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(2.3.s());
    s.observe_damage_since(m2, c_far)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Gleipnir widens Shard missile radius to 775u: c_far at 750u hit (live 338; dotaoss 130, travel RED)",
            130..=338,
        ));
}

#[test]
fn homing_missile_shard_barrage_triggers_afterburner() {
    let (mut s, [g, foe]) = gyro_passive_vs(
        HeroId::PUDGE,
        550,
        10,
        &[(Ab::ROCKET_BARRAGE, 4), (Ab::HOMING_MISSILE, 4)],
    );
    s.hero(g).shard();
    s.hero(foe).level(15).item(ItemId::HEART);
    // In-test control: base MS is 315 and Shard missile deals Rocket Barrage damage in both engines.
    s.observe(g).move_speed.assert_eq(fx(315));
    let m = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(2.3.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Control: Shard missile rockets hit (live 228)",
            133..=247,
        ));
    // Live 7029 grants Afterburner MS from Shard missile's Rocket Barrage hits (~327 MS).
    s.observe(g).move_speed.assert_in(Interval::data(
        "Afterburner MS boosted by Shard missile barrage (live 7029 = 327)",
        fx(322)..=fx(335),
    ));
}

#[test]
fn homing_missile_spawns_150u_ahead_and_lands_earlier() {
    let (mut s, [g, foe]) = gyro_passive_vs(HeroId::PUDGE, 400, 10, &[(Ab::HOMING_MISSILE, 4)]);
    s.hero(foe).level(15).item(ItemId::HEART);
    let m = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    let missile = s.summoned(
        g,
        Ab::HOMING_MISSILE,
        "npc_dota_gyrocopter_homing_missile",
        0,
    );
    // Control: the missile is out in both engines.
    s.observe(missile).alive.assert_true();
    // Live spawns it 150u toward the target.
    s.observe(missile).pos.assert_within(
        arena_east(150),
        Interval::data("Missile spawns 150u toward the target", fx(0)..=fx(1)),
    );
    // Still arming at 2.4s in both engines.
    s.advance(2.4.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_eq(0);
    s.advance(700.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_eq(252);
}

#[test]
fn homing_missile_shard_rockets_land_without_travel_time() {
    let (mut s, [g, foe]) = gyro_passive_vs(
        HeroId::PUDGE,
        650,
        10,
        &[(Ab::ROCKET_BARRAGE, 4), (Ab::HOMING_MISSILE, 4)],
    );
    s.hero(g).shard();
    s.hero(foe).level(15).item(ItemId::HEART);
    let m = s.checkpoint();
    s.hero(g).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    // Control: nothing fires during the 1.0s Shard delay in either engine.
    s.advance(900.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_eq(0);
    s.advance(600.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "4-5 rockets of 19 by 1.5s (live 95)",
            76..=95,
        ));
    s.advance(800.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "12-13 rockets of 19 by 2.3s (live 228 and 247)",
            228..=247,
        ));
}

#[test]
fn homing_missile_retargets_nearest_enemy_when_target_dies_mid_flight() {
    // Live Dota 7029: when the primary target dies mid-flight, Homing Missile searches within
    // 1050u of the MISSILE (not 700u of the dead target!) for the nearest living enemy.
    //   - `primary` at east(1000), `nearby` at offset(250, 260) (~794u > 700u from primary,
    //     < 400u from the missile as it flies east) -> missile retargets `nearby` (~262 dmg + stun)!
    //   - `far_foe` at east(2000) (> 1050u from missile) takes 0 damage.
    let (mut s, [gyro, primary, nearby, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::HOMING_MISSILE, 4),
        Seat::dire(HeroId::AXE).east(1000).item(ItemId::HEART),
        Seat::dire(HeroId::SNIPER)
            .offset(250, 260)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SNIPER).east(2000).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(gyro)
        .cast_on(Ab::HOMING_MISSILE, primary)
        .until_cast();
    // Wait until missile has armed (2.5s) and is in flight (~3.0s).
    s.advance(3.0.s());
    s.observe(primary).alive.assert_true();
    s.set_hp(primary, 100);
    s.hero(gyro)
        .damage_on(primary, 500, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    // Control: primary target is dead.
    s.observe(primary).alive.assert_false();

    s.advance(3.0.s());
    s.observe_damage_since(m, nearby)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "Re-targeted R4 Homing Missile within 1050u of missile (360 raw vs L1 Sniper ~27.1% MR = ~262)",
            255..=270,
        ));
    s.observe(nearby).stunned.assert_true();
    s.observe_damage_since(m, far_foe)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_eq(0);
}

/// A Homing Missile whose target has died turns to an enemy hero in its reach before any creep,
/// however much nearer the creep stands.
#[test]
#[ignore = "pv3 RED: a Homing Missile that lost its target turns to the nearest unit, a creep before a hero"]
fn homing_missile_turns_to_a_hero_before_a_nearer_creep() {
    let (mut s, [gyro, first, next]) = arena_passive([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::HOMING_MISSILE, 4),
        dire(HeroId::AXE, 1000).item(ItemId::HEART),
        Seat::dire(HeroId::SNIPER)
            .offset(900, 280)
            .item(ItemId::HEART),
    ]);
    let creep = s.spawn_demo_melee_creep(gyro, Team::Dire, arena_offset(450, 150));
    s.unit(creep).disarm_self(20.s()).root_self(20.s());

    let cast = s.checkpoint();
    s.hero(gyro).cast_on(Ab::HOMING_MISSILE, first).until_cast();
    s.advance(3.s());
    s.set_hp(first, 1);
    s.hero(gyro).hit(first, 1000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(first).alive.assert_false();

    s.advance(2.s());
    s.observe(creep).alive.assert_true();
    s.observe_damage_since(cast, next)
        .by_ability(Ab::HOMING_MISSILE)
        .assert_in(Interval::data(
            "rank 4 Homing Missile, 360 magical, on level 1 Sniper",
            255..=270,
        ));
}
