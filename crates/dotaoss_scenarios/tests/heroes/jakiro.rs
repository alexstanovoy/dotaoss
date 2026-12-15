//! Black-box causal end-to-end tests for Jakiro (`npc_dota_hero_jakiro`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn jak_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::JAKIRO).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .facing_each_other()
    .build()
}

#[test]
fn dual_breath_damage_slow_and_dormant_742_bkb() {
    let (mut s, [jak, foe]) = jak_duel(10, &[(Ab::DUAL_BREATH, 4)], HeroId::PUDGE, 400);
    s.hero(jak).disarm_self(20.s());
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));
    let hp0 = s.view(foe).hp;
    s.hero(jak)
        .cast_on(Ab::DUAL_BREATH, arena_east(400))
        .until_cast();
    s.advance(1.8.s());
    s.expect_effect(foe, Ef::DUAL_BREATH_SLOW);
    s.expect_effect(foe, Ef::DUAL_BREATH_BURN);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(168));
    assert!(s.view(foe).hp < hp0);

    // BKB: Fire burn hits, Ice slow stays dormant during BKB and wakes once BKB expires.
    let (mut sb, [jak_b, foe_b]) = jak_duel(10, &[(Ab::DUAL_BREATH, 4)], HeroId::PUDGE, 400);
    sb.hero(jak_b).disarm_self(20.s());
    sb.activate_bkb(foe_b);
    // Wait until ~1.5s remain on 9s BKB, cast Dual Breath -> slow dormant during BKB, wakes on expiry.
    sb.advance(7.3.s());
    let (ms_bkb, hp_bkb) = (sb.view(foe_b).move_speed, sb.view(foe_b).hp);
    sb.hero(jak_b)
        .cast_on(Ab::DUAL_BREATH, arena_east(400))
        .until_cast();
    sb.advance(1.s());
    sb.expect_status(foe_b, StatusFlags::DEBUFF_IMMUNE);
    assert!(sb.view(foe_b).hp < hp_bkb);
    assert_eq!(sb.view(foe_b).move_speed, ms_bkb);
    sb.wait_status_end(foe_b, StatusFlags::DEBUFF_IMMUNE);
    sb.advance(50.ms());
    assert_eq!(sb.view(foe_b).move_speed, Fixed::from_int(168));
}

#[test]
fn ice_path_damage_stun_and_dormant_742_bkb() {
    let (mut s, [jak, foe]) = jak_duel(10, &[(Ab::ICE_PATH, 4)], HeroId::PUDGE, 500);
    s.hero(jak).disarm_self(25.s());

    let mark = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(500))
        .until_effect(foe, Ef::ICE_PATH_STUN);
    assert_eq!(s.ability_damage_since(jak, mark, Ab::ICE_PATH, foe), 37);
    s.expect_status(foe, StatusFlags::STUNNED);

    // BKB: 15 mitigated Magical dmg, stun suppressed while BKB active and wakes on expiry.
    s.wait_effect_end(foe, Ef::ICE_PATH_STUN);
    s.hero(jak).refresh();
    s.activate_bkb(foe);
    s.advance(6.7.s());
    let mark_b = s.checkpoint();
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(500))
        .until_cast();
    s.advance(0.7.s());
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    assert_eq!(s.ability_damage_since(jak, mark_b, Ab::ICE_PATH, foe), 15);
    s.expect_no_status(foe, StatusFlags::STUNNED);
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.expect_status(foe, StatusFlags::STUNNED);
}

#[test]
fn liquid_fire_and_ice_lockstep_and_shared_vs_shard_cooldown() {
    // 1. Lockstep leveling + without Shard, Liquid Fire shares CD with Liquid Ice and splashes creep.
    let (mut s, [jak, foe]) = jak_duel(1, &[(Ab::LIQUID_FIRE, 1)], HeroId::PUDGE, 400);
    assert_eq!(s.view(jak).ability_level(Ab::LIQUID_FIRE), Some(1));
    assert_eq!(s.view(jak).ability_level(Ab::LIQUID_ICE), Some(1));

    s.hero(jak).level(10).skills(&[(Ab::LIQUID_FIRE, 3)]);
    let creep = s.spawn_demo_melee_creep(jak, Team::Dire, arena_east(550));
    s.unit(creep).root_self(25.s()).disarm_self(25.s());
    s.hero(jak)
        .cast_on(Ab::LIQUID_FIRE, foe)
        .until_effect(foe, Ef::LIQUID_FIRE_BURN);
    s.expect_effect(creep, Ef::LIQUID_FIRE_BURN);
    assert!(s.view(jak).ability_cooldown_remaining(Ab::LIQUID_ICE) > 2.6.s());

    // 2. With Shard, Liquid Fire and Liquid Ice have independent cooldowns.
    for (ab, other, ef) in [
        (Ab::LIQUID_FIRE, Ab::LIQUID_ICE, Ef::LIQUID_FIRE_BURN),
        (Ab::LIQUID_ICE, Ab::LIQUID_FIRE, Ef::LIQUID_ICE_DEBUFF),
    ] {
        let (mut sh, [jh, fh]) = jak_duel(10, &[(Ab::LIQUID_FIRE, 4)], HeroId::PUDGE, 400);
        sh.hero(jh).shard().cast_on(ab, fh).until_cast();
        assert!(sh.view(jh).ability_cooldown_remaining(ab) > 3.3.s());
        assert!(sh.view(jh).ability_ready(other));
        sh.wait_effect(fh, ef);
    }
}

#[test]
fn liquid_fire_and_ice_respect_bkb_and_dormant_attack_bonus() {
    let (mut s, [jak, foe]) = jak_duel(10, &[(Ab::LIQUID_FIRE, 4)], HeroId::PUDGE, 350);
    s.activate_bkb(foe);
    let as0 = s.view(foe).attack_speed;
    s.hero(jak)
        .cast_on(Ab::LIQUID_FIRE, foe)
        .until_effect(foe, Ef::LIQUID_FIRE_BURN);
    assert_eq!(s.view(foe).attack_speed, as0);

    // Liquid Ice (4.0s) lands during 9s BKB: 24-dmg on-hit bonus suppressed until BKB expires.
    s.advance(4.8.s());
    s.hero(jak)
        .refresh()
        .cast_on(Ab::LIQUID_ICE, foe)
        .until_effect(foe, Ef::LIQUID_ICE_DEBUFF);
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    let ice_on_hit = |s: &mut TestServer| {
        s.measure(jak, |s| {
            s.hero(jak).attack(foe).until_hit();
            s.hero(jak).stop();
        })
        .damaged(foe)
        .by_ability(Ab::LIQUID_ICE)
        .amounts()
    };
    assert!(!ice_on_hit(&mut s).contains(&24));

    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.expect_effect(foe, Ef::LIQUID_ICE_DEBUFF);
    assert!(ice_on_hit(&mut s).contains(&24));
}

#[test]
fn liquid_fire_and_ice_extended_range_and_tower_burn() {
    // Extended attack range (L15R +175 + Dragon Lance +140): casts at 705u without walking.
    for (ab, ef) in [
        (Ab::LIQUID_FIRE, Ef::LIQUID_FIRE_BURN),
        (Ab::LIQUID_ICE, Ef::LIQUID_ICE_DEBUFF),
    ] {
        let (mut sr, [jr, fr]) = jak_duel(15, &[(Ab::LIQUID_FIRE, 4)], HeroId::PUDGE, 705);
        sr.hero(jr).talent(TalentSlot(3)).item(ItemId::DRAGON_LANCE);
        let from = sr.view(jr).pos;
        sr.hero(jr).cast_on(ab, fr).until_effect(fr, ef);
        assert_eq!(sr.view(jr).pos, from);
    }

    // Liquid Fire targets enemy tower and burns it.
    let (mut st, [jt, _]) = jak_duel(7, &[(Ab::LIQUID_FIRE, 4)], HeroId::PUDGE, 900);
    let tower = st.nearest_tower(jt, Team::Dire, ARENA_WEST);
    let (tower_pos, tower_hp0) = (st.unit_view(tower).pos, st.unit_view(tower).hp);
    st.hero(jt)
        .invulnerable(true)
        .at(tower_pos - Vec2::from_ints(300, 0))
        .cast_on(Ab::LIQUID_FIRE, tower)
        .until_effect(tower, Ef::LIQUID_FIRE_BURN);
    st.advance(1.s());
    assert!(st.unit_view(tower).hp < tower_hp0);
}

#[test]
fn double_trouble_fires_two_projectiles_skips_vanguard_block_and_manual_orb_waits_for_attack_cd() {
    let (mut s, [jak, foe]) = jak_duel(1, &[], HeroId::PUDGE, 350);
    s.hero(jak).item(ItemId::RAPIER).root_self(30.s());
    s.hero(foe).level(25).item(ItemId::VANGUARD);

    let (mut primary_dmgs, mut second_dmgs) = (Vec::new(), Vec::new());
    for _ in 0..8 {
        s.hero(foe).set_pools(100, 100);
        let mark = s.checkpoint();
        s.hero(jak).attack(foe);
        s.wait_until(3.s(), "two Double Trouble hits land", |s| {
            s.events_for(jak)
                .since(mark)
                .damaged(foe)
                .by_attack()
                .count()
                >= 2
        });
        s.hero(jak).stop();
        let amts = s
            .events_for(jak)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .amounts();
        primary_dmgs.push(amts[0]);
        second_dmgs.push(amts[1]);
        s.advance(1.5.s());
    }
    let max_second = *second_dmgs.iter().max().unwrap();
    let min_second = *second_dmgs.iter().min().unwrap();
    let min_primary = *primary_dmgs.iter().min().unwrap();
    assert!(
        max_second - min_second < 25,
        "2nd skips Vanguard: {second_dmgs:?}"
    );
    assert!(
        max_second - min_primary >= 30,
        "1st rolls Vanguard: {primary_dmgs:?}"
    );

    // Manual Liquid Fire/Ice requires a ready attack (does not fire mid-attack-cooldown).
    for ab in [Ab::LIQUID_FIRE, Ab::LIQUID_ICE] {
        let (mut sm, [jm, fm]) = jak_duel(1, &[(Ab::LIQUID_FIRE, 1)], HeroId::PUDGE, 250);
        let m = sm.checkpoint();
        sm.hero(jm).attack(fm);
        sm.wait_until(1.5.s(), "normal attack launches", |s| {
            s.events_for(jm).since(m).attack_launched().any()
        });
        let mana0 = sm.view(jm).mana;
        sm.hero(jm).cast_on(ab, fm);
        sm.advance(100.ms());
        assert!(sm.view(jm).ability_ready(ab));
        assert!(sm.view(jm).mana >= mana0);
    }
}

#[test]
fn macropyre_scepter_pure_bkb_pierce_ice_edge_slow_and_reset_teardown() {
    let (mut s, [jak, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .learn(Ab::MACROPYRE, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(500),
        Seat::dire(HeroId::SVEN).offset(500, 300),
    ])
    .passive()
    .build();
    for u in [jak, foe, edge_foe] {
        s.hero(u).root_self(25.s());
    }
    s.hero(foe).at(arena_east(500));
    s.hero(edge_foe).at(arena_offset(500, 300));
    s.activate_bkb(foe);
    s.activate_bkb(edge_foe);
    let edge_ms0 = s.view(edge_foe).move_speed;
    let hits = s
        .measure(jak, |s| {
            s.hero(jak)
                .cast_on(Ab::MACROPYRE, arena_east(500))
                .until_cast();
            s.advance(2.s());
        })
        .damaged(foe)
        .by_ability(Ab::MACROPYRE)
        .amounts();
    assert!(!hits.is_empty() && hits.iter().all(|&h| h == 90));
    s.expect_effect(foe, Ef::MACROPYRE_BURN);
    s.expect_effect(edge_foe, Ef::MACROPYRE_ICE_SLOW);
    s.expect_no_effect(edge_foe, Ef::MACROPYRE_BURN);
    assert_eq!(s.view(edge_foe).move_speed, edge_ms0.mul_ratio(40, 100));

    // ResetHero tears down active Macropyre zones.
    s.hero(jak).reset_hero();
    s.advance(0.6.s());
    let m_after = s.checkpoint();
    s.advance(1.2.s());
    s.expect_no_damage(jak, m_after, foe);
}

#[test]
fn jakiro_ice_path_releases_late_arrivals_when_the_path_expires() {
    let (mut s, [jak, axe]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .learn(Ab::ICE_PATH, 1)
            .facing(arena_east(800)),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .build();
    s.hero(jak)
        .cast_on(Ab::ICE_PATH, arena_east(800))
        .until_cast();
    // Rank-1 Ice Path: 0.5s delay + 3.0s duration; teleport Axe in at 3.0s (0.5s left).
    s.advance(3.s());
    s.hero(axe).at(arena_east(240));
    s.wait_for_effect(axe, Ef::ICE_PATH_STUN, 0.3.s());
    s.advance(0.6.s());
    s.expect_no_effect(axe, Ef::ICE_PATH_STUN);
}

#[test]
fn every_liquid_frost_instance_deals_its_full_damage() {
    let (mut s, [jak, lion]) = jak_duel(1, &[(Ab::LIQUID_FIRE, 1)], HeroId::LION, 400);
    assert_eq!(s.view(jak).ability_level(Ab::LIQUID_ICE), Some(1));
    s.hero(jak).toggle_auto(Ab::LIQUID_ICE);
    let frost = s
        .measure(jak, |s| {
            s.hero(jak).attack(lion).until_hit_within(3.s());
            s.hero(jak).stop();
            s.advance(6.s());
        })
        .damaged(lion)
        .by_ability(Ab::LIQUID_ICE)
        .amounts();
    assert!(frost.len() >= 10 && frost.iter().all(|&a| a == frost[0]));
}

#[test]
fn macropyre_leaves_trees_on_its_line_standing() {
    let (mut s, [jak, _]) = jak_duel(6, &[(Ab::MACROPYRE, 1)], HeroId::LION, 3000);
    s.plant_tree(jak, arena_east(400));
    let felled_before = s.view_of(jak).felled_trees.len();
    s.hero(jak)
        .cast_on(Ab::MACROPYRE, arena_east(800))
        .until_cast();
    s.advance(1.s());
    assert_eq!(s.view_of(jak).planted_trees.len(), 1);
    assert_eq!(s.view_of(jak).felled_trees.len(), felled_before);
}

#[test]
fn liquid_courage_alternates_faster_and_slower_after_four_hundred_damage() {
    let (mut s, [brew, axe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(12)
            .item(ItemId::DAGON_5),
    ])
    .build();
    assert_eq!(s.view(brew).move_speed, Fixed::from_int(310));
    s.hero(axe)
        .use_item_on(ItemId::DAGON_5, brew)
        .until_effect(brew, Ef::LIQUID_COURAGE);
    let ms_near = |s: &TestServer, want: i32| s.view(brew).move_speed == Fixed::from_int(want);
    assert!(ms_near(&s, 403), "starts fast (403 MS)");
    s.advance(900.ms());
    assert!(ms_near(&s, 403));
    s.wait_until(200.ms(), "toggles to slow phase (279 MS)", |s| {
        ms_near(s, 279)
    });
    s.advance(900.ms());
    assert!(ms_near(&s, 279));
    s.wait_until(200.ms(), "toggles back to fast phase (403 MS)", |s| {
        ms_near(s, 403)
    });
}

#[test]
fn jakiro_double_trouble_continues_firing_second_attack_while_broken() {
    let (mut s, [jak, axe]) = jak_duel(1, &[], HeroId::AXE, 250);
    s.apply_silver_edge_break(jak);
    let hits = s
        .measure(jak, |s| {
            s.hero(jak).attack(axe).until_hit();
            s.hero(jak).stop();
            s.advance(0.5.s());
        })
        .damaged(axe)
        .positive()
        .count();
    s.expect_status(jak, StatusFlags::BROKEN);
    assert_eq!(hits, 2);
}

/// Dota starts Liquid Ice's cooldown when the empowered attack is released.
/// `crates/dotaoss_server/src/game/systems/jakiro.rs:187` spends it at the order's execution.
#[test]
fn dotaoss_bug_liquid_ice_waits_for_attack_windup_before_cooldown() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [jakiro, sven]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .learn(Ab::LIQUID_FIRE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.observe(jakiro).ability(Ab::LIQUID_ICE).level.assert_eq(4);
    s.hero(jakiro).cast_on(Ab::LIQUID_ICE, sven);
    s.advance(366.ms());
    s.observe(jakiro)
        .ability(Ab::LIQUID_ICE)
        .cooldown
        .assert_eq(0.ms());
}
