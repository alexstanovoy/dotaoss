//! Medusa (`npc_dota_hero_medusa`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot,
    Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, secs};

#[test]
fn mana_shield_uses_the_current_hero_level_for_damage_per_mana() {
    for (level, want_min, want_max) in [(1_u8, 232_i32, 235_i32), (20_u8, 121_i32, 124_i32)] {
        let (mut s, [medusa, foe]) =
            TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 400);
        s.hero(medusa).level(level);
        s.hold_and_disarm_all(&[medusa, foe], secs(20.0));

        // 500 Pure -> 490 absorbed at 2.0 + 0.1 * level dmg/mana: L1=233.33, L20=122.5.
        let mp_before = s.view(medusa).mana;
        s.hero(foe).damage_on(medusa, 500, DamageKind::Pure);
        let mp_lost = mp_before - s.view(medusa).mana;
        assert!(
            (want_min..=want_max).contains(&mp_lost),
            "level {level}: expected mana loss in {want_min}..={want_max}, got {mp_lost}"
        );
    }
}

#[test]
fn medusa_base_stats_and_mana_shield_absorption_unbreakable_and_scaling() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 400);
    s.hold_and_disarm_all(&[medusa, foe], secs(40.0));

    let st = s.view(medusa);
    assert_eq!(st.attributes.strength, Fixed::ZERO, "Medusa has 0 STR");
    assert_eq!(st.max_hp, 200, "Medusa L1 max HP is 200");
    assert_eq!(st.move_speed, Fixed::from_int(275), "Medusa base MS is 275");

    // 100 Pure at L1 -> 2 HP lost, ~47 mana spent.
    let mp_before = s.view(medusa).mana;
    let mark = s.checkpoint();
    s.hero(foe).damage_on(medusa, 100, DamageKind::Pure);
    let mp_lost_l1 = mp_before - s.view(medusa).mana;
    assert_eq!(
        s.events_for(medusa).since(mark).damaged(medusa).amounts(),
        vec![2]
    );
    assert!((45..=52).contains(&mp_lost_l1), "L1 mp_lost={mp_lost_l1}");

    // Mana Shield is NOT breakable in 7.42.
    s.apply_silver_edge_break(medusa);
    s.hero(medusa).hold();
    let mp_brk = s.view(medusa).mana;
    let mark = s.checkpoint();
    s.hero(foe).damage_on(medusa, 100, DamageKind::Pure);
    assert_eq!(
        s.events_for(medusa).since(mark).damaged(medusa).amounts(),
        vec![2],
        "Mana Shield must not be breakable"
    );
    assert!(mp_brk - s.view(medusa).mana >= 40);

    // L20 scaling uses much less mana per 100 damage.
    s.hero(medusa).level(20).refresh_hero(false, true);
    let mp_l20 = s.view(medusa).mana;
    s.hero(foe).damage_on(medusa, 100, DamageKind::Pure);
    let mp_lost_l20 = mp_l20 - s.view(medusa).mana;
    assert!(
        mp_lost_l20 < mp_lost_l1 - 15,
        "L20 must improve efficiency (l1={mp_lost_l1}, l20={mp_lost_l20})"
    );

    // At 0 mana, almost full 80 Pure hits HP directly (tiny 1-tick mana regen may soak <= 1).
    s.hero(medusa).set_pools(100, 0);
    let mark = s.checkpoint();
    s.hero(foe).damage_on(medusa, 80, DamageKind::Pure);
    let zero_mp_hit = s.events_for(medusa).since(mark).damaged(medusa).amounts();
    assert_eq!(zero_mp_hit.len(), 1);
    assert!(
        (78..=80).contains(&zero_mp_hit[0]),
        "With 0 mana, 80 Pure must hit HP directly, got {zero_mp_hit:?}"
    );
}

#[test]
fn medusa_split_shot_toggle_secondary_arrows_scepter_talent_and_break() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 350);
    s.hero(medusa).level(20).learn(AbilityId::SPLIT_SHOT, 4);
    s.hero(foe).level(25);
    s.hold_and_disarm_all(&[foe], secs(40.0));
    s.hold_all(&[medusa]);

    let c1 = s.spawn_demo_melee_creep(medusa, Team::Dire, ARENA_WEST + Vec2::from_ints(300, 150));
    let c2 = s.spawn_demo_melee_creep(medusa, Team::Dire, ARENA_WEST + Vec2::from_ints(300, -150));
    s.hero(medusa).cast(AbilityId::SPLIT_SHOT).until_cast();
    assert!(s.view(medusa).has_effect(EffectId::MEDUSA_SPLIT_SHOT));
    s.wait_for_no_projectiles(medusa, secs(1.5));

    let c1_hp = s.unit_view(c1).hp;
    let c2_hp = s.unit_view(c2).hp;
    s.hero(medusa).attack(foe).until_hit();
    s.hero(medusa).hold();
    s.advance(secs(0.5));
    assert!(s.unit_view(c1).hp < c1_hp && s.unit_view(c2).hp < c2_hp);

    // Scepter enables attack modifiers on split arrows (Desolator corruption).
    s.hero(medusa)
        .scepter()
        .item(ItemId::DESOLATOR)
        .talent(TalentSlot(4));
    let c3 = s.spawn_demo_melee_creep(medusa, Team::Dire, ARENA_WEST + Vec2::from_ints(250, 100));
    s.hero(medusa).attack(foe).until_hit();
    s.hero(medusa).hold();
    s.wait_for_unit_effect(c3, EffectId::DESOLATOR_CORRUPTION, secs(1.0));

    // Break disables secondary Split Shot arrows.
    let c4 = s.spawn_demo_melee_creep(medusa, Team::Dire, ARENA_WEST + Vec2::from_ints(250, -100));
    s.apply_silver_edge_break(medusa);
    s.hero(medusa).hold();
    let bmark = s.checkpoint();
    s.hero(medusa).attack(foe).until_hit();
    s.hero(medusa).hold();
    s.advance(secs(0.6));
    assert!(
        s.events_for(medusa)
            .since(bmark)
            .damaged_unit(c4.id())
            .amounts()
            .is_empty(),
        "Break disables Split Shot arrows"
    );
}

#[test]
fn medusa_mystic_snake_bounces_mana_return_bkb_shard_and_talents() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 350);
    s.hero(medusa).level(20).learn(AbilityId::MYSTIC_SNAKE, 4);
    s.hold_and_disarm_all(&[medusa, foe], secs(40.0));

    let creep = s.spawn_demo_melee_creep(
        medusa,
        Team::Dire,
        s.view(foe).pos + Vec2::from_ints(150, 0),
    );
    s.hero(medusa).set_pools(100, 30);
    let foe_mp = s.view(foe).mana;

    let mark = s.checkpoint();
    s.hero(medusa)
        .cast_on(AbilityId::MYSTIC_SNAKE, foe)
        .until_cast();
    let mp_after_cast = s.view(medusa).mana;
    s.advance(secs(2.3));

    assert_eq!(
        s.events_for(medusa)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .amounts(),
        vec![176]
    );
    assert!(
        s.view(foe).mana >= foe_mp,
        "7.42a: Snake must not drain enemy mana"
    );
    assert_eq!(
        s.events_for(medusa)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .amounts(),
        vec![300]
    );
    assert!(
        s.view(medusa).mana > mp_after_cast,
        "Snake must return mana to Medusa"
    );

    // 7.42a: regular Mystic Snake does NOT petrify even with Shard.
    s.hero(medusa)
        .shard()
        .talent(TalentSlot(2))
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(medusa)
        .cast_on(AbilityId::MYSTIC_SNAKE, foe)
        .until_hit();
    assert!(!s.view(foe).has_effect(EffectId::STONE_GAZE_STONE));

    // 7.42 BKB: if enemy pops BKB while Snake is mid-flight, Magical damage hits (71), no petrify/drain.
    s.hero(medusa).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(false, true)
        .item("item_black_king_bar");
    let mark = s.checkpoint();
    s.hero(medusa)
        .cast_on(AbilityId::MYSTIC_SNAKE, foe)
        .until_cast();
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_mp = s.view(foe).mana;
    s.wait_until(secs(1.5), "Mystic Snake hits BKB'd enemy", |s| {
        s.events_for(medusa)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .any()
    });
    assert_eq!(
        s.events_for(medusa)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .amounts(),
        vec![71]
    );
    assert!(!s.view(foe).has_effect(EffectId::STONE_GAZE_STONE));
    assert!(s.view(foe).mana >= bkb_mp - 2);
}

#[test]
fn medusa_gorgon_grasp_rings_root_dot_bkb_and_talents() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 350);
    s.hero(medusa).level(18).learn(AbilityId::GORGON_GRASP, 4);
    s.hold_and_disarm_all(&[medusa, foe], secs(40.0));

    let fpos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(medusa)
        .cast_on(AbilityId::GORGON_GRASP, fpos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::GORGON_GRASP_ROOT, secs(1.5));
    let hits = s
        .events_for(medusa)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
        .amounts();
    assert_eq!(hits[0], 176, "L4 Gorgon Grasp burst through 27% MR");
    assert!(s.view(foe).is_rooted());
    // Root prevents turning.
    let facing_rooted = s.view(foe).facing;
    s.hero(foe)
        .move_direction(ARENA_WEST + Vec2::from_ints(1000, 0));
    s.advance(secs(0.3));
    assert_eq!(
        s.view(foe).facing,
        facing_rooted,
        "Gorgon's Grasp root must prevent turning"
    );

    // 7.42 BKB: real BKB reduces Magical burst to 71 and suppresses root while active.
    s.wait_for_effect_end(foe, EffectId::GORGON_GRASP_ROOT, secs(3.0));
    s.hero(medusa).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(false, true)
        .item("item_black_king_bar");
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let mark = s.checkpoint();
    let bkb_pos = s.view(foe).pos;
    s.hero(medusa)
        .cast_on(AbilityId::GORGON_GRASP, bkb_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::GORGON_GRASP_ROOT, secs(1.2));
    assert_eq!(
        s.events_for(medusa)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
            .amounts()[0],
        71
    );
    assert!(
        !s.view(foe).is_rooted(),
        "dormant Gorgon's Grasp must NOT root while BKB is active"
    );
    // And when shorter Debuff Immunity expires mid-duration, the dormant root activates immediately!
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.wait_for_effect_end(foe, EffectId::GORGON_GRASP_ROOT, secs(3.0));
    s.hero(medusa).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(false, true)
        .spell_immune(secs(1.6));
    let bkb_pos = s.view(foe).pos;
    s.hero(medusa)
        .cast_on(AbilityId::GORGON_GRASP, bkb_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::GORGON_GRASP_ROOT, secs(1.2));
    assert!(!s.view(foe).is_rooted());
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(2.0));
    assert!(
        s.view(foe).is_rooted(),
        "dormant Gorgon's Grasp root must activate once Debuff Immunity expires"
    );

    // Verify Gorgon's Grasp DoT pulses without truncation on 0%-MR creep (L4 = 48 DPS -> 10 per 0.2s beat).
    let creep = s.spawn_demo_melee_creep(medusa, Team::Dire, ARENA_WEST + Vec2::from_ints(0, 400));
    s.hero(medusa).refresh_hero(true, true);
    let cmark = s.checkpoint();
    let cpos = s.unit_view(creep).pos;
    s.hero(medusa)
        .cast_on(AbilityId::GORGON_GRASP, cpos)
        .until_cast();
    s.wait_for_unit_effect(creep, EffectId::GORGON_GRASP_ROOT, secs(1.5));
    s.advance(secs(1.0));
    let c_hits = s
        .events_for(medusa)
        .since(cmark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
        .amounts();
    assert_eq!(c_hits[0], 240, "initial burst on 0% MR creep");
    let dot_beats = &c_hits[1..];
    assert!(
        dot_beats.len() >= 4 && dot_beats.iter().all(|&d| d == 10),
        "L4 Gorgon's Grasp DoT 48 DPS splits into 10-damage 0.2s beats: {c_hits:?}"
    );
}

#[test]
fn medusa_cold_blooded_shard_counter_snake_and_break() {
    let (mut s, [medusa, foe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::MYSTIC_SNAKE, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(6)
                .learn(AbilityId::HEX, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[medusa, foe, lion], secs(20.0));

    assert_eq!(
        s.view(medusa).ability_level(AbilityId::COLD_BLOODED),
        Some(1)
    );
    let mark = s.checkpoint();
    s.hero(lion).cast_on(AbilityId::HEX, medusa).until_cast();
    s.wait_until(secs(1.5), "Cold Blooded counter-snake hits Lion", |s| {
        s.events_for(medusa)
            .since(mark)
            .damaged(lion)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .any()
    });
    assert_eq!(
        s.events_for(medusa)
            .since(mark)
            .damaged(lion)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .amounts(),
        vec![170]
    );
    assert!(!s.view(medusa).ability_ready(AbilityId::COLD_BLOODED));
}

#[test]
fn medusa_stone_gaze_facing_petrify_bkb_phys_amp_and_teardown() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 350);
    s.hero(medusa)
        .level(18)
        .learn(AbilityId::STONE_GAZE, 3)
        .talent(TalentSlot(0)); // L10L: +12% Stone Gaze bonus physical dmg
    s.hold_and_disarm_all(&[medusa, foe], secs(40.0));
    s.hero(foe).spell_immune(secs(10.0));

    let ms_before = s.view(medusa).move_speed;
    s.hero(medusa).cast(AbilityId::STONE_GAZE).until_cast();
    assert!(s.view(medusa).has_effect(EffectId::STONE_GAZE));
    assert_fixed_near(
        s.view(medusa).move_speed,
        ms_before.mul_ratio(3, 2),
        Fixed::from_ratio(1, 50),
        "Stone Gaze +50% MS boost",
    );
    s.wait_for_effect(foe, EffectId::STONE_GAZE_FACING, secs(0.5));

    // After 2.0s facing -> petrified through BKB.
    s.wait_for_effect(foe, EffectId::STONE_GAZE_STONE, secs(2.5));
    assert!(s.view(foe).is_stunned());

    // Physical damage amplification on petrified target vs plain.
    let mark_stoned = s.checkpoint();
    s.hero(medusa).damage_on(foe, 100, DamageKind::Physical);
    let phys_stoned = s.events_for(medusa).since(mark_stoned).damaged(foe).total();

    s.wait_for_effect_end(foe, EffectId::STONE_GAZE_STONE, secs(4.0));
    let mark_plain = s.checkpoint();
    s.hero(medusa).damage_on(foe, 100, DamageKind::Physical);
    let phys_plain = s.events_for(medusa).since(mark_plain).damaged(foe).total();
    assert!(
        phys_stoned > phys_plain + 25,
        "Stone Gaze amplifies Physical damage (stoned={phys_stoned}, plain={phys_plain})"
    );

    s.hero(medusa).reset_hero();
    assert!(!s.view(medusa).has_effect(EffectId::STONE_GAZE));
}

#[test]
fn medusa_stone_gaze_petrified_illusion_is_buried_cleanly() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 350);
    s.hero(medusa).level(18).learn(AbilityId::STONE_GAZE, 3);
    s.hero(foe).item(ItemId::MANTA);
    s.hold_and_disarm_all(&[medusa, foe], secs(30.0));

    s.hero(foe).use_item(ItemId::MANTA).until_completed();
    s.advance(secs(0.3));
    let ills = s.find_units(foe, |u| u.is_illusion && u.hero == Some(HeroId::PUDGE));
    assert!(!ills.is_empty());
    for &ill in &ills {
        s.unit(ill).face_toward(medusa).hold();
    }

    s.hero(medusa).cast(AbilityId::STONE_GAZE).until_cast();
    for ill in ills {
        s.wait_for_unit_gone(ill, secs(3.5));
    }
}

#[test]
fn stone_gaze_facing_applies_both_slows_before_the_global_stats_pass() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 300);
    s.hero(medusa).level(18).learn(AbilityId::STONE_GAZE, 3);
    s.hold_and_disarm_all(&[medusa, foe], secs(20.0));

    let base_ms = s.view(foe).move_speed;
    let base_as = s.view(foe).attack_speed;
    s.hero(medusa).cast(AbilityId::STONE_GAZE).until_cast();
    s.wait_for_effect(foe, EffectId::STONE_GAZE_FACING, secs(0.5));

    assert_fixed_near(
        s.view(foe).move_speed,
        base_ms.mul_ratio(65, 100),
        Fixed::from_ratio(1, 50),
        "Stone Gaze facing -35% MS slow",
    );
    assert_eq!(s.view(foe).attack_speed, base_as - 35);
}

#[test]
fn mystic_snake_does_not_drain_enemy_mana() {
    let (mut s, [medusa, tinker]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, HeroId::TINKER, 350);
    s.hero(medusa).level(20).learn(AbilityId::MYSTIC_SNAKE, 4);
    s.hold_and_disarm_all(&[medusa, tinker], secs(20.0));

    let before = s.view(tinker).mana;
    s.hero(medusa)
        .cast_on(AbilityId::MYSTIC_SNAKE, tinker)
        .until_hit();
    assert!(
        s.view(tinker).mana >= before,
        "7.42a: Mystic Snake must not drain enemy mana"
    );
}

#[test]
fn a_lotus_orb_sends_a_mystic_snake_back_while_the_original_bounces_on() {
    let (mut s, [medusa, foe]) =
        TestServer::arena_duel_held(HeroId::MEDUSA, bota_proto::HeroId::PUDGE, 350);
    s.hero(medusa).level(20).learn(AbilityId::MYSTIC_SNAKE, 4);
    s.hero(foe).item(ItemId::LOTUS_ORB);
    s.hold_and_disarm_all(&[medusa, foe], secs(30.0));

    let creep = s.spawn_demo_melee_creep(
        medusa,
        Team::Dire,
        s.view(foe).pos + Vec2::from_ints(150, 0),
    );
    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();

    let mark = s.checkpoint();
    s.hero(medusa)
        .cast_on(AbilityId::MYSTIC_SNAKE, foe)
        .until_cast();
    s.advance(secs(3.0));

    let evs = s.events_for(medusa).since(mark);
    assert!(
        evs.damaged(foe)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .any(),
        "original snake hits Lotus holder"
    );
    assert!(
        evs.damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .any(),
        "original snake bounces to creep"
    );
    assert!(
        evs.damaged(medusa)
            .by(Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
            .any(),
        "reflected snake hits Medusa"
    );
}

#[test]
fn medusa_stone_gaze_slows_facing_enemy_turn_rate() {
    use bota_proto::{AbilityId, Fixed, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};
    let ang_diff = |a: u16, b: u16| a.wrapping_sub(b).min(b.wrapping_sub(a));
    // PATH-07: Medusa Stone Gaze slows facing enemy's turn rate (turns strictly less per step).
    let (mut srv7, [medusa, sven7]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STONE_GAZE, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    // Baseline turn speed: face West, issue East move, measure angle delta after 2 steps.
    let sp = srv7.view(sven7).pos;
    srv7.hero(sven7).face_toward(ARENA_WEST);
    srv7.advance(ms(100));
    let base_f0 = srv7.view(sven7).facing.brads;
    srv7.hero(sven7).move_to(sp + Vec2::from_ints(600, 0));
    srv7.advance(ms(33));
    let base_turn_delta = ang_diff(srv7.view(sven7).facing.brads, base_f0);
    // Reset Sven facing directly toward Medusa, cast Stone Gaze, wait until slowed, measure turn again.
    srv7.hero(sven7).at(sp).face_toward(ARENA_WEST);
    srv7.advance(ms(100));
    srv7.hero(medusa).refresh();
    srv7.hero(medusa).cast(AbilityId::STONE_GAZE);
    srv7.wait_until(secs(1.5), "Sven slowed by Stone Gaze", |s| {
        s.view(sven7).move_speed < Fixed::from_int(230)
    });
    let gaze_f0 = srv7.view(sven7).facing.brads;
    srv7.hero(sven7).move_to(sp + Vec2::from_ints(600, 0));
    srv7.advance(ms(33));
    let gaze_turn_delta = ang_diff(srv7.view(sven7).facing.brads, gaze_f0);
    assert!(
        gaze_turn_delta < base_turn_delta,
        "PATH-07: Stone Gaze must slow turn rate (base={base_turn_delta}, gaze={gaze_turn_delta})"
    );
}

#[test]
fn medusa_cold_blooded_ignores_unit_target_wrath_beyond_2000u() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Medusa Cold Blooded ignores unit-target Wrath from > 2000u.
    let counter_cd = |dist: i32| {
        let (mut s, [np, medusa]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::FURION)
                    .at(arena_east(dist))
                    .learn(Ab::WRATH_OF_NATURE, 1),
                SeatSpec::dire(HeroId::MEDUSA)
                    .at(ARENA)
                    .learn(Ab::MYSTIC_SNAKE, 1)
                    .shard(),
            ])
            .build();
        assert_eq!(
            s.view(medusa).ability_cooldown_remaining(Ab::COLD_BLOODED),
            ms(0)
        );
        let m = s.checkpoint();
        s.hero(np).cast_on(Ab::WRATH_OF_NATURE, medusa).until_cast();
        s.wait_until(secs(2.2), "Wrath hits Medusa", |s| {
            s.events_for(np)
                .since(m)
                .damaged(medusa)
                .by(Inflictor::Ability(Ab::WRATH_OF_NATURE))
                .any()
        });
        s.view(medusa).ability_cooldown_remaining(Ab::COLD_BLOODED)
    };
    assert!(
        counter_cd(550) > ms(0),
        "within 2000u triggers Cold Blooded"
    );
    assert_eq!(
        counter_cd(2800),
        ms(0),
        "beyond 2000u leaves Cold Blooded ready"
    );
}

#[test]
fn medusa_gorgons_grasp_hits_an_enemy_only_once_across_volley_overlap() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dusa, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let target = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(dusa)
        .cast_on(AbilityId::GORGON_GRASP, target)
        .until_cast_within(secs(1.0));
    s.advance(secs(1.7));
    let bursts: Vec<i32> = s
        .events_for(dusa)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::GORGON_GRASP)
        .amounts()
        .into_iter()
        .filter(|&a| a >= 35)
        .collect();
    assert_eq!(bursts.len(), 1, "only one burst per cast: {bursts:?}");
}

#[test]
fn medusa_split_shot_reduces_primary_target_attack_damage() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [medusa, lion]) = TestServer::arena_duel_at(HeroId::MEDUSA, HeroId::LION, 300);
    s.hero(medusa).learn(AbilityId::SPLIT_SHOT, 1);

    let m1 = s.checkpoint();
    s.hero(medusa).attack(lion).until_hit();
    s.hero(medusa).stop();
    let off_dmg = s.events_for(lion).since(m1).damaged(lion).amounts()[0];
    s.advance(secs(0.7));

    s.hero(medusa).cast(AbilityId::SPLIT_SHOT);
    s.wait_for_effect(medusa, EffectId::MEDUSA_SPLIT_SHOT, secs(0.5));
    let m2 = s.checkpoint();
    s.hero(medusa).attack(lion).until_hit();
    let on_dmg = s.events_for(lion).since(m2).damaged(lion).amounts()[0];
    let expected = off_dmg / 2;
    assert!(
        (on_dmg - expected).abs() <= 4 && on_dmg * 100 <= off_dmg * 56,
        "off={off_dmg}, on={on_dmg}"
    );
}

#[test]
fn medusa_illusions_created_with_split_shot_active_inherit_split_shot() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [medusa, _axe]) = TestServer::arena_duel_at(HeroId::MEDUSA, HeroId::AXE, 400);
    s.hero(medusa)
        .learn(AbilityId::SPLIT_SHOT, 1)
        .item(ItemId::MANTA)
        .cast(AbilityId::SPLIT_SHOT);
    s.wait_for_effect(medusa, EffectId::MEDUSA_SPLIT_SHOT, secs(0.5));
    s.hero(medusa).use_item(ItemId::MANTA);
    s.wait_until(secs(0.5), "2 Medusa illusions", |s| {
        s.illusions_of(medusa).len() == 2
    });
    assert!(
        s.illusions_of(medusa)
            .iter()
            .all(|&u| s.unit_view(u).has_effect(EffectId::MEDUSA_SPLIT_SHOT))
    );
}

#[test]
fn medusa_mystic_snake_projectile_speed_increases_per_jump() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [medusa, axe, lion, zeus]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .learn(AbilityId::MYSTIC_SNAKE, 4),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 800)),
            SeatSpec::dire(HeroId::ZEUS).at(east(ARENA_WEST, 1200)),
        ])
        .build();
    for seat in [axe, lion, zeus] {
        s.hero(seat).stun(seat, secs(6.0));
    }
    let mark = s.checkpoint();
    s.hero(medusa).cast_on(AbilityId::MYSTIC_SNAKE, axe);
    let snake = Inflictor::Ability(AbilityId::MYSTIC_SNAKE);
    s.wait_until(secs(6.0), "Mystic Snake hits Zeus", |s| {
        s.events_for(zeus).since(mark).damaged(zeus).by(snake).any()
    });
    let t0 = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(snake)
        .first_time()
        .expect("Axe hit");
    let t1 = s
        .events_for(lion)
        .since(mark)
        .damaged(lion)
        .by(snake)
        .first_time()
        .expect("Lion hit");
    let t2 = s
        .events_for(zeus)
        .since(mark)
        .damaged(zeus)
        .by(snake)
        .first_time()
        .expect("Zeus hit");
    let leg1 = t1.saturating_sub(t0);
    let leg2 = t2.saturating_sub(t1);
    assert!(
        leg2 < leg1 && (ms(590)..=ms(750)).contains(&leg1) && (ms(490)..=ms(650)).contains(&leg2),
        "leg1={leg1:?}, leg2={leg2:?}"
    );
}

#[test]
fn medusa_gorgons_grasp_volleys_advance_forward_by_volley_spread() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [medusa, axe]) = TestServer::arena_duel_at(HeroId::MEDUSA, HeroId::AXE, 800);
    s.hero(medusa).learn(AbilityId::GORGON_GRASP, 1);
    s.hero(axe).stun(axe, secs(4.0));
    let mark = s.checkpoint();
    let t_start = s.game_time();
    s.hero(medusa)
        .cast_on(AbilityId::GORGON_GRASP, east(ARENA_WEST, 400));
    s.wait_until(secs(3.0), "Gorgon's Grasp hits Axe at +800u", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
            .any()
    });
    let hit_time = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::GORGON_GRASP))
        .first_time()
        .expect("hit time");
    let elapsed = hit_time.saturating_sub(t_start);
    assert!(
        elapsed >= ms(1150) && s.view(axe).has_effect(EffectId::GORGON_GRASP_ROOT),
        "elapsed={elapsed:?}"
    );
}
