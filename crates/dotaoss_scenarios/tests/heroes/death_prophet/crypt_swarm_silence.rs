//! Crypt Swarm (`death_prophet_carrion_swarm`) and Silence (`death_prophet_silence`) tests (7.42a build 7029).

use dotaoss_core::Talent;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{dp_passive_vs, fx};

#[test]
fn crypt_swarm_all_four_ranks_damage_mana_cooldown_and_l20_talent() {
    // Ranks 1..=4: damage [100, 175, 250, 325], mana [80, 90, 100, 110], CD [10, 9, 8, 7]s.
    // L20 DP INT = 81 -> max mana = 75 + 81*12 = 1047.
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 1500, 20, &[(Ab::CRYPT_SWARM, 1)]);
    s.observe(d).max_mana.assert_eq(1047);

    for (rank, dmg, mana, cd_s) in [
        (1u8, 100, 80, 10u64),
        (2, 175, 90, 9),
        (3, 250, 100, 8),
        (4, 325, 110, 7),
    ] {
        if rank > 1 {
            s.hero(d).learn(Ab::CRYPT_SWARM, 1);
        }
        s.hero(d).refresh();
        let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(400));
        s.unit(creep).hold();
        let m = s.checkpoint();
        s.hero(d)
            .cast_on(Ab::CRYPT_SWARM, arena_east(400))
            .until_cast();
        s.observe(d)
            .ability(Ab::CRYPT_SWARM)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));
        s.observe(d).mana.assert_in(Interval::data(
            "L20 DP mana after Crypt Swarm cast (1047 - cost)",
            1047 - mana..=1047 - mana + 4,
        ));
        s.advance(600.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::CRYPT_SWARM)
            .assert_eq(dmg);
        s.hero(d).destroy(creep);
    }

    // L20 talent (+110 damage): R4 325 + 110 = 435 on 0% MR creep.
    s.hero(d).talent(Talent::CryptSwarmDamage).refresh();
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(400));
    s.unit(creep).hold();
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(400))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(435);
}

#[test]
fn crypt_swarm_cone_geometry_reach_and_aoe_bonus() {
    // start_radius = 110, end_radius = 300, range = 900.
    // L1 Axe (INT 18 -> 27.08% MR? 25% + 18*0.1%): 325 -> 237 post-MR in both engines.
    let (mut s, [d, near_in, near_out, far_in, far_out]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(7)
            .learn(Ab::CRYPT_SWARM, 4),
        Seat::dire(HeroId::AXE).offset(100, 115),
        Seat::dire(HeroId::AXE).offset(100, 185),
        Seat::dire(HeroId::AXE).offset(900, 285),
        Seat::dire(HeroId::AXE).offset(900, 365),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(900))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m, near_in)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(237);
    s.observe_damage_since(m, near_out)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(0);
    s.observe_damage_since(m, far_in)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(237);
    s.observe_damage_since(m, far_out)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(0);

    // Gleipnir (+75 AoE bonus): widens end_radius 300 -> 375 (+24 hull = 399), so far_out at y=365 IS hit!
    s.hero(d).item("item_gungir").refresh();
    let m2 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(900))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m2, far_out)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(237);
}

#[test]
fn crypt_swarm_shard_charges_use_cd_restore_and_slow_bkb_and_dispel() {
    // Shard: 2 charges, 1.0s use CD, 7.0s charge restore at R4, 100% slow for 0.5s.
    // Axe carrying Manta has 315 * 1.06 = 333.9 MS; slowed to min 100 MS.
    // BKB target takes 60% MR reduced magical damage (95) and holds slow modifier dormant (stays at 315 MS).
    let (mut s, [d, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(15)
            .learn(Ab::CRYPT_SWARM, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(350).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE)
            .east(450)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.observe(d).ability(Ab::CRYPT_SWARM).charges.assert_eq(2);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();

    // Cast 1: spends charge 2 -> 1, sets 1.0s use CD, slows foe to 100 MS; BKB foe takes 95 dmg and stays 315 MS.
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(450))
        .until_cast();
    s.observe(d).ability(Ab::CRYPT_SWARM).charges.assert_eq(1);
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_eq(1.s());
    s.advance(450.ms());
    s.observe(foe)
        .has_effect(Ef::CRYPT_SWARM_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.observe(bkb_foe).move_speed.assert_eq(fx(315));
    s.observe_damage_since(m1, bkb_foe)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(95);

    // After 0.5s slow expires naturally, Axe+Manta returns to 333.9 MS.
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::CRYPT_SWARM_SLOW)
        .assert_false();
    s.observe(foe)
        .move_speed
        .assert_ratio(3339, 10, "Axe with Manta (+6% MS) = 333.9");

    // Cast 2 near charge restore (0.3s left): charge 1 -> 0 -> restores to 1 while 1.0s use-CD stays active!
    s.advance(5.85.s());
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(350))
        .until_cast();
    s.observe(d).ability(Ab::CRYPT_SWARM).charges.assert_eq(0);
    s.advance(350.ms());
    s.observe(foe)
        .has_effect(Ef::CRYPT_SWARM_SLOW)
        .assert_true();
    // Wait 150ms past Manta cast (0.1s split time) to check basic dispel of Shard slow!
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::CRYPT_SWARM_SLOW)
        .assert_false();
    // Charge restored to 1, use-CD still non-zero (~0.5s).
    s.observe(d).ability(Ab::CRYPT_SWARM).charges.assert_eq(1);
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_in(Interval::data(
            "Shard 1.0s use-CD preserved when charge restores",
            300.ms()..=700.ms(),
        ));
}

#[test]
fn crypt_swarm_unit_targeted_ignores_linkens_and_lotus() {
    // Dota 7.42a: Crypt Swarm (line wave) does NOT trigger Linken's Sphere or Lotus Orb even when unit-targeted!
    let (mut s, [d, primary, behind]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(7)
            .learn(Ab::CRYPT_SWARM, 4),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::AXE).east(700),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(d).cast_on(Ab::CRYPT_SWARM, primary).until_cast();
    s.advance(900.ms());
    s.observe(primary)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    // Linken's gives +16 INT (+1.6% MR) -> 230 dmg on primary, 237 on behind.
    s.observe_damage_since(m1, primary)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(230);
    s.observe_damage_since(m1, behind)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(237);

    // Lotus Orb does NOT reflect unit-targeted Crypt Swarm.
    s.hero(primary).backpack(ItemId::LINKENS_SPHERE, 0);
    s.hero(d).refresh();
    s.hero(primary)
        .use_item_on(ItemId::LOTUS_ORB, primary)
        .until_cast();
    let m2 = s.checkpoint();
    s.hero(d).cast_on(Ab::CRYPT_SWARM, primary).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m2, primary)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(237);
    s.observe_damage_since(m2, d)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(0);
}

#[test]
fn crypt_swarm_cast_cancel_and_kaya_spell_amp_control() {
    // 1. Cast cancel during 0.2s cast point spends no mana and triggers no CD.
    // L7 DP (INT 42) + Kaya (+16 INT = 58) -> max mana = 75 + 58*12 = 771.
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 600, 7, &[(Ab::CRYPT_SWARM, 4)]);
    s.hero(d).item(ItemId::KAYA);
    s.advance(100.ms());
    s.observe(d).mana.assert_eq(771);
    s.hero(d).cast_on(Ab::CRYPT_SWARM, arena_east(600));
    s.advance(100.ms());
    s.hero(d).stop();
    s.advance(600.ms());
    s.observe(d).mana.assert_eq(771);
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_eq(0.s());

    // 2. Keeping Kaya carried until impact amplifies R4 Crypt Swarm (+6% spell amp: 237 * 1.06 = 251).
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(600))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(251);
}

#[test]
fn crypt_swarm_reads_spell_amp_dynamically_at_impact_when_kaya_backpacked() {
    // Control: keeping Kaya carried yields 251 damage on L1 Axe (325 * 1.06 * 0.73 = 251).
    // Backpacking Kaya mid-flight (wave takes ~550ms to travel 600u):
    //   Live Dota 7029 reads spell amp dynamically at hit -> 237 (no Kaya amp).
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 600, 7, &[(Ab::CRYPT_SWARM, 4)]);
    s.hero(d).item(ItemId::KAYA);
    s.advance(100.ms());

    // Control with Kaya carried: 251.
    let m_ctrl = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(600))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(251);

    // Backpack Kaya mid-flight -> 237 on live Dota 7029.
    s.hero(d).refresh();
    let m_bp = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(600))
        .until_cast();
    s.hero(d).backpack(ItemId::KAYA, 0);
    s.advance(900.ms());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::CRYPT_SWARM)
        .assert_eq(237);
}

#[test]
fn crypt_swarm_and_silence_reject_out_of_range_when_rooted() {
    let (mut s, [d, _]) = dp_passive_vs(
        HeroId::AXE,
        1600,
        7,
        &[(Ab::CRYPT_SWARM, 1), (Ab::SILENCE, 1)],
    );
    s.hero(d).root_self(10.s());
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(300))
        .until_cast();
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_eq(10.s());

    s.hero(d).cast_on(Ab::SILENCE, arena_east(300)).until_cast();
    s.observe(d).ability(Ab::SILENCE).cooldown.assert_eq(17.s());

    s.hero(d).refresh();
    s.hero(d).cast_on(Ab::CRYPT_SWARM, arena_east(4000));
    s.advance(500.ms());
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_eq(0.s());
    s.hero(d).cast_on(Ab::SILENCE, arena_east(4000));
    s.advance(500.ms());
    s.observe(d).ability(Ab::SILENCE).cooldown.assert_eq(0.s());
}

#[test]
fn silence_all_four_ranks_duration_mana_cooldown_and_projectile_flight() {
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 900, 7, &[(Ab::SILENCE, 1)]);

    for (rank, dur_ms, cd_s) in [
        (1u8, 3500u64, 17u64),
        (2, 4000, 15),
        (3, 4500, 13),
        (4, 5000, 11),
    ] {
        if rank > 1 {
            s.hero(d).learn(Ab::SILENCE, 1);
        }
        s.hero(d).refresh();
        let m = s.checkpoint();
        s.hero(d).cast_on(Ab::SILENCE, arena_east(900)).until_cast();
        s.observe(d)
            .ability(Ab::SILENCE)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));

        // Mid-flight at 200ms: foe NOT yet silenced!
        s.advance(200.ms());
        s.observe(foe).silenced.assert_false();

        // After landing (~514ms): silenced, zero damage, zero slow.
        s.wait_effect(foe, Ef::DEATH_PROPHET_SILENCE);
        s.observe(foe).silenced.assert_true();
        s.observe(foe).move_speed.assert_eq(fx(315));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SILENCE)
            .assert_eq(0);

        s.advance(DurationExt::ms(dur_ms - 250));
        s.observe(foe).silenced.assert_true();

        s.advance(450.ms());
        s.observe(foe).silenced.assert_false();
    }
}

#[test]
fn silence_radius_boundary_l15_aoe_talent_and_gleipnir_aoe() {
    let (mut s, [d, foe_520, foe_610]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(15)
            .learn(Ab::SILENCE, 4),
        Seat::dire(HeroId::AXE).east(350),
        Seat::dire(HeroId::AXE).east(260), // 610u from aim at 870
    ])
    .passive()
    .build();

    let spot = arena_east(870);
    s.hero(d).cast_on(Ab::SILENCE, spot).until_cast();
    s.advance(900.ms());
    s.observe(foe_520).silenced.assert_false();
    s.observe(foe_610).silenced.assert_false();

    s.hero(d).talent(Talent::SilenceAoe).refresh();
    s.hero(d)
        .cast_on(Ab::SILENCE, spot)
        .until_effect(foe_520, Ef::DEATH_PROPHET_SILENCE);
    s.observe(foe_520).silenced.assert_true();
    s.observe(foe_610).silenced.assert_false();

    s.hero(d).item("item_gungir").refresh();
    s.hero(d)
        .cast_on(Ab::SILENCE, spot)
        .until_effect(foe_610, Ef::DEATH_PROPHET_SILENCE);
    s.observe(foe_610).silenced.assert_true();
}

#[test]
fn silence_dispel_bkb_status_resist_tp_channel_and_caster_death_in_flight() {
    let (mut s, [d, foe_disp, foe_sny]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(15)
            .learn(Ab::SILENCE, 4),
        Seat::dire(HeroId::AXE)
            .east(500)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::AXE)
            .east(600)
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();

    // 1. Silence does NOT interrupt ongoing TP Scroll channel; SnY (20% SR) shortens 5.0s -> 4.0s.
    let dire_fountain = s.fountain_pos(Team::Dire);
    s.hero(foe_disp)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_fountain);
    s.advance(400.ms());
    s.hero(d)
        .cast_on(Ab::SILENCE, arena_east(550))
        .until_effect(foe_disp, Ef::DEATH_PROPHET_SILENCE);
    s.observe(foe_disp).silenced.assert_true();
    s.observe(foe_sny).silenced.assert_true();

    s.advance(3.2.s());
    s.observe(foe_disp).pos.assert_within(
        dire_fountain,
        Interval::data("TP Scroll completes while silenced", fx(0)..=fx(900)),
    );
    s.observe(foe_sny).silenced.assert_true();
    s.advance(1.1.s());
    s.observe(foe_sny).silenced.assert_false();

    // 2. Basic dispel (Manta + 150ms split settle) clears Silence, and BKB blocks Silence.
    s.hero(foe_disp).at(arena_east(500)).hold();
    s.hero(d).refresh();
    s.hero(d)
        .cast_on(Ab::SILENCE, arena_east(500))
        .until_effect(foe_disp, Ef::DEATH_PROPHET_SILENCE);
    s.hero(foe_disp).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe_disp).silenced.assert_false();

    s.hero(foe_disp)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(d)
        .refresh()
        .cast_on(Ab::SILENCE, arena_east(500))
        .until_cast();
    s.advance(600.ms());
    s.observe(foe_disp).silenced.assert_false();

    // 3. DP dies while Silence projectile is in flight (900u away -> 514ms flight): Silence still lands!
    s.hero(foe_sny).at(arena_east(900)).hold();
    s.hero(d)
        .refresh()
        .cast_on(Ab::SILENCE, arena_east(900))
        .until_cast();
    s.hero(d).suicide();
    s.wait_death(d);
    s.wait_effect(foe_sny, Ef::DEATH_PROPHET_SILENCE);
    s.observe(foe_sny).silenced.assert_true();
}

#[test]
#[ignore = "pv3 RED: acquiring Shard while Crypt Swarm is on regular CD grants 1 ready charge with 0s CD on live 7029 (act charges=1, cd=0s); dotaoss SOFT reports charges=2, cd=4.867s"]
fn crypt_swarm_shard_acquired_on_cooldown_grants_one_ready_charge() {
    // Live Dota 7029: casting Crypt Swarm (R4 7s CD), waiting 2s (5s CD left), then acquiring
    // Aghanim's Shard immediately grants 1 ready charge (0s cooldown, castable at once) while
    // recharging the 2nd charge.
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 400, 15, &[(Ab::CRYPT_SWARM, 4)]);
    s.hero(foe).item(ItemId::HEART);

    // Control: bare R4 Crypt Swarm enters its 7s cooldown on cast.
    s.hero(d)
        .cast_on(Ab::CRYPT_SWARM, arena_east(400))
        .until_cast();
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_eq(7.s());

    s.advance(2.s());
    s.hero(d).shard();
    s.advance(100.ms());
    s.observe(d).ability(Ab::CRYPT_SWARM).charges.assert_eq(1);
    s.observe(d)
        .ability(Ab::CRYPT_SWARM)
        .cooldown
        .assert_eq(0.s());
}
