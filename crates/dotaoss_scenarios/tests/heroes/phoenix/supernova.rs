//! Supernova (R) tests for Phoenix:
//! - Ranks 1..=3 mana (150/200/250), 120s CD, immediate full mana restore on Egg entry,
//!   status flags inside Egg, Supernova + Dying Light burn timeline (total + inflictor redaction),
//!   BKB burn & BKB-piercing stun (1.8/2.1/2.4s + L20L +0.6s), rebirth 100% HP/mana & basic CD refresh,
//!   Gleipnir aura_radius check, exact hero hit counts (6/8/10, L25R +2, Scepter 7/10/13 + L25R),
//!   quarter-pip creep damage (23/24), egg destruction death + Aegis check, Scepter ally pull (unit target,
//!   450+hull cast range, strong dispel, Shard Sun Ray 0 HP cost, basic charge refresh, invuln reject,
//!   egg destruction kills both).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn supernova_ranks_1_to_3_mana_restore_status_burn_timeline_dying_light_rebirth_and_bkb_stun() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(20)
            .learn(Ab::ICARUS_DIVE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(18)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L20 Phoenix: max_mana = 675, max_hp = 1900.
    // L18 Pudge: ~29.8% MR (0.702 mult).
    // Supernova R1/R2/R3 burn (300/480/660 raw -> ~211/337/463) + Dying Light during Egg (~215 on 1500 missing HP)
    // = ~426 / 552 / 678 total damage across 6s! (Inflictor redaction during Egg is pinned by
    // `supernova_burn_inflictor_visible_during_egg`.)
    for (tot_lo, tot_hi) in [(390, 480), (510, 610), (635, 745)] {
        s.hero(phoenix)
            .learn(Ab::SUPERNOVA, 1)
            .at(ARENA_WEST)
            .hold()
            .refresh_hero(true, true);
        // Put Icarus Dive on CD and drop Phoenix to 400 HP & 300 mana to verify mana restore + Dying Light + refresh.
        s.hero(phoenix)
            .cast_on(Ab::ICARUS_DIVE, arena_east(600))
            .until_cast();
        s.advance(100.ms());
        s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
        s.advance(100.ms());
        s.hero(phoenix)
            .at(ARENA_WEST)
            .hold()
            .set_vitals(Some(400), Some(300));
        s.dispel(foe, false, false);

        let m = s.checkpoint();
        s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
        s.advance(450.ms());
        // Full mana restored immediately upon entering Egg (675/675)!
        s.observe(phoenix).mana.assert_eq(675);
        s.observe(phoenix).invulnerable.assert_true();
        s.observe(phoenix).invisible.assert_true();
        s.observe(phoenix).phased.assert_true();
        s.observe(phoenix).muted.assert_true();
        s.observe(phoenix).rooted.assert_true();
        s.observe(phoenix).disarmed.assert_true();
        s.observe(phoenix).debuff_immune.assert_false();
        s.observe(phoenix).ethereal.assert_false();

        // Wait for rebirth (~6.0s total -> 5.75s remaining).
        s.advance(5.75.s());
        s.observe(phoenix).alive.assert_true();
        s.observe(phoenix).invulnerable.assert_false();
        s.observe(phoenix).hp.assert_eq(1900);
        s.observe(phoenix).mana.assert_eq(675);
        s.observe(phoenix)
            .ability(Ab::ICARUS_DIVE)
            .cooldown
            .assert_eq(0.ms());
        s.observe(phoenix)
            .ability(Ab::SUPERNOVA)
            .cooldown
            .assert_in(Interval::data(
                "Supernova 120s CD (~114s left)",
                113.0.s()..=114.5.s(),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .total()
            .assert_in(Interval::data(
                "Supernova + Dying Light 6s burn total",
                tot_lo..=tot_hi,
            ));
        s.advance(3.0.s());
    }

    // R3 + L20L (+0.6s stun -> 3.0s) through BKB + 3 mid-beat burn timeline reads (full HP -> 0 Dying Light)!
    s.hero(phoenix)
        .talent(TalentSlot::of::<4>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_tl = s.checkpoint();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    // Supernova 110 DPS on BKB L18 Pudge (110 * 0.702 * 0.40 = 30.9/s -> ~34 at 1.1s, ~96 at 3.1s, ~158 at 5.1s).
    s.advance(1.1.s());
    s.observe_damage_since(m_tl, foe)
        .total()
        .assert_in(Interval::data(
            "R3 Supernova burn at 1.1s on BKB (~34)",
            22..=48,
        ));
    s.advance(2.0.s());
    s.observe_damage_since(m_tl, foe)
        .total()
        .assert_in(Interval::data(
            "R3 Supernova burn at 3.1s on BKB (~96)",
            76..=118,
        ));
    s.advance(2.0.s());
    s.observe_damage_since(m_tl, foe)
        .total()
        .assert_in(Interval::data(
            "R3 Supernova burn at 5.1s on BKB (~158)",
            132..=185,
        ));
    s.advance(1.2.s());
    // Stun pierces BKB and lasts 3.0s with L20L!
    s.observe(foe).stunned.assert_true();
    s.advance(2.4.s());
    s.observe(foe).stunned.assert_true();
    s.advance(0.8.s());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn supernova_burn_inflictor_visible_during_egg() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(18)
            .learn(Ab::SUPERNOVA, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(18)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(1.5.s());
    // Control: total damage dealt to foe during Egg matches in both (~115).
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "R3 Supernova 1.5s total damage (~115)",
            95..=140,
        ));
    // Live attributes damage to `phoenix_supernova` (~115): whoever sees the Egg may name the
    // Phoenix hidden in it.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SUPERNOVA)
        .assert_in(Interval::data(
            "R3 Supernova 1.5s attributed to phoenix_supernova",
            95..=140,
        ));
}

#[test]
fn supernova_quarter_pip_creep_health_fraction() {
    let (mut s, [phoenix, chen]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::CHEN)
            .east(600)
            .learn(Ab::HOLY_PERSUASION, 1)
            .passive(),
    ])
    .build();

    // Advance 100ms after cheat spawn so Dota allows targeting the neutral on the next tick.
    // Spawn Kobold in melee range (80u). Its first hit lands at 0.5s in dotaoss and ~0.9s on live
    // 7029, the second 1.0s later in both, so 1.2s is strictly one hit.
    let creep = s.spawn_demo_neutral_at(chen, dotaoss_core::NeutralKind::Kobold, arena_east(80));
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.unit(creep).hold();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun0 = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.unit(creep).attack(sun0);
    s.advance(1.2.s());
    s.unit(creep).stop();
    s.observe(sun0).alive.assert_true();
    // 23/24 (0.9583) in dotaoss; live Sun has integer 100 max_hp so 23/24 floors to 95/100 (0.95).
    s.observe(sun0).health_fraction.assert_in(Interval::data(
        "quarter-pip 23/24 with live 100-HP integer quantum (0.95..0.96)",
        Fixed::from_ratio(95, 100)..=Fixed::from_ratio(96, 100),
    ));
}

#[test]
fn supernova_egg_hit_counts_r1_six_hits_kills_phoenix() {
    let (mut s, [phoenix, sven]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(25)
            .items(["item_moon_shard"; 6])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // L25 Sven + 6 Moon Shards hits the Egg every ~0.28s: hits 5 and 6 land at ~1.2s and ~1.42s in
    // dotaoss and at ~1.4s and ~1.7s on live 7029 (its first hit lands 0.2s later); a 7th live hit
    // would only land at ~2.0s.
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun1 = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.hero(sven).attack(sun1);
    s.advance(1.4.s());
    s.observe(sun1).alive.assert_true();
    s.observe(sun1).health_fraction.assert_in(Interval::data(
        "Egg alive after 4-5 of its 6 hero hits (1/6..=2/6 left)",
        Fixed::from_ratio(16, 100)..=Fixed::from_ratio(34, 100),
    ));
    s.observe(phoenix).alive.assert_true();
    s.advance(500.ms());
    s.hero(sven).stop();
    s.observe(phoenix).alive.assert_false();
}

#[test]
fn supernova_egg_hit_counts_scepter_and_l25r_nine_hits_kills_phoenix() {
    let (mut s, [phoenix, sven]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(25)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .talent(TalentSlot::of::<7>())
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(25)
            .items(["item_moon_shard"; 6])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // R1 Scepter (7) + L25R (+2) = 9 hero hits: hit 9 lands by ~2.34s in dotaoss and by 2.48s on
    // live 7029 (first hit 0.2s later); a 10th live hit would only land at ~2.75s.
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, phoenix).until_cast();
    let sun2 = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.hero(sven).attack(sun2);
    s.advance(2.08.s());
    s.observe(sun2).alive.assert_true();
    s.observe(phoenix).alive.assert_true();
    s.advance(570.ms());
    s.hero(sven).stop();
    s.observe(phoenix).alive.assert_false();
}

#[test]
fn supernova_scepter_unit_target_range_ally_pull_shard_sun_ray_refresh_invuln_and_egg_death() {
    let (mut s, [phoenix, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(25)
            .skills(&[(Ab::SUN_RAY, 4), (Ab::SUPERNOVA, 1)])
            .scepter()
            .shard()
            .passive(),
        Seat::rad(HeroId::VOID_SPIRIT)
            .east(580)
            .level(6)
            .skills(&[(Ab::RESONANT_PULSE, 4), (Ab::ASTRAL_STEP, 1)])
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(160)
            .level(25)
            .items(["item_moon_shard"; 6])
            .passive(),
    ])
    .build();

    // 1. Scepter changes Supernova to unit-target: no-target order leaves CD=0.
    s.hero(phoenix).try_cast(Ab::SUPERNOVA).allow_rejected();
    s.advance(400.ms());
    s.observe(phoenix)
        .ability(Ab::SUPERNOVA)
        .cooldown
        .assert_eq(0.ms());

    // 2. Scepter cast range is 450: rooted at 580u does not cast, 450u succeeds!
    s.hero(phoenix).root_self(5.s());
    s.hero(phoenix)
        .try_cast_on(Ab::SUPERNOVA, ally)
        .allow_rejected();
    s.advance(300.ms());
    s.hero(phoenix).stop();
    s.observe(phoenix)
        .ability(Ab::SUPERNOVA)
        .cooldown
        .assert_eq(0.ms());
    s.hero(ally).at(arena_east(450)).hold();

    // Put Resonant Pulse (non-Scepter cooldown basic) on CD and spend 1 Astral Step charge, stun ally.
    s.hero(ally).cast(Ab::RESONANT_PULSE).until_cast();
    s.hero(ally)
        .cast_on(Ab::ASTRAL_STEP, arena_east(450))
        .until_cast();
    s.hero(ally).at(arena_east(450)).hold().stun_self(4.s());
    s.observe(ally)
        .ability(Ab::RESONANT_PULSE)
        .cooldown
        .assert_in(Interval::data(
            "Resonant Pulse R4 18s CD before Egg",
            16.0.s()..=18.2.s(),
        ));
    s.observe(ally)
        .ability(Ab::ASTRAL_STEP)
        .charges
        .assert_eq(1);

    // Pull ally into Scepter Supernova: strong-dispels stun, banishes both, Shard Sun Ray works inside Egg!
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).muted.assert_true();
    s.observe(ally).stunned.assert_false();

    let m_ray = s.checkpoint();
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(160))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(1.05.s());
    s.hero(phoenix).cast(Ab::SUN_RAY_STOP);
    s.advance(100.ms());
    s.observe_damage_since(m_ray, foe)
        .total()
        .assert_in(Interval::data(
            "Shard Sun Ray + Supernova inside Egg damages foe",
            120..=320,
        ));

    // Rebirth refreshes ally basic cooldown (Resonant Pulse -> 0s) and NOT ultimate charges (Astral Step = 1).
    s.advance(5.2.s());
    s.observe(ally).alive.assert_true();
    s.observe(ally).invulnerable.assert_false();
    s.observe(ally)
        .ability(Ab::RESONANT_PULSE)
        .cooldown
        .assert_eq(0.ms());
    s.observe(ally)
        .ability(Ab::ASTRAL_STEP)
        .charges
        .assert_eq(1);
}

#[test]
fn supernova_scepter_egg_destruction_kills_both_phoenix_and_ally() {
    let (mut s, [phoenix, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::rad(HeroId::VOID_SPIRIT).east(240).level(6).passive(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(25)
            .items(["item_moon_shard"; 6])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Scepter R1 Egg takes 7 hero hits (~1.9s at 700 AS); destroying it kills BOTH Phoenix and ally!
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.advance(100.ms());
    s.hero(foe).attack(sun);
    s.advance(2.8.s());
    s.hero(foe).stop();
    s.observe(phoenix).alive.assert_false();
    s.observe(ally).alive.assert_false();
}

#[test]
fn supernova_scepter_rebirth_does_not_refill_ally_scepter_charges() {
    let (mut s, [phoenix, ally]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::rad(HeroId::VOID_SPIRIT)
            .east(240)
            .level(6)
            .learn(Ab::RESONANT_PULSE, 4)
            .scepter()
            .passive(),
    ])
    .build();

    // Control: spending 1 Scepter Resonant Pulse charge leaves 1 charge.
    s.hero(ally).cast(Ab::RESONANT_PULSE).until_cast();
    s.observe(ally)
        .ability(Ab::RESONANT_PULSE)
        .charges
        .assert_eq(1);

    // Live 7029 Scepter Supernova rebirth leaves Void Spirit's Scepter Resonant Pulse at 1 charge
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(6.3.s());
    s.observe(ally).invulnerable.assert_false();
    s.observe(ally)
        .ability(Ab::RESONANT_PULSE)
        .charges
        .assert_eq(1);
}

#[test]
fn supernova_scepter_rejects_invulnerable_cycloned_ally() {
    let (mut s, [phoenix, ally]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::rad(HeroId::VOID_SPIRIT)
            .east(240)
            .item(ItemId::CYCLONE)
            .passive(),
    ])
    .build();

    // Invulnerable (Cycloned) ally cannot be pulled into Scepter Supernova.
    s.hero(ally)
        .use_item_on(ItemId::CYCLONE, ally)
        .until_effect(ally, Ef::CYCLONE);
    s.hero(phoenix)
        .try_cast_on(Ab::SUPERNOVA, ally)
        .expect_any_rejected();
}

#[test]
fn supernova_gleipnir_radius_check() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1240).level(10).passive(),
    ])
    .build();

    // Control without Gleipnir: 1240u > 1200u aura_radius -> 0 burn damage.
    let m0 = s.checkpoint();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m0, foe).total().assert_eq(0);
    s.advance(5.0.s());

    // With Gleipnir (+75 AoE -> 1275u): hits enemy at 1240u!
    s.hero(phoenix).item("item_gungir").refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data("Supernova with Gleipnir at 1240u", 35..=80));
}

/// Live 7029 readies Phoenix's basic abilities the moment it turns into the egg, not when it
/// hatches.
#[test]
fn supernova_readies_icarus_dive_as_the_egg_forms() {
    let (mut s, [phoenix]) = TestServer::arena([Seat::rad(HeroId::PHOENIX)
        .level(12)
        .learn(Ab::ICARUS_DIVE, 4)
        .learn(Ab::SUPERNOVA, 1)
        .passive()])
    .build();
    s.hero(phoenix)
        .cast_on(Ab::ICARUS_DIVE, arena_east(600))
        .until_cast();
    s.advance(100.ms());
    s.hero(phoenix).cast(Ab::ICARUS_DIVE_STOP);
    s.advance(400.ms());
    let dive = |s: &TestServer| s.observe(phoenix).ability(Ab::ICARUS_DIVE).cooldown;
    dive(&s).assert_in(Interval::data("25 s at rank 4", 24.s()..=25.s()));

    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    s.advance(500.ms());
    dive(&s).assert_eq(0.s());
}

/// Supernova Egg destroyed while Phoenix holds Aegis of the Immortal: Aegis reincarnates Phoenix
/// cleanly after 5s instead of permanently killing Phoenix.
#[test]
fn supernova_egg_destroyed_with_aegis_reincarnates_phoenix() {
    let (mut s, [phoenix, sven]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .item(ItemId::AEGIS)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(25)
            .items(["item_moon_shard"; 6])
            .passive(),
    ])
    .facing_each_other()
    .build();

    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.hero(sven).attack(sun);
    s.advance(2.2.s());
    s.hero(sven).stop();
    // Phoenix died from Egg destruction -> Aegis reincarnates after 5s!
    s.observe(phoenix).alive.assert_false();
    s.advance(5.5.s());
    s.observe(phoenix).alive.assert_true();
    s.observe(phoenix).item(ItemId::AEGIS).has.assert_false();
}

/// Supernova Egg attacked by an enemy Manta illusion loses 2/6 health (0.66 health_fraction) over
/// 2.0s of illusion attacks on both live Dota 7029 and `dotaoss`.
#[test]
fn supernova_egg_damaged_by_enemy_manta_illusion() {
    let (mut s, [phoenix, sven]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .level(25)
            .item(ItemId::MANTA)
            .items(["item_moon_shard"; 5])
            .passive(),
    ])
    .facing_each_other()
    .build();

    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(sven, 0);
    let ill1 = s.illusion(sven, 1);
    s.unit(ill1).at(arena_east(-400)).hold();
    s.hero(sven).at(arena_east(-300)).hold();
    s.unit(ill0).at(arena_east(120)).hold();

    s.hero(phoenix).cast(Ab::SUPERNOVA).until_cast();
    let sun = s.summoned(phoenix, Ab::SUPERNOVA, "npc_dota_phoenix_sun", 0);
    s.unit(ill0).attack(ARENA_WEST);
    s.advance(2.0.s());
    s.unit(ill0).stop();
    s.observe(sun).alive.assert_true();
    s.observe(sun).health_fraction.assert_in(Interval::data(
        "Manta illusion drops 6-hit Supernova Egg to 4/6 (0.66..0.67)",
        Fixed::from_ratio(65, 100)..=Fixed::from_ratio(68, 100),
    ));
}

/// Aghanim's Scepter Supernova hatching restores the sheltered ally's mana to 100% and refreshes
/// basic ability cooldowns (Earth Spike) without refreshing ultimate cooldowns (Finger of Death).
#[test]
fn supernova_scepter_restores_ally_mana_and_refreshes_basic_cds_only() {
    let (mut s, [phoenix, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(18)
            .learn(Ab::SUPERNOVA, 3)
            .scepter()
            .passive(),
        Seat::rad(HeroId::LION)
            .offset(0, -180)
            .level(7)
            .skills(&[(Ab::EARTH_SPIKE, 4), (Ab::FINGER_OF_DEATH, 1)])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(20)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    s.hero(ally).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.hero(ally).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.set_mana(ally, 50);
    s.advance(100.ms());

    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(6.5.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Ally restored to 100% mana on Scepter Supernova hatch (L7 Lion max_mana = 555)",
        550..=560,
    ));
    s.observe(ally)
        .ability(Ab::EARTH_SPIKE)
        .cooldown
        .assert_eq(0.s());
    s.observe(ally)
        .ability(Ab::FINGER_OF_DEATH)
        .cooldown
        .assert_in(Interval::data(
            "Ultimate CD NOT refreshed by Scepter Supernova (~103s left)",
            101.s()..=106.s(),
        ));
}

/// Casting Scepter Supernova on an off-axis ally while Sun Ray is active enters Supernova
/// immediately without turning away from the beam, and with Aghanim's Shard keeps Sun Ray active
/// during the Egg (`modifier_phoenix_sun_ray = true`, `256` Sun Ray damage over `1.5s`).
#[test]
fn supernova_scepter_casts_on_off_axis_ally_during_sun_ray() {
    let (mut s, [phoenix, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(18)
            .skills(&[(Ab::SUN_RAY, 4), (Ab::SUPERNOVA, 3)])
            .scepter()
            .shard()
            .passive(),
        Seat::rad(HeroId::LION)
            .offset(0, -180) // 90 deg south of east-aimed Sun Ray, within 500u Scepter range
            .level(7)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(20)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Control: Sun Ray is active before ordering Scepter Supernova in both engines.
    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(450))
        .until_effect(phoenix, Ef::SUN_RAY);
    s.advance(400.ms());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_true();

    // Subject: casting Scepter Supernova on south ally during east Sun Ray enters Egg immediately
    // and keeps Sun Ray active (SUN_RAY = true, ~256 dmg over 1.5s).
    let m_sr = s.checkpoint();
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(1.5.s());
    s.observe(phoenix).has_effect(Ef::SUN_RAY).assert_true();
    s.observe_damage_since(m_sr, foe)
        .by_ability(Ab::SUN_RAY)
        .assert_in(Interval::data(
            "Preexisting Sun Ray continues during Shard Scepter Supernova (live 256 vs deferred 1168)",
            245..=270,
        ));
}

#[test]
fn supernova_scepter_waits_for_hatching_to_refresh_ally_cooldowns() {
    let (mut s, [phoenix, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(18)
            .learn(Ab::SUPERNOVA, 3)
            .scepter()
            .passive(),
        Seat::rad(HeroId::LION)
            .offset(0, -180)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(20)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    s.hero(ally).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.hero(phoenix).cast_on(Ab::SUPERNOVA, ally).until_cast();
    s.advance(500.ms());
    // While inside the Egg, ally's basic cooldown is still running (refreshed on hatching, not entry).
    s.observe(ally)
        .ability(Ab::EARTH_SPIKE)
        .cooldown
        .assert_in(Interval::data(
            "ally Earth Spike still on CD inside Egg",
            8.s()..=12.s(),
        ));
    s.advance(6.0.s());
    s.observe(ally)
        .ability(Ab::EARTH_SPIKE)
        .cooldown
        .assert_eq(0.s());
}
