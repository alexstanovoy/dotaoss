//! Black-box causal end-to-end tests for Earthshaker (`npc_dota_hero_earthshaker`, Dota 7.42a).

use bota_core::{Talent, rules};
use bota_proto::{
    AbilityId, Aim, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

/// Magical damage a level-1 Pudge takes from `raw`, accounting for 25% base + 16*0.125% = 27% MR.
fn on_pudge(raw: i32) -> i32 {
    (raw * 73 + 99) / 100
}

#[test]
fn earthshaker_base_stats_and_base_damage_talent() {
    let (mut s, [es, _]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es)
        .level(10)
        .skills(&[(AbilityId::ENCHANT_TOTEM, 1)]);
    let base_before = s.view(es).attack_damage;
    s.hero(es).talent(Talent::AttackBaseDamage25);
    assert_eq!(s.view(es).attack_damage, base_before + 25);

    // +100% base damage Enchant Totem doubles base + 25 (proving +25 is base damage).
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    assert_eq!(s.view(es).attack_damage, (base_before + 25) * 2);
}

#[test]
fn fissure_damage_stun_push_wall_blocking_and_talents() {
    let (mut s, [es, foe, ally_disp]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTHSHAKER)
                .at(ARENA_WEST)
                .learn(AbilityId::FISSURE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(600)),
            SeatSpec::dire(HeroId::ABADDON)
                .at(arena_offset(600, 250))
                .learn(AbilityId::APHOTIC_SHIELD, 1)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hero(es).at(ARENA_WEST).disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(600)).disarm_self(secs(20.0));
    s.hero(ally_disp)
        .at(arena_offset(600, 400))
        .disarm_self(secs(20.0));

    let target_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::FISSURE, target_pos)
        .until_effect(foe, EffectId::FISSURE_STUN);
    s.advance(ms(50));

    assert_eq!(
        s.ability_damage_since(foe, mark, AbilityId::FISSURE, foe),
        on_pudge(100)
    );
    assert!(s.view(foe).has_effect(EffectId::FISSURE_STUN));
    let pushed = s.view(foe).pos;
    assert_ne!(
        pushed, target_pos,
        "unit on Fissure line must be pushed aside"
    );
    assert!(pushed.within(target_pos, Fixed::from_int(rules::FISSURE_MAX_PUSH + 1)));

    // Basic dispel (Lotus Orb) does not remove Fissure stun; strong dispel (Aphotic Shield) does.
    s.hero(ally_disp)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    assert!(s.view(foe).has_effect(EffectId::FISSURE_STUN));
    s.hero(ally_disp)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe)
        .until_cast();
    assert!(!s.view(foe).has_effect(EffectId::FISSURE_STUN));

    // Wall blocks walking straight across north -> south while active.
    let north = arena_offset(600, 150);
    let south = arena_offset(600, -150);
    s.hero(foe).at(north).move_to(south);
    s.advance(secs(1.1));
    assert!(
        s.view(foe).pos.y > ARENA_WEST.y - Fixed::from_int(50),
        "Fissure wall must block straight north->south crossing"
    );

    // After 6.5s expiry, path is clear again.
    s.advance(secs(6.0));
    s.hero(foe).at(north).move_to(south).until_arrived();

    // Wait for Abaddon's Aphotic Shield from the dispel check to expire before measuring exact L10L Fissure damage.
    s.wait_for_effect_end(foe, EffectId::APHOTIC_SHIELD, secs(16.0));
    // L15R +200 Fissure range (1600 -> 1800) and L10L +75 damage hit foe at 1700u without moving.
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
        .cast_on(AbilityId::FISSURE, arena_east(1700))
        .until_effect(foe, EffectId::FISSURE_STUN);
    s.advance(ms(50));
    assert!(
        (s.view(es).pos.x - es_pos0.x).abs() < Fixed::from_int(10),
        "1800 range casts at 1700u without walking east (before={es_pos0:?}, after={:?})",
        s.view(es).pos
    );
    assert_eq!(
        s.ability_damage_since(foe, mark2, AbilityId::FISSURE, foe),
        on_pudge(175)
    );
}

#[test]
fn fissure_shard_keeps_the_wall_cooldown_reduction_and_aftershock() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es)
        .level(4)
        .skills(&[
            (AbilityId::FISSURE, 1),
            (AbilityId::ENCHANT_TOTEM, 1),
            (AbilityId::AFTERSHOCK, 1),
        ])
        .shard();
    s.hero(foe).at(arena_east(900)).disarm_self(secs(20.0));

    s.hero(es)
        .cast_on(AbilityId::FISSURE, arena_east(900))
        .until_cast();
    // Shard reduces Fissure L1 CD by 2s (18s -> 16s = 480 ticks).
    let cd = s.view(es).ability(AbilityId::FISSURE).cooldown_left;
    assert!(
        (475..=480).contains(&cd),
        "Shard Fissure L1 CD must be 16s, got {cd} ticks"
    );
    assert!(!s.view(es).has_effect(EffectId::FISSURE_SHARD_PATHING));

    // Wait for Fissure stun to end, then cast Enchant Totem 900u away -> triggers Aftershock along Fissure!
    s.wait_for_effect_end(foe, EffectId::FISSURE_STUN, secs(2.0));
    let mark = s.checkpoint();
    s.hero(es)
        .cast(AbilityId::ENCHANT_TOTEM)
        .until_damage_on(foe);
    assert!(s.view(foe).has_effect(EffectId::AFTERSHOCK_STUN));
    assert_eq!(
        s.ability_damage_since(es, mark, AbilityId::AFTERSHOCK, foe),
        on_pudge(65)
    );
    // Shard Fissure Aftershock stun is 50% duration (0.5s).
    s.advance(secs(0.65));
    assert!(!s.view(foe).has_effect(EffectId::AFTERSHOCK_STUN));
}

#[test]
fn enchant_totem_damage_range_no_true_strike_consumption_and_talents() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es)
        .level(25)
        .skills(&[(AbilityId::ENCHANT_TOTEM, 4)])
        .talent(Talent::EnchantTotemDamage)
        .talent(Talent::EnchantTotemCooldown);
    s.hero(foe).at(arena_east(220)).disarm_self(secs(10.0));

    let base_dmg = s.view(es).attack_damage;
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    // L25L -1.5s CD: 5.0s -> 3.5s (105 ticks).
    let cd = s.view(es).ability(AbilityId::ENCHANT_TOTEM).cooldown_left;
    assert!((102..=105).contains(&cd), "expected 3.5s CD, got {cd}");
    // L4 (+400%) + L20L (+65%) = +465% base damage; +100 attack range = 250.
    assert_eq!(s.view(es).attack_damage, base_dmg + base_dmg * 465 / 100);
    assert_eq!(s.view(es).attack_range, Fixed::from_int(250));

    // Attack at 220u lands via +100 range and consumes Enchant Totem buff.
    let mark = s.checkpoint();
    s.hero(es).attack(foe).until_hit();
    assert!(s.attack_damage_since(es, mark, foe) > 0);
    assert!(!s.view(es).has_effect(EffectId::ENCHANT_TOTEM));
    assert_eq!(s.view(es).attack_range, Fixed::from_int(150));
}

#[test]
fn enchant_totem_scepter_leap_self_cast_and_cleave() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es)
        .level(10)
        .skills(&[(AbilityId::ENCHANT_TOTEM, 4), (AbilityId::AFTERSHOCK, 1)])
        .scepter();
    s.hero(foe).at(arena_east(700)).disarm_self(secs(20.0));

    // Self-cast stays in place without leaping.
    let start = s.view(es).pos;
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    assert_eq!(s.view(es).pos, start);
    assert!(s.view(es).has_effect(EffectId::ENCHANT_TOTEM));

    // Point-target leap lands at target and triggers Aftershock.
    s.hero(es).refresh();
    let leap_dest = arena_east(600);
    let mark = s.checkpoint();
    s.hero(es)
        .cast_on(AbilityId::ENCHANT_TOTEM, leap_dest)
        .until_damage_on(foe);
    assert_eq!(s.view(es).pos, leap_dest);
    assert!(s.view(foe).has_effect(EffectId::AFTERSHOCK_STUN));
    assert_eq!(
        s.ability_damage_since(es, mark, AbilityId::AFTERSHOCK, foe),
        on_pudge(65)
    );

    // Scepter Cleave hits enemy creep behind primary target.
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(880));
    let creep_hp0 = s.unit_view(creep).hp;
    s.hero(es).attack(foe).until_hit();
    assert!(
        s.unit_view(creep).hp < creep_hp0,
        "Scepter Enchant Totem attack must cleave behind target"
    );
}

#[test]
fn aftershock_triggers_on_casts_scales_with_talent_and_is_breakable() {
    let (mut s, [es, foe, sd]) =
        TestServer::arena_vs_two(HeroId::EARTHSHAKER, HeroId::PUDGE, HeroId::SHADOW_DEMON);
    s.hero(es)
        .level(15)
        .skills(&[(AbilityId::ENCHANT_TOTEM, 1), (AbilityId::AFTERSHOCK, 4)])
        .talent(Talent::AftershockDamage);
    s.hero(foe).at(arena_east(250)).disarm_self(secs(20.0));
    s.hero(sd)
        .level(6)
        .at(arena_offset(0, 450))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));

    let mark = s.checkpoint();
    s.hero(es)
        .cast(AbilityId::ENCHANT_TOTEM)
        .until_damage_on(foe);
    assert!(s.view(foe).has_effect(EffectId::AFTERSHOCK_STUN));
    assert_eq!(
        s.ability_damage_since(es, mark, AbilityId::AFTERSHOCK, foe),
        on_pudge(190)
    );

    // Break suppresses Aftershock completely.
    s.wait_for_effect_end(foe, EffectId::AFTERSHOCK_STUN, secs(3.0));
    s.hero(es).refresh();
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, es)
        .until_cast();
    s.wait_for_status(es, bota_proto::StatusFlags::BROKEN, secs(2.0));
    let mark2 = s.checkpoint();
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    s.advance(ms(200));
    assert_eq!(
        s.ability_damage_since(es, mark2, AbilityId::AFTERSHOCK, foe),
        0
    );
    assert!(!s.view(foe).has_effect(EffectId::AFTERSHOCK_STUN));
}

#[test]
fn echo_slam_initial_plus_hero_and_creep_echoes_and_l25_cd() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es)
        .level(25)
        .skills(&[(AbilityId::ECHO_SLAM, 1)])
        .talent(Talent::EchoSlamCooldown);
    s.hero(foe).at(arena_east(450)).disarm_self(secs(10.0));
    let _c1 = s.spawn_demo_melee_creep(es, Team::Dire, arena_offset(450, 100));
    let _c2 = s.spawn_demo_melee_creep(es, Team::Dire, arena_offset(450, -100));

    let mark = s.checkpoint();
    s.hero(es).cast(AbilityId::ECHO_SLAM).until_cast();
    // L25R -50% Echo Slam CD: 125s -> 62.5s (1875 ticks).
    let cd = s.view(es).ability(AbilityId::ECHO_SLAM).cooldown_left;
    assert!((1872..=1875).contains(&cd), "expected 62.5s CD, got {cd}");
    s.advance(secs(0.8));

    assert_eq!(
        s.ability_damage_since(es, mark, AbilityId::ECHO_SLAM, foe),
        on_pudge(100) + 2 * on_pudge(60)
    );
}

#[test]
fn slugger_launches_slain_body_and_respects_break() {
    let (mut s, [es, foe, sd]) =
        TestServer::arena_vs_two(HeroId::EARTHSHAKER, HeroId::PUDGE, HeroId::SHADOW_DEMON);
    s.hero(es).skills(&[(AbilityId::ENCHANT_TOTEM, 1)]);
    s.hero(foe).at(arena_east(600)).disarm_self(secs(20.0));
    s.hero(sd)
        .level(6)
        .at(arena_offset(0, 450))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));

    // Kill creep with Enchant Totem attack -> Slugger launches slain body east into Pudge for 50 dmg.
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.hero(es).damage_on(creep, 520, DamageKind::Pure);
    let mark = s.checkpoint();
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    s.hero(es).attack(creep).until_hit();
    s.advance(secs(0.6));
    assert_eq!(
        s.events_for(es).since(mark).damaged(foe).total(),
        50,
        "Slugger L1 melee creep body must deal 50 post-MR damage to Pudge"
    );

    // Break suppresses Slugger on kill.
    s.hero(es).refresh();
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, es)
        .until_cast();
    s.wait_for_status(es, bota_proto::StatusFlags::BROKEN, secs(2.0));
    let creep2 = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.hero(es).damage_on(creep2, 520, DamageKind::Pure);
    let mark2 = s.checkpoint();
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    s.hero(es).attack(creep2).until_hit();
    s.advance(secs(0.6));
    assert_eq!(s.events_for(es).since(mark2).damaged(foe).total(), 0);
}

#[test]
fn echo_slam_isolated_hero_takes_no_self_echoes_and_two_heroes_bounce_two_each() {
    // 1 isolated enemy hero: initial damage ONLY (0 self-echoes).
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es).level(6).skills(&[(AbilityId::ECHO_SLAM, 1)]);
    s.hero(foe).at(arena_east(450)).disarm_self(secs(5.0));
    let mark = s.checkpoint();
    s.hero(es).cast(AbilityId::ECHO_SLAM).until_cast();
    s.advance(secs(0.6));
    assert_eq!(
        s.events_for(es)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ECHO_SLAM))
            .amounts(),
        vec![on_pudge(100)]
    );

    // 2 enemy heroes: each receives initial + 2 echoes from the other.
    let (mut s2, [es2, a, b]) =
        TestServer::arena_vs_two(HeroId::EARTHSHAKER, HeroId::PUDGE, HeroId::PUDGE);
    s2.hero(es2).level(6).skills(&[(AbilityId::ECHO_SLAM, 1)]);
    s2.hero(a).at(arena_east(450)).disarm_self(secs(5.0));
    s2.hero(b).at(arena_offset(450, 120)).disarm_self(secs(5.0));
    let mark2 = s2.checkpoint();
    s2.hero(es2).cast(AbilityId::ECHO_SLAM).until_cast();
    s2.advance(secs(0.8));
    let expected = on_pudge(100) + 2 * on_pudge(60);
    assert_eq!(
        s2.ability_damage_since(es2, mark2, AbilityId::ECHO_SLAM, a),
        expected
    );
    assert_eq!(
        s2.ability_damage_since(es2, mark2, AbilityId::ECHO_SLAM, b),
        expected
    );
}

#[test]
fn fissure_push_next_to_cliff_never_shoves_unit_into_impassable_terrain() {
    let (mut s, [es, foe]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es).skills(&[(AbilityId::FISSURE, 1)]);
    // Use a real map cliff boundary near Radiant mid-river / high-ground edge.
    let trees = s.session(es).statics().trees().to_vec();
    let tree = trees
        .iter()
        .copied()
        .find(|t| t.x > Fixed::from_int(3000) && t.x < Fixed::from_int(12000))
        .expect("map tree");
    let edge_p = tree + Vec2::from_ints(0, 100);
    let caster_p = edge_p - Vec2::from_ints(300, 0);
    s.hero(es).at(caster_p);
    s.hero(foe).at(edge_p).disarm_self(secs(10.0));
    let placed = s.view(foe).pos;

    s.hero(es)
        .cast_on(AbilityId::FISSURE, placed)
        .until_damage_on(foe);
    let after = s.view(foe).pos;
    assert!(
        after.within(placed, Fixed::from_int(rules::FISSURE_MAX_PUSH + 1)),
        "push must stay bounded by fissure_max_distance_moved"
    );
    // Wait for stun to expire and confirm foe is on walkable ground and can move away cleanly.
    s.wait_for_effect_end(foe, EffectId::FISSURE_STUN, secs(2.0));
    let walk_to = after + Vec2::from_ints(0, 200);
    s.hero(foe).move_to(walk_to);
    s.advance(secs(0.6));
    assert_ne!(
        s.view(foe).pos,
        after,
        "Fissure push must leave unit on walkable ground, not stuck in impassable terrain"
    );
}

#[test]
fn scepter_enchant_totem_projects_point_aim_and_accepts_ground_and_self_targets() {
    let (mut s, [es, _]) = TestServer::arena_duel(HeroId::EARTHSHAKER, HeroId::PUDGE);
    s.hero(es)
        .level(10)
        .skills(&[(AbilityId::ENCHANT_TOTEM, 4), (AbilityId::AFTERSHOCK, 1)]);
    assert_eq!(s.view(es).ability(AbilityId::ENCHANT_TOTEM).aim, Aim::Own);

    s.hero(es).scepter();
    assert_eq!(s.view(es).ability(AbilityId::ENCHANT_TOTEM).aim, Aim::Point);

    // Self-cast via Target::Unit(self) empowers without leaping.
    let start = s.view(es).pos;
    s.hero(es)
        .cast_on(AbilityId::ENCHANT_TOTEM, es)
        .until_cast();
    assert!(s.view(es).has_effect(EffectId::ENCHANT_TOTEM));
    assert_eq!(s.view(es).pos, start);
}

#[test]
fn echo_slam_counts_manta_illusions_as_one_echo_each() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [es, axe]) = TestServer::arena_duel_at(HeroId::EARTHSHAKER, HeroId::AXE, 250);
    s.hero(es)
        .level(6)
        .skills(&[(AbilityId::ECHO_SLAM, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).item(ItemId::MANTA).at(arena_east(250)).stop();
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Axe + 2 Manta illusions present", |s| {
        s.view_of(axe)
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::AXE))
            .count()
            == 3
    });
    let mark = s.checkpoint();
    s.hero(es).cast(AbilityId::ECHO_SLAM).until_cast();
    s.advance(secs(2.0));
    let instances = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ECHO_SLAM))
        .count();
    assert_eq!(instances, 3);
}

#[test]
fn earthshaker_with_shard_is_blocked_by_his_own_fissure() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn walk_across_fissure(shard: bool) -> Vec2 {
        let b = TestServer::builder().arena_defaults();
        let mut es_spec = SeatSpec::radiant(HeroId::EARTHSHAKER)
            .at(ARENA_WEST)
            .learn(AbilityId::FISSURE, 1);
        if shard {
            es_spec = es_spec.shard();
        }
        let (mut s, [es, _foe]) = b
            .seats([es_spec, SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST)])
            .build();
        let origin = s.view(es).pos;
        s.hero(es)
            .cast_on(AbilityId::FISSURE, origin + Vec2::from_ints(900, 0))
            .until_cast_within(secs(1.5));
        s.hero(es).at(origin + Vec2::from_ints(650, 160));
        s.hero(es).move_to(origin + Vec2::from_ints(650, -160));
        s.advance(secs(1.4));
        s.view(es).pos - origin
    }

    let ordinary = walk_across_fissure(false);
    assert!(
        ordinary.y > Fixed::ZERO,
        "control Fissure stops crossing: {ordinary:?}"
    );
    let upgraded = walk_across_fissure(true);
    assert!(
        upgraded.y > Fixed::ZERO,
        "Shard Fissure must still stop crossing to south side: {upgraded:?}"
    );
}

#[test]
fn earthshaker_enchant_totem_does_not_grant_true_strike() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [es, wr]) = TestServer::arena_duel_at(HeroId::EARTHSHAKER, HeroId::WINDRUNNER, 120);
    s.hero(es).skills(&[(AbilityId::ENCHANT_TOTEM, 1)]);
    s.hero(wr)
        .skills(&[(AbilityId::WINDRUN, 1)])
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(120));
    s.hero(es).cast(AbilityId::ENCHANT_TOTEM).until_cast();
    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    s.wait_for_effect(wr, EffectId::WINDRUN, secs(1.0));
    let mark = s.checkpoint();
    let wr_id = s.entity_of(es, wr).unwrap();
    s.hero(es).attack(wr);
    s.wait_until(secs(2.0), "ES attack misses Windrun", |s| {
        s.events_for(es)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Missed { target, .. } if target == wr_id))
    });
    assert!(
        s.view(es).has_effect(EffectId::ENCHANT_TOTEM),
        "miss does not consume Enchant Totem"
    );
}

#[test]
fn earthshaker_slugger_does_not_trigger_on_plain_auto_attack_kills() {
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [es, axe]) = TestServer::arena_duel_at(HeroId::EARTHSHAKER, HeroId::AXE, 320);
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(320));
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(120));
    s.unit(creep).root_self(secs(15.0)).disarm_self(secs(15.0));
    s.hero(es).damage_on(creep, 500, DamageKind::Pure);
    let hp0 = s.view(axe).hp;
    let mark = s.checkpoint();
    s.hero(es).attack(creep);
    s.wait_until(secs(2.0), "creep dies to plain auto-attack", |s| {
        s.try_unit_view(creep).is_none()
    });
    s.advance(secs(1.0));
    assert_eq!(s.view(axe).hp, hp0);
    assert_eq!(s.events_for(axe).since(mark).damaged(axe).count(), 0);
}
