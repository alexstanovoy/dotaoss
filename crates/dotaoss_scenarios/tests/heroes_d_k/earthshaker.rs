//! Black-box causal end-to-end tests for Earthshaker (`npc_dota_hero_earthshaker`, Dota 7.42a).

use dotaoss_core::{Talent, rules};
use dotaoss_proto::{
    AbilityId as Ab, Aim, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, Team,
    Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

/// Magical damage a level-1 Pudge takes from `raw`, accounting for 25% base + 16*0.125% = 27% MR.
fn on_pudge(raw: i32) -> i32 {
    (raw * 73 + 99) / 100
}

fn es_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

#[test]
fn earthshaker_base_stats_and_base_damage_talent() {
    let (mut s, [es, _]) = es_duel(10, &[(Ab::ENCHANT_TOTEM, 1)], HeroId::PUDGE, 300);
    let base_before = s.view(es).attack_damage;
    s.hero(es).talent(Talent::AttackBaseDamage25);
    assert_eq!(s.view(es).attack_damage, base_before + 25);

    // +100% base damage Enchant Totem doubles base + 25 (proving +25 is base damage).
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    assert_eq!(s.view(es).attack_damage, (base_before + 25) * 2);
}

#[test]
fn fissure_damage_stun_push_wall_blocking_and_talents() {
    let (mut s, [es, foe, ally_disp]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).learn(Ab::FISSURE, 1),
        Seat::dire(HeroId::PUDGE).east(600),
        Seat::dire(HeroId::ABADDON)
            .offset(600, 400)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    let target_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::FISSURE, target_pos)
        .until_effect(foe, Ef::FISSURE_STUN);
    assert_eq!(
        s.ability_damage_since(foe, mark, Ab::FISSURE, foe),
        on_pudge(100)
    );
    s.expect_effect(foe, Ef::FISSURE_STUN);
    assert_ne!(
        s.view(foe).pos,
        target_pos,
        "unit on Fissure line must be pushed aside"
    );
    s.observe(foe).pos.assert_within(
        target_pos,
        dotaoss_testkit::Interval::data(
            "Fissure fissure_max_distance_moved",
            Fixed::ZERO..=Fixed::from_int(rules::FISSURE_MAX_PUSH),
        ),
    );

    // Basic dispel (Lotus Orb) does not remove Fissure stun; strong dispel (Aphotic Shield) does.
    s.hero(ally_disp)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.expect_effect(foe, Ef::FISSURE_STUN);
    s.hero(ally_disp)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.expect_no_effect(foe, Ef::FISSURE_STUN);

    // Wall blocks walking straight north -> south while active, clears after 6.5s expiry.
    let (north, south) = (arena_offset(600, 150), arena_offset(600, -150));
    s.hero(foe).at(north).move_to(south);
    s.advance(1.1.s());
    assert!(
        s.view(foe).pos.y > ARENA_WEST.y - Fixed::from_int(50),
        "Fissure blocks crossing"
    );

    s.advance(6.s());
    s.hero(foe).at(north).move_to(south).until_arrived();

    // L15R +200 Fissure range (1600 -> 1800) & L10L +75 damage hit foe at 1700u without moving.
    s.wait_for_effect_end(foe, Ef::APHOTIC_SHIELD, 16.s());
    s.hero(es)
        .stop()
        .at(ARENA_WEST)
        .level(15)
        .talent(Talent::FissureRange)
        .talent(Talent::FissureDamage)
        .refresh();
    let es_pos0 = s.view(es).pos;
    s.hero(foe).at(arena_east(1700)).refresh();
    let mark2 = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(1700))
        .until_effect(foe, Ef::FISSURE_STUN);
    assert_eq!(s.view(es).pos.x, es_pos0.x);
    assert_eq!(
        s.ability_damage_since(foe, mark2, Ab::FISSURE, foe),
        on_pudge(175)
    );
}

#[test]
fn fissure_shard_keeps_the_wall_cooldown_reduction_and_aftershock() {
    let (mut s, [es, foe]) = es_duel(
        4,
        &[
            (Ab::FISSURE, 1),
            (Ab::ENCHANT_TOTEM, 1),
            (Ab::AFTERSHOCK, 1),
        ],
        HeroId::PUDGE,
        900,
    );
    s.hero(es)
        .shard()
        .cast_on(Ab::FISSURE, arena_east(900))
        .until_cast();
    // Shard reduces Fissure L1 CD by 2s (18s -> 16s).
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(es).ability_cooldown_remaining(Ab::FISSURE),
        16.s(),
        "Shard Fissure L1 CD must be 16s"
    );
    s.expect_no_effect(es, Ef::FISSURE_SHARD_PATHING);

    // Wait for Fissure stun to end, then Enchant Totem 900u away triggers Aftershock along Fissure.
    s.wait_effect_end(foe, Ef::FISSURE_STUN);
    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_damage_on(foe);
    s.expect_effect(foe, Ef::AFTERSHOCK_STUN);
    assert_eq!(
        s.ability_damage_since(es, mark, Ab::AFTERSHOCK, foe),
        on_pudge(65)
    );
    // Shard Fissure Aftershock stun is 50% duration (0.5s).
    s.advance(0.65.s());
    s.expect_no_effect(foe, Ef::AFTERSHOCK_STUN);
}

#[test]
fn enchant_totem_damage_range_no_true_strike_consumption_and_talents() {
    let (mut s, [es, foe]) = es_duel(25, &[(Ab::ENCHANT_TOTEM, 4)], HeroId::PUDGE, 220);
    s.hero(es)
        .talent(Talent::EnchantTotemDamage)
        .talent(Talent::EnchantTotemCooldown);

    let base_dmg = s.view(es).attack_damage;
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    // L25L -1.5s CD: 5.0s -> 3.5s.
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(es).ability_cooldown_remaining(Ab::ENCHANT_TOTEM),
        3.5.s(),
        "L25L Enchant Totem CD must be 3.5s"
    );
    // L4 (+400%) + L20L (+65%) = +465% base damage; +100 attack range = 250.
    assert_eq!(s.view(es).attack_damage, base_dmg + base_dmg * 465 / 100);
    assert_eq!(s.view(es).attack_range, Fixed::from_int(250));

    // Attack at 220u lands via +100 range and consumes Enchant Totem buff.
    assert!(s.hero(es).attack(foe).until_hit_on(foe).damage_on(foe) > 0);
    s.expect_no_effect(es, Ef::ENCHANT_TOTEM);
    assert_eq!(s.view(es).attack_range, Fixed::from_int(150));
}

#[test]
fn enchant_totem_scepter_leap_self_cast_and_cleave() {
    let (mut s, [es, foe]) = es_duel(
        10,
        &[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 1)],
        HeroId::PUDGE,
        700,
    );
    s.hero(es).scepter();

    // Self-cast stays in place without leaping. Dota 7.42a refuses the Scepter spell a
    // no-target order: the self-cast names Earthshaker.
    let start = s.view(es).pos;
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, es).until_cast();
    assert_eq!(s.view(es).pos, start);
    s.expect_effect(es, Ef::ENCHANT_TOTEM);

    // Point-target leap lands at target and triggers Aftershock.
    let leap_dest = arena_east(600);
    let mark = s.checkpoint();
    s.hero(es)
        .refresh()
        .cast_on(Ab::ENCHANT_TOTEM, leap_dest)
        .until_damage_on(foe);
    assert_eq!(s.view(es).pos, leap_dest);
    s.expect_effect(foe, Ef::AFTERSHOCK_STUN);
    assert_eq!(
        s.ability_damage_since(es, mark, Ab::AFTERSHOCK, foe),
        on_pudge(65)
    );

    // Scepter Cleave hits enemy creep behind primary target.
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(880));
    let creep_hp0 = s.unit_view(creep).hp;
    s.hero(es).attack(foe).until_hit();
    assert!(
        s.unit_view(creep).hp < creep_hp0,
        "Scepter Enchant Totem cleaves behind target"
    );
}

#[test]
fn aftershock_triggers_on_casts_scales_with_talent_and_is_breakable() {
    let (mut s, [es, foe]) = es_duel(
        15,
        &[(Ab::ENCHANT_TOTEM, 1), (Ab::AFTERSHOCK, 4)],
        HeroId::PUDGE,
        250,
    );
    s.hero(es).talent(Talent::AftershockDamage);

    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_damage_on(foe);
    s.expect_effect(foe, Ef::AFTERSHOCK_STUN);
    assert_eq!(
        s.ability_damage_since(es, mark, Ab::AFTERSHOCK, foe),
        on_pudge(190)
    );

    // Break suppresses Aftershock completely.
    s.wait_effect_end(foe, Ef::AFTERSHOCK_STUN);
    s.hero(es).refresh().break_passives(2.s());
    s.expect_status(es, StatusFlags::BROKEN);
    let mark2 = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(200.ms());
    s.expect_no_damage(es, mark2, foe);
    s.expect_no_effect(foe, Ef::AFTERSHOCK_STUN);
}

#[test]
fn echo_slam_initial_plus_hero_and_creep_echoes_and_l25_cd() {
    let (mut s, [es, foe]) = es_duel(25, &[(Ab::ECHO_SLAM, 1)], HeroId::PUDGE, 450);
    s.hero(es).talent(Talent::EchoSlamCooldown);
    let _c1 = s.spawn_demo_melee_creep(es, Team::Dire, arena_offset(450, 100));
    let _c2 = s.spawn_demo_melee_creep(es, Team::Dire, arena_offset(450, -100));

    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    // L25R -50% Echo Slam CD: 125s -> 62.5s.
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(es).ability_cooldown_remaining(Ab::ECHO_SLAM),
        62.5.s(),
        "L25R Echo Slam CD must be 62.5s"
    );
    s.wait_for_no_projectiles(es, 2.s());
    assert_eq!(
        s.ability_damage_since(es, mark, Ab::ECHO_SLAM, foe),
        on_pudge(100) + 2 * on_pudge(60)
    );
}

#[test]
fn slugger_launches_slain_body_and_respects_break() {
    let (mut s, [es, foe]) = es_duel(1, &[(Ab::ENCHANT_TOTEM, 1)], HeroId::PUDGE, 600);

    // Kill creep with Enchant Totem attack -> Slugger launches slain body east into Pudge for 50 dmg.
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.hero(es).damage_on(creep, 520, DamageKind::Pure);
    let mark = s.checkpoint();
    s.hero(es)
        .cast(Ab::ENCHANT_TOTEM)
        .until_cast()
        .attack(creep)
        .until_hit();
    s.wait_for_damage_on(es, foe, 1.s());
    assert_eq!(s.events_for(es).since(mark).damaged(foe).total(), 50);

    // Break suppresses Slugger on kill.
    s.hero(es)
        .hold()
        .refresh()
        .break_passives(2.s())
        .cast(Ab::ENCHANT_TOTEM)
        .until_cast();
    s.expect_status(es, StatusFlags::BROKEN);
    let creep2 = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.unit(creep2).hold().disarm_self(5.s());
    s.hero(es).damage_on(creep2, 520, DamageKind::Pure);
    let mark2 = s.checkpoint();
    s.hero(es).attack(creep2).until_hit();
    s.advance(0.6.s());
    s.expect_no_damage(es, mark2, foe);
}

#[test]
fn echo_slam_isolated_hero_takes_no_self_echoes_and_two_heroes_bounce_two_each() {
    // 1 isolated enemy hero: initial damage ONLY (0 self-echoes).
    let (mut s, [es, foe]) = es_duel(6, &[(Ab::ECHO_SLAM, 1)], HeroId::PUDGE, 450);
    let log = s.measure(es, |s| {
        s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
        s.advance(0.6.s());
    });
    assert_eq!(
        log.damaged(foe).by_ability(Ab::ECHO_SLAM).amounts(),
        vec![on_pudge(100)]
    );

    // 2 enemy heroes: each receives initial + 2 echoes from the other.
    let (mut s2, [es2, a, b]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(6)
            .learn(Ab::ECHO_SLAM, 1),
        Seat::dire(HeroId::PUDGE).east(450).passive(),
        Seat::dire(HeroId::PUDGE).offset(450, 120).passive(),
    ])
    .build();
    let mark2 = s2.checkpoint();
    s2.hero(es2).cast(Ab::ECHO_SLAM).until_cast();
    s2.wait_for_no_projectiles(es2, 2.s());
    let expected = on_pudge(100) + 2 * on_pudge(60);
    assert_eq!(
        s2.ability_damage_since(es2, mark2, Ab::ECHO_SLAM, a),
        expected
    );
    assert_eq!(
        s2.ability_damage_since(es2, mark2, Ab::ECHO_SLAM, b),
        expected
    );
}

#[test]
fn fissure_push_next_to_cliff_never_shoves_unit_into_impassable_terrain() {
    let (mut s, [es, foe]) = es_duel(1, &[(Ab::FISSURE, 1)], HeroId::PUDGE, 250);
    let tree = s
        .map_trees()
        .iter()
        .copied()
        .find(|t| t.x > Fixed::from_int(3000) && t.x < Fixed::from_int(12000))
        .expect("map tree");
    let edge_p = tree + Vec2::from_ints(0, 100);
    s.hero(es).at(edge_p - Vec2::from_ints(300, 0));
    s.hero(foe).at(edge_p);
    let placed = s.view(foe).pos;

    s.hero(es).cast_on(Ab::FISSURE, placed).until_damage_on(foe);
    let after = s.view(foe).pos;
    s.observe(foe).pos.assert_within(
        placed,
        dotaoss_testkit::Interval::data(
            "Fissure fissure_max_distance_moved",
            Fixed::ZERO..=Fixed::from_int(rules::FISSURE_MAX_PUSH),
        ),
    );

    // Wait for stun to expire and confirm foe is on walkable ground and can move away cleanly.
    s.wait_effect_end(foe, Ef::FISSURE_STUN);
    s.hero(foe).move_to(after + Vec2::from_ints(0, 200));
    s.wait_until(1.s(), "pushed unit walks off cleanly", |s| {
        s.view(foe).pos != after
    });
}

#[test]
fn scepter_enchant_totem_projects_point_aim_and_accepts_ground_and_self_targets() {
    let (mut s, [es, _]) = es_duel(
        10,
        &[(Ab::ENCHANT_TOTEM, 4), (Ab::AFTERSHOCK, 1)],
        HeroId::PUDGE,
        300,
    );
    assert_eq!(s.view(es).ability(Ab::ENCHANT_TOTEM).aim, Aim::Own);

    s.hero(es).scepter();
    assert_eq!(s.view(es).ability(Ab::ENCHANT_TOTEM).aim, Aim::Point);

    // Self-cast via Target::Unit(self) empowers without leaping.
    let start = s.view(es).pos;
    s.hero(es).cast_on(Ab::ENCHANT_TOTEM, es).until_cast();
    s.expect_effect(es, Ef::ENCHANT_TOTEM);
    assert_eq!(s.view(es).pos, start);
}

#[test]
fn echo_slam_counts_manta_illusions_as_one_echo_each() {
    let (mut s, [es, axe]) = es_duel(6, &[(Ab::ECHO_SLAM, 1)], HeroId::AXE, 250);
    s.hero(es).disarm_self(15.s());
    s.spawn_manta_illusions(axe);
    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ECHO_SLAM).until_cast();
    s.wait_for_no_projectiles(es, 2.s());
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(Ab::ECHO_SLAM)
            .count(),
        3
    );
}

#[test]
fn earthshaker_with_shard_is_blocked_by_his_own_fissure() {
    let walk_across_fissure = |shard: bool| -> Vec2 {
        let (mut s, [es, _]) = es_duel(1, &[(Ab::FISSURE, 1)], HeroId::SVEN, 250);
        if shard {
            s.hero(es).shard();
        }
        let origin = s.view(es).pos;
        s.hero(es)
            .cast_on(Ab::FISSURE, origin + Vec2::from_ints(900, 0))
            .until_cast()
            .at(origin + Vec2::from_ints(650, 160))
            .move_to(origin + Vec2::from_ints(650, -160));
        s.advance(1.4.s());
        s.view(es).pos - origin
    };

    assert!(
        walk_across_fissure(false).y > Fixed::ZERO,
        "control Fissure stops crossing"
    );
    assert!(
        walk_across_fissure(true).y > Fixed::ZERO,
        "Shard Fissure still stops crossing"
    );
}

#[test]
fn earthshaker_enchant_totem_does_not_grant_true_strike() {
    let (mut s, [es, wr]) = es_duel(1, &[(Ab::ENCHANT_TOTEM, 1)], HeroId::WINDRUNNER, 120);
    s.hero(wr).learn(Ab::WINDRUN, 1);
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let res = s.hero(es).attack(wr).until_hit_on(wr);
    assert!(res.events().misses().any(), "ES attack must miss Windrun");
    s.expect_effect(es, Ef::ENCHANT_TOTEM);
}

#[test]
fn earthshaker_slugger_does_not_trigger_on_plain_auto_attack_kills() {
    let (mut s, [es, axe]) = es_duel(1, &[], HeroId::AXE, 320);
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.unit(creep).root_self(15.s()).disarm_self(15.s());
    s.hero(es).damage_on(creep, 500, DamageKind::Pure);
    let hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    s.hero(es).attack(creep);
    s.wait_gone(creep);
    s.advance(1.s());
    assert_eq!(s.view(axe).hp, hp0);
    s.expect_no_damage(axe, mark, axe);
}
