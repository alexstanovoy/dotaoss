//! Luna (`npc_dota_hero_luna`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, BarrierKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, RejectReason,
    StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn lucent_beam_damage_stun_linkens_and_talents() {
    let (mut s, [luna, foe, foe2, foe3]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::LUCENT_BEAM, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 100)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, -100)),
        ])
        .build();
    s.hold_and_disarm_all(&[luna, foe, foe2, foe3], secs(30.0));

    let mark = s.checkpoint();
    s.hero(luna)
        .cast_on(AbilityId::LUCENT_BEAM, foe)
        .until_hit();
    assert_eq!(
        s.events_for(luna)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::LUCENT_BEAM))
            .amounts(),
        vec![219],
        "L4 Lucent Beam through Pudge 27% MR"
    );
    assert!(s.view(foe).is_stunned(), "Lucent Beam must stun target");
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(1.2));

    // L10L (+0.5s stun -> 1.1s), L15L (+80 damage -> 380 raw), L25L (+2 targets in 500u).
    s.hero(luna)
        .talent(TalentSlot(0))
        .talent(TalentSlot(2))
        .talent(TalentSlot(6))
        .refresh_hero(true, true);
    let mark = s.checkpoint();
    s.hero(luna)
        .cast_on(AbilityId::LUCENT_BEAM, foe)
        .until_hit();
    assert_eq!(
        s.events_for(luna)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::LUCENT_BEAM))
            .amounts(),
        vec![278],
        "L15L +80 beam_damage talent"
    );
    assert!(
        s.view(foe2).is_stunned() && s.view(foe3).is_stunned(),
        "L25L +2 additional targets talent must strike and stun both nearby foes"
    );
    s.advance(secs(0.7));
    assert!(
        s.view(foe).is_stunned(),
        "L10L +0.5s stun talent must keep target stunned past 0.6s"
    );
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(1.0));

    // Linken's Sphere absorbs Lucent Beam at cast.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(luna).refresh_hero(true, true);
    let mark = s.checkpoint();
    s.hero(luna)
        .cast_on(AbilityId::LUCENT_BEAM, foe)
        .until_cast();
    s.wait_until(secs(0.5), "Linken's absorbs Lucent Beam", |s| {
        !s.view(foe).item_ready(ItemId::LINKENS_SPHERE)
    });
    assert!(!s.view(foe).is_stunned());
    assert!(
        s.events_for(luna)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::LUCENT_BEAM))
            .amounts()
            .is_empty(),
        "SpellBlock must absorb Lucent Beam"
    );
}

#[test]
fn lunar_orbit_damage_reduction_revolving_collision_shard_and_talents() {
    let (mut s, [luna, foe]) =
        TestServer::arena_duel_held(HeroId::LUNA, bota_proto::HeroId::PUDGE, 220);
    s.hero(luna).level(20).learn(AbilityId::LUNAR_ORBIT, 4);
    s.hold_and_disarm_all(&[luna, foe], secs(30.0));

    let hp_base = s.view(luna).hp;
    s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
    let taken_without = hp_base - s.view(luna).hp;

    // Cast L4 Lunar Orbit (20% incoming damage reduction + revolving glaives).
    let foe_hp_before = s.view(foe).hp;
    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    s.wait_for_effect(luna, EffectId::LUNAR_ORBIT, secs(0.5));
    let ms_before_shard = s.view(luna).move_speed;

    let hp_orbit = s.view(luna).hp;
    s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
    let taken_with = hp_orbit - s.view(luna).hp;
    assert!(
        taken_with < taken_without - 30,
        "L4 Lunar Orbit 20% damage reduction should cut incoming damage: {taken_with} vs {taken_without}"
    );

    s.advance(secs(2.0));
    let orbit_dealt = foe_hp_before - s.view(foe).hp;
    assert!(
        orbit_dealt > 80,
        "Lunar Orbit revolving glaives must deal collision damage, dealt {orbit_dealt}"
    );

    // Shard (+10% DR -> 30%, +20% MS) + L15R (+1 glaive) + L20L (+50% speed & collision damage).
    s.hero(luna)
        .shard()
        .talent(TalentSlot(3))
        .talent(TalentSlot(4))
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    let foe_hp_tal = s.view(foe).hp;
    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    assert!(
        s.view(luna).move_speed > ms_before_shard,
        "Shard Lunar Orbit must grant +20% movement speed"
    );
    s.advance(secs(2.05));
    let orbit_dealt_tal = foe_hp_tal - s.view(foe).hp;
    assert!(
        orbit_dealt_tal > orbit_dealt,
        "L15/L20 Lunar Orbit talents must increase collision DPS ({orbit_dealt_tal} vs {orbit_dealt})"
    );
}

#[test]
fn moon_glaives_bounces_multi_bounce_illusions_break_and_l10_talent() {
    let (mut s, [luna, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::MOON_GLAIVE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(25),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(25),
        ])
        .build();
    s.hold_and_disarm_all(&[foe, foe2], secs(60.0));
    s.hold_all(&[luna]);

    // Single attack bounces repeatedly between the two nearby enemies.
    let mark = s.checkpoint();
    s.hero(luna).attack(foe).until_hit();
    s.hero(luna).hold();
    s.advance(secs(0.9));
    let hits1 = s.events_for(luna).since(mark).damaged(foe).amounts();
    let hits2 = s.events_for(luna).since(mark).damaged(foe2).amounts();
    assert!(
        hits2.len() >= 2,
        "Moon Glaives must bounce repeatedly to foe2: {hits2:?}"
    );
    assert!(
        hits1.len() >= 2,
        "Moon Glaives must bounce back to primary target: {hits1:?}"
    );
    let base_ratio = hits2[0] as f64 / hits1[0] as f64;

    // L10R talent (-5% damage reduction per bounce -> 70% retained instead of 65%).
    s.hero(luna).talent(TalentSlot(1));
    let mark = s.checkpoint();
    s.hero(luna).attack(foe).until_hit();
    s.hero(luna).hold();
    s.advance(secs(0.9));
    let hits1_tal = s.events_for(luna).since(mark).damaged(foe).amounts();
    let hits2_tal = s.events_for(luna).since(mark).damaged(foe2).amounts();
    let tal_ratio = hits2_tal[0] as f64 / hits1_tal[0] as f64;
    assert!(
        tal_ratio > base_ratio,
        "L10R -5% Moon Glaives reduction must raise bounce ratio ({tal_ratio:.3} vs {base_ratio:.3})"
    );

    // Luna illusion also triggers Moon Glaives on attack.
    s.hero(luna).item(ItemId::MANTA);
    s.hero(luna).use_item(ItemId::MANTA).until_completed();
    s.advance(secs(0.4));
    let ills = s.find_units(luna, |u| u.is_illusion && u.hero == Some(HeroId::LUNA));
    assert!(!ills.is_empty(), "Manta must create Luna illusions");
    let ill = ills[0];
    for &u in &ills {
        s.unit(u).hold();
    }
    s.hero(luna).hold();
    let mark = s.checkpoint();
    s.unit(ill).attack(foe).until_hit();
    s.unit(ill).hold();
    s.advance(secs(0.9));
    assert!(
        !s.events_for(luna)
            .since(mark)
            .damaged(foe2)
            .amounts()
            .is_empty(),
        "Luna illusion attacks must trigger Moon Glaives bounces"
    );
    for u in ills {
        s.hero(luna).destroy(u);
    }

    // Break disables Moon Glaives.
    s.hero(luna).disarm_self(secs(0.8));
    s.wait_for_status_end(luna, StatusFlags::DISARMED, secs(1.2));
    s.apply_silver_edge_break(luna);
    s.hero(luna).hold();
    let mark = s.checkpoint();
    s.hero(luna).attack(foe).until_hit();
    s.hero(luna).hold();
    s.advance(secs(0.9));
    assert!(
        s.events_for(luna)
            .since(mark)
            .damaged(foe2)
            .amounts()
            .is_empty(),
        "Break must disable Moon Glaives bounces"
    );
}

#[test]
fn lunar_blessing_innate_aura_self_and_ally_damage_night_vision_break_and_l25_talent() {
    let (mut s, [luna, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1800, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[luna, foe, ally], secs(30.0));

    // Measure ally base damage during daytime outside aura, then switch to night (global aura).
    s.time_of_day(false);
    s.wait_for_effect_end(ally, EffectId::LUNAR_BLESSING, secs(1.0));
    let ally_dmg_base = s.view(ally).attack_damage;
    s.time_of_day(true);
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(400, 0)).hold();
    s.wait_for_effect(ally, EffectId::LUNAR_BLESSING, secs(1.0));
    assert!(s.view(luna).has_effect(EffectId::LUNAR_BLESSING));

    // At L10: ally gets +10 damage (1/lvl), Luna gets +20 (2/lvl) and 800 + 475 = 1275 night vision.
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base + 10);
    assert_eq!(s.view(luna).vision_radius, Some(Fixed::from_int(1275)));
    let luna_dmg_l10 = s.view(luna).attack_damage;

    // Level to 25 and learn L25R (+25 ally damage, +50 self damage).
    s.hero(luna).level(25);
    s.advance(secs(0.2));
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base + 25);
    let luna_dmg_l25 = s.view(luna).attack_damage;
    s.hero(luna).talent(TalentSlot(7));
    s.advance(secs(0.2));
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base + 50);
    assert_eq!(s.view(luna).attack_damage, luna_dmg_l25 + 50);

    // Break disables Lunar Blessing damage and night vision bonus (Luna L25 loses 100 bonus dmg).
    s.apply_silver_edge_break(luna);
    s.advance(secs(0.7));
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base);
    assert_eq!(s.view(luna).attack_damage, luna_dmg_l25 - 50);
    assert_eq!(s.view(luna).vision_radius, Some(Fixed::from_int(800)));
    assert!(luna_dmg_l10 > 0);
}

#[test]
fn eclipse_requires_lucent_beam_temporary_night_hit_cap_scepter_and_l20_talent() {
    // 1. Cannot cast Eclipse without Lucent Beam learned.
    let (mut s, [luna, foe]) =
        TestServer::arena_duel_held(HeroId::LUNA, bota_proto::HeroId::PUDGE, 400);
    s.time_of_day(false);
    s.hold_and_disarm_all(&[luna, foe], secs(60.0));
    assert!(!s.is_night(), "precondition: daytime");

    s.hero(luna).level(18).learn(AbilityId::ECLIPSE, 3);
    s.hero(luna)
        .try_cast(AbilityId::ECLIPSE)
        .expect_rejected(RejectReason::NotLearned);

    // 2. L2 Eclipse with L4 Lucent Beam: temporary night (10s), 5-hit cap on single foe, no stun.
    let (mut s, [luna, foe]) =
        TestServer::arena_duel_held(HeroId::LUNA, bota_proto::HeroId::PUDGE, 400);
    s.time_of_day(false);
    s.hold_and_disarm_all(&[luna, foe], secs(60.0));
    s.hero(luna)
        .level(18)
        .learn(AbilityId::LUCENT_BEAM, 4)
        .learn(AbilityId::ECLIPSE, 2);
    s.hero(foe).level(25);

    let mark = s.checkpoint();
    s.hero(luna).cast(AbilityId::ECLIPSE).until_cast();
    assert!(
        s.is_night(),
        "Eclipse must turn daytime into temporary night"
    );
    assert!(s.view(luna).has_effect(EffectId::ECLIPSE));
    assert!(!s.view(foe).is_stunned(), "Eclipse beams must not stun");
    s.wait_for_effect_end(luna, EffectId::ECLIPSE, secs(8.0));
    let beams = s
        .events_for(luna)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::ECLIPSE))
        .amounts();
    assert_eq!(beams, vec![203; 5], "5-hit-capped Eclipse on single target");
    s.wait_until(secs(6.0), "temporary night expires after 10s", |s| {
        !s.is_night()
    });

    // 3. L20R (-40s cooldown: 105s -> 65s) & Scepter ground cast at 1800u persists after Luna dies.
    s.hero(luna)
        .level(20)
        .learn(AbilityId::ECLIPSE, 1) // now L3
        .talent(TalentSlot(5))
        .scepter()
        .refresh_hero(true, true);
    let far_spot = ARENA_WEST + Vec2::from_ints(1800, 0);
    let c1 = s.spawn_demo_melee_creep(luna, Team::Dire, far_spot);
    let c2 = s.spawn_demo_melee_creep(luna, Team::Dire, far_spot + Vec2::from_ints(50, 0));
    s.hero(luna)
        .cast_on(AbilityId::ECLIPSE, far_spot)
        .until_cast();
    assert_duration_approx(
        s.view(luna).ability_cooldown_remaining(AbilityId::ECLIPSE),
        secs(65.0),
        ms(400),
        "L20R reduces L3 Eclipse cooldown from 105s to 65s",
    );
    s.hero(luna).suicide();
    s.wait_for_death(luna, secs(1.0));
    s.wait_for_unit_gone(c1, secs(3.0));
    s.wait_for_unit_gone(c2, secs(3.0));

    // 4. ResetHero on Luna cleans up ally-targeted Scepter Eclipse and stops beams.
    let (mut s, [luna, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::LUCENT_BEAM, 4)
                .learn(AbilityId::ECLIPSE, 2)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(25),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[luna, foe, ally], secs(30.0));
    let mark = s.checkpoint();
    s.hero(luna).cast_on(AbilityId::ECLIPSE, ally).until_cast();
    s.wait_for_effect(ally, EffectId::ECLIPSE, secs(0.5));
    s.wait_until(secs(1.0), "Scepter ally Eclipse hits foe", |s| {
        s.events_for(luna)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECLIPSE))
            .any()
    });
    s.hero(luna).reset_hero();
    assert!(
        !s.view(ally).has_effect(EffectId::ECLIPSE),
        "ResetHero must strip ECLIPSE from allied host"
    );
    let after_reset = s.checkpoint();
    s.advance(secs(1.5));
    assert!(
        s.events_for(luna)
            .since(after_reset)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECLIPSE))
            .amounts()
            .is_empty(),
        "ally must stop firing Eclipse beams after Luna ResetHero"
    );
}

#[test]
fn pipe_barrier_absorbs_after_lunar_orbit_incoming_damage_reduction() {
    let (mut s, [luna, foe]) =
        TestServer::arena_duel_held(HeroId::LUNA, bota_proto::HeroId::PUDGE, 400);
    s.hero(luna)
        .level(10)
        .learn(AbilityId::LUNAR_ORBIT, 4)
        .item("item_pipe");
    s.hold_and_disarm_all(&[luna, foe], secs(30.0));

    s.hero(luna).use_item("item_pipe").until_completed();
    let barrier = s.view(luna).barrier_of_kind(BarrierKind::Magical) as i32;
    assert!(barrier > 0, "Pipe must grant a Magical barrier");

    // Trim Pipe barrier down to ~200 first so a single <=1000 Magical hit cleanly overflows it.
    s.hero(foe).damage_on(luna, 400, DamageKind::Magical);
    let barrier = s.view(luna).barrier_of_kind(BarrierKind::Magical) as i32;
    assert!(
        barrier > 100 && barrier < 350,
        "trimmed Pipe barrier={barrier}"
    );

    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    let mr_bp = s.view(luna).magic_resist_bp();
    let raw_magic = 900_i32;
    let after_mr = (raw_magic as f64) * ((10_000 - mr_bp) as f64 / 10_000.0);
    let expected_after_dr_then_barrier = ((after_mr * 0.80) - (barrier as f64)).ceil() as i32;
    let wrong_barrier_first = ((after_mr - (barrier as f64)) * 0.80).ceil() as i32;
    assert!(
        (expected_after_dr_then_barrier - wrong_barrier_first).abs() > 25,
        "test must cleanly distinguish pipeline orders"
    );

    let mark = s.checkpoint();
    s.hero(foe)
        .damage_on(luna, raw_magic as u16, DamageKind::Magical);
    let dealt = s.events_for(luna).since(mark).damaged(luna).amounts();
    assert_eq!(dealt.len(), 1);
    assert!(
        (dealt[0] - expected_after_dr_then_barrier).abs() <= 2,
        "Pipe must absorb after Lunar Orbit reduction: got {}, expected ~{} (wrong order would be ~{})",
        dealt[0],
        expected_after_dr_then_barrier,
        wrong_barrier_first
    );
}

#[test]
fn luna_l25_lucent_beam_closest_targets_and_moon_glaive_diffusal_mana_burn() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Luna L25 Lucent Beam talent picks 2 closest units (creeps over farther hero).
    let (mut s, [luna, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA)
                .level(25)
                .learn(Ab::LUCENT_BEAM, 1)
                .talent(bota_proto::TalentSlot(6)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(530)),
        ])
        .build();
    s.create_creeps(luna, true, ARENA + Vec2::from_ints(230, 80));
    let m = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, axe).until_cast();
    s.wait_until(secs(1.0), "Lucent Beam damages Axe", |s| {
        s.events_for(luna)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::LUCENT_BEAM))
            .any()
    });
    assert_eq!(
        s.events_for(luna)
            .since(m)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::LUCENT_BEAM))
            .total(),
        0,
        "farther hero takes 0 Lucent Beam damage when two creeps are closer"
    );

    // 2. Luna Moon Glaive first bounce burns 60% of Diffusal Blade's 40 mana (= 24).
    let (mut sg, [lg, axeg, sveng]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA)
                .learn(Ab::MOON_GLAIVE, 1)
                .item(ItemId::DIFFUSAL_BLADE),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
        ])
        .build();
    let m1 = sg.view(axeg).mana;
    let m2 = sg.view(sveng).mana;
    let mg = sg.checkpoint();
    sg.hero(lg).attack(axeg);
    sg.wait_until(secs(1.5), "Luna launches primary attack", |s| {
        let lid = s.view(lg).id;
        let aid = s.seen_hero(lg, axeg).id;
        s.events_for(lg).since(mg).all().any(|e| matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) } if attacker == lid && t == aid
        ))
    });
    sg.hero(lg).stop();
    sg.wait_until(secs(1.2), "Moon Glaive bounces to Sven", |s| {
        s.events_for(lg).since(mg).damaged(sveng).any()
    });
    assert_eq!(m1 - sg.view(axeg).mana, 40, "primary burns 40 mana");
    assert_eq!(
        m2 - sg.view(sveng).mana,
        24,
        "first bounce burns 60% = 24 mana"
    );
}

#[test]
fn luna_eclipse_skips_invisible_bounty_hunter() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [luna, bh]) = TestServer::arena_duel_at(HeroId::LUNA, HeroId::BOUNTY_HUNTER, 1200);
    s.all_vision(false);
    s.hero(luna)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(bh)
        .level(18)
        .max_abilities()
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_for_status(bh, StatusFlags::INVISIBLE, secs(1.5));
    assert!(s.entity_of(luna, bh).is_none());
    let mark = s.checkpoint();
    s.hero(luna).cast(AbilityId::ECLIPSE).until_cast();
    s.advance(secs(2.6));
    assert_eq!(s.ability_damage_since(bh, mark, AbilityId::ECLIPSE, bh), 0);
}

#[test]
fn lunar_orbit_collision_radius_ignores_aoe_bonuses() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [luna, axe]) = TestServer::arena_duel_at(HeroId::LUNA, HeroId::AXE, 480);
    s.hero(luna)
        .level(8)
        .skills(&[(AbilityId::LUNAR_ORBIT, 4)])
        .item("item_gungir");
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(480));
    let mark = s.checkpoint();
    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    s.advance(secs(3.0));
    assert_eq!(
        s.ability_damage_since(luna, mark, AbilityId::LUNAR_ORBIT, axe),
        0
    );
}

#[test]
fn moon_glaives_bounces_do_not_inherit_primary_target_critical_strike() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [luna, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MOON_GLAIVE, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)).level(18),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)).level(18),
        ])
        .build();
    s.hero(luna).item("item_greater_crit");
    for seat in [axe, sven] {
        s.hero(seat)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .root_self(secs(20.0))
            .disarm_self(secs(20.0));
    }
    let axe_id = s.entity_of(luna, axe).unwrap();
    let sven_id = s.entity_of(luna, sven).unwrap();
    let mark = s.checkpoint();
    s.hero(luna).attack(axe);
    let scan_bounces = |s: &bota_testkit::TestServer| {
        let mut noncrit_bounce = None;
        let mut crit_bounce = None;
        let mut last_crit = None;
        for e in s.events_for(luna).since(mark).all() {
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                inflictor,
                ..
            } = e.kind
            {
                if target == axe_id && inflictor.is_none() {
                    last_crit = Some(critical);
                } else if target == sven_id
                    && inflictor == Some(Inflictor::Ability(AbilityId::MOON_GLAIVE))
                    && let Some(was_crit) = last_crit
                {
                    if was_crit {
                        crit_bounce.get_or_insert(amount);
                    } else {
                        noncrit_bounce.get_or_insert(amount);
                    }
                }
            }
        }
        (noncrit_bounce, crit_bounce)
    };
    s.wait_until(
        secs(10.0),
        "both noncrit and crit primary Moon Glaive bounces",
        |s| {
            let (n, c) = scan_bounces(s);
            n.is_some() && c.is_some()
        },
    );
    let (Some(n), Some(c)) = scan_bounces(&s) else {
        unreachable!()
    };
    assert!(
        (c - n).abs() <= 15,
        "Moon Glaive bounce must not inherit Daedalus crit: normal={n}, after_crit={c}"
    );
}

/// H2-094: Luna Lunar Blessing aura must be global ONLY at night (NOT during daytime)
/// (live Dota 7.42a confirmed: `day_far = false`, `night_far = true`).
#[test]
fn luna_lunar_blessing_is_global_only_at_night() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [_luna, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).at(Vec2::from_ints(4000, 4000)),
        Seat::rad(HeroId::SVEN).at(Vec2::from_ints(11000, 11000)), // > 9000u away from Luna
        Seat::dire(HeroId::AXE).east(250),
    ])
    .day()
    .immortal_heroes(true)
    .build();

    s.advance(secs(0.6));
    s.expect_no_effect(sven, EffectId::LUNAR_BLESSING);

    s.time_of_day(true);
    s.wait_effect(sven, EffectId::LUNAR_BLESSING);
}
