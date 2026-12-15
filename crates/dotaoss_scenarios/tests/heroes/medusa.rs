//! Medusa (`npc_dota_hero_medusa`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags as Sf,
    TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{
    ab_amounts, arena_facing, dire, hit_dmg, passive_vs_pudge, rad, wait_ab_hit,
};

fn dusa_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MEDUSA, lvl, skills, dx)
}

#[test]
fn mana_shield_uses_the_current_hero_level_for_damage_per_mana() {
    for (level, want_min, want_max) in [(1_u8, 232_i32, 235_i32), (20_u8, 121_i32, 124_i32)] {
        let (mut s, [medusa, foe]) = dusa_p(level, &[], 400);
        // 500 Pure -> 490 absorbed at 2.0 + 0.1 * level dmg/mana: L1=233.33, L20=122.5.
        let mp_before = s.view(medusa).mana;
        s.hero(foe).damage_on(medusa, 500, DamageKind::Pure);
        let mp_lost = mp_before - s.view(medusa).mana;
        assert!((want_min..=want_max).contains(&mp_lost));
    }
}

#[test]
fn medusa_base_stats_and_mana_shield_absorption_unbreakable_and_scaling() {
    let (mut s, [medusa, foe]) = dusa_p(1, &[], 400);
    let st = s.view(medusa);
    assert_eq!(
        (st.attributes.strength, st.max_hp, st.move_speed),
        (Fixed::ZERO, 200, Fixed::from_int(275))
    );
    let pure_dmg = |s: &mut TestServer, amt: u16| {
        s.measure(medusa, |s| {
            s.hero(foe).damage_on(medusa, amt, DamageKind::Pure);
        })
        .damaged(medusa)
        .amounts()
    };

    // 100 Pure at L1 -> 2 HP lost, ~47 mana spent.
    let mp_before = s.view(medusa).mana;
    assert_eq!(pure_dmg(&mut s, 100), [2]);
    let mp_lost_l1 = mp_before - s.view(medusa).mana;
    // Level 1 absorbs 98 damage at 2.1 per mana. Remaining whole mana floors.
    assert_eq!(mp_lost_l1, (98 * 10 + 20) / 21);

    // Mana Shield is NOT breakable in 7.42.
    s.break_passives(medusa, 4.s());
    s.hero(medusa).hold();
    let mp_brk = s.view(medusa).mana;
    assert_eq!(pure_dmg(&mut s, 100), [2]);
    assert!(mp_brk - s.view(medusa).mana >= 40);

    // L20 scaling uses much less mana per 100 damage.
    s.hero(medusa).level(20).refresh_hero(false, true);
    let mp_l20 = s.view(medusa).mana;
    s.hero(foe).damage_on(medusa, 100, DamageKind::Pure);
    assert!(mp_l20 - s.view(medusa).mana < mp_lost_l1 - 15);

    // At 0 mana, almost full 80 Pure hits HP directly (tiny 1-tick mana regen may soak <= 1).
    s.hero(medusa).set_pools(100, 0);
    let hit = pure_dmg(&mut s, 80);
    assert_eq!(hit, [79]);
}

#[test]
fn medusa_split_shot_toggle_secondary_arrows_scepter_talent_and_break() {
    let (mut s, [medusa, foe]) = arena_facing([
        rad(HeroId::MEDUSA, 20, &[(Ab::SPLIT_SHOT, 4)]).held(),
        dire(HeroId::PUDGE, 350, 25, &[]).passive(),
    ]);

    let c1 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(300, 150));
    let c2 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(300, -150));
    s.hero(medusa)
        .cast(Ab::SPLIT_SHOT)
        .until_effect(medusa, Ef::MEDUSA_SPLIT_SHOT);
    s.wait_for_no_projectiles(medusa, 1.5.s());

    let (c1_hp, c2_hp) = (s.unit_view(c1).hp, s.unit_view(c2).hp);
    s.hero(medusa).attack(foe).until_hit().hold();
    s.advance(0.5.s());
    assert!(s.unit_view(c1).hp < c1_hp && s.unit_view(c2).hp < c2_hp);

    // Scepter enables attack modifiers on split arrows (Desolator corruption).
    s.hero(medusa)
        .scepter()
        .item(ItemId::DESOLATOR)
        .talent(TalentSlot(4));
    let c3 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(250, 100));
    s.hero(medusa).attack(foe).until_hit().hold();
    s.wait_effect(c3, Ef::DESOLATOR_CORRUPTION);

    // Break disables secondary Split Shot arrows.
    let c4 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(250, -100));
    s.break_passives(medusa, 4.s());
    s.hero(medusa).hold();
    s.measure(medusa, |s| {
        s.hero(medusa).attack(foe).until_hit().hold();
        s.advance(0.6.s());
    })
    .damaged_unit(c4.id())
    .assert_none();
}

#[test]
fn medusa_mystic_snake_bounces_mana_return_bkb_shard_and_talents() {
    let (mut s, [medusa, foe]) = dusa_p(20, &[(Ab::MYSTIC_SNAKE, 4)], 350);
    let creep = s.spawn_demo_melee_creep(
        medusa,
        Team::Dire,
        s.view(foe).pos + Vec2::from_ints(150, 0),
    );
    s.hero(medusa).set_pools(100, 30);
    let (foe_mp, mark) = (s.view(foe).mana, s.checkpoint());

    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    let mp_after_cast = s.view(medusa).mana;
    s.advance(2.3.s());

    assert_eq!(ab_amounts(&s, medusa, mark, foe, Ab::MYSTIC_SNAKE), [176]);
    assert_eq!(ab_amounts(&s, medusa, mark, creep, Ab::MYSTIC_SNAKE), [300]);
    assert!(s.view(foe).mana >= foe_mp);
    assert!(s.view(medusa).mana > mp_after_cast);

    // 7.42a: regular Mystic Snake does NOT petrify even with Shard.
    s.hero(medusa)
        .shard()
        .talent(TalentSlot(2))
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_hit();
    s.expect_no_effect(foe, Ef::STONE_GAZE_STONE);

    // 7.42 BKB: if enemy pops BKB while Snake is mid-flight, Magical damage hits (71), no petrify/drain.
    s.hero(medusa).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(false, true)
        .item("item_black_king_bar");
    let bkb_mark = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    s.activate_bkb(foe);
    let bkb_mp = s.view(foe).mana;
    wait_ab_hit(&mut s, medusa, bkb_mark, foe, Ab::MYSTIC_SNAKE, 1.5.s());
    assert_eq!(
        ab_amounts(&s, medusa, bkb_mark, foe, Ab::MYSTIC_SNAKE),
        [71]
    );
    s.expect_no_effect(foe, Ef::STONE_GAZE_STONE);
    assert!(s.view(foe).mana >= bkb_mp - 2);
}

#[test]
fn medusa_gorgon_grasp_rings_root_dot_bkb_and_talents() {
    let (mut s, [medusa, foe]) = dusa_p(18, &[(Ab::GORGON_GRASP, 4)], 350);
    let fpos = s.view(foe).pos;
    let hits = s
        .measure(medusa, |s| {
            s.hero(medusa)
                .cast_on(Ab::GORGON_GRASP, fpos)
                .until_effect(foe, Ef::GORGON_GRASP_ROOT);
        })
        .damaged(foe)
        .by_ability(Ab::GORGON_GRASP)
        .amounts();
    assert_eq!(hits[0], 176);
    s.expect_status(foe, Sf::ROOTED);
    let facing_rooted = s.view(foe).facing;
    s.hero(foe).move_direction(arena_east(1000));
    s.advance(0.3.s());
    assert_eq!(s.view(foe).facing, facing_rooted);
    s.hero(foe).hold();

    // 7.42 BKB: real BKB reduces Magical burst to 71 and suppresses root while active.
    s.wait_effect_end(foe, Ef::GORGON_GRASP_ROOT);
    s.hero(medusa).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(false, true)
        .item("item_black_king_bar");
    s.activate_bkb(foe);
    let bkb_pos = s.view(foe).pos;
    let bkb_hits = s
        .measure(medusa, |s| {
            s.hero(medusa)
                .cast_on(Ab::GORGON_GRASP, bkb_pos)
                .until_effect(foe, Ef::GORGON_GRASP_ROOT);
        })
        .damaged(foe)
        .by_ability(Ab::GORGON_GRASP)
        .amounts();
    assert_eq!(bkb_hits[0], 71);
    s.expect_no_status(foe, Sf::ROOTED);

    // Shorter Debuff Immunity expires mid-duration -> dormant root activates immediately.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.wait_effect_end(foe, Ef::GORGON_GRASP_ROOT);
    s.hero(medusa).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true).spell_immune(1.6.s());
    let bkb_pos = s.view(foe).pos;
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, bkb_pos)
        .until_effect(foe, Ef::GORGON_GRASP_ROOT);
    s.expect_no_status(foe, Sf::ROOTED);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.expect_status(foe, Sf::ROOTED);

    // Verify Gorgon's Grasp DoT pulses without truncation on 0%-MR creep (L4 = 48 DPS -> 10 per 0.2s beat).
    let creep = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(0, 400));
    let cpos = s.unit_view(creep).pos;
    let c_hits = s
        .measure(medusa, |s| {
            s.hero(medusa)
                .refresh_hero(true, true)
                .cast_on(Ab::GORGON_GRASP, cpos)
                .until_effect(creep, Ef::GORGON_GRASP_ROOT);
            s.advance(1.s());
        })
        .damaged_unit(creep.id())
        .by_ability(Ab::GORGON_GRASP)
        .amounts();
    assert!(c_hits[0] == 240 && c_hits.len() >= 5 && c_hits[1..].iter().all(|&d| d == 10));
}

#[test]
fn medusa_cold_blooded_shard_counter_snake_and_break() {
    let (mut s, [medusa, _, lion]) = TestServer::arena([
        rad(HeroId::MEDUSA, 12, &[(Ab::MYSTIC_SNAKE, 4)]).shard(),
        Seat::dire(HeroId::PUDGE).east(600),
        dire(HeroId::LION, 350, 6, &[(Ab::HEX, 1)]),
    ])
    .passive()
    .build();
    assert_eq!(s.view(medusa).ability_level(Ab::COLD_BLOODED), Some(1));

    let mark = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    wait_ab_hit(&mut s, medusa, mark, lion, Ab::MYSTIC_SNAKE, 1.5.s());
    assert_eq!(ab_amounts(&s, medusa, mark, lion, Ab::MYSTIC_SNAKE), [170]);
    s.expect_cooldown(medusa, Ab::COLD_BLOODED);
}

#[test]
fn medusa_stone_gaze_facing_petrify_bkb_phys_amp_and_teardown() {
    let (mut s, [medusa, foe]) = dusa_p(18, &[(Ab::STONE_GAZE, 3)], 350);
    s.hero(medusa).talent(TalentSlot(0));
    s.hero(foe).spell_immune(10.s());

    let ms_before = s.view(medusa).move_speed;
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(medusa).move_speed,
        ms_before.mul_ratio(3, 2),
        "+50% MS"
    );
    s.wait_effect(foe, Ef::STONE_GAZE_FACING);
    s.wait_effect(foe, Ef::STONE_GAZE_STONE);
    s.expect_status(foe, Sf::STUNNED);

    let hit_phys = |s: &mut TestServer| {
        s.measure(medusa, |s| {
            s.hero(medusa).damage_on(foe, 100, DamageKind::Physical);
        })
        .damaged(foe)
        .total()
    };
    let phys_stoned = hit_phys(&mut s);
    s.wait_effect_end(foe, Ef::STONE_GAZE_STONE);
    assert!(phys_stoned > hit_phys(&mut s) + 25);

    s.hero(medusa).reset_hero();
    s.expect_no_effect(medusa, Ef::STONE_GAZE);
}

#[test]
fn medusa_stone_gaze_petrified_illusion_is_buried_cleanly() {
    let (mut s, [medusa, foe]) = dusa_p(18, &[(Ab::STONE_GAZE, 3)], 350);
    let ills = s.spawn_manta_illusions(foe);
    for &ill in &ills {
        s.unit(ill).face_toward(medusa).hold();
    }
    s.hero(medusa).cast(Ab::STONE_GAZE).until_cast();
    for ill in ills {
        s.wait_gone(ill);
    }
}

#[test]
fn stone_gaze_facing_applies_both_slows_before_the_global_stats_pass() {
    let (mut s, [medusa, foe]) = dusa_p(18, &[(Ab::STONE_GAZE, 3)], 300);
    let (base_ms, base_as) = (s.view(foe).move_speed, s.view(foe).attack_speed);
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(foe, Ef::STONE_GAZE_FACING);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(foe).move_speed,
        base_ms.mul_ratio(65, 100),
        "-35% MS"
    );
    assert_eq!(s.view(foe).attack_speed, base_as - 35);
}

#[test]
fn a_lotus_orb_sends_a_mystic_snake_back_while_the_original_bounces_on() {
    let (mut s, [medusa, foe]) = dusa_p(20, &[(Ab::MYSTIC_SNAKE, 4)], 350);
    let creep = s.spawn_demo_melee_creep(
        medusa,
        Team::Dire,
        s.view(foe).pos + Vec2::from_ints(150, 0),
    );
    s.activate_lotus(foe);

    let evs = s.measure(medusa, |s| {
        s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
        s.advance(3.s());
    });
    evs.damaged(foe).by_ability(Ab::MYSTIC_SNAKE).assert_any();
    evs.damaged(creep).by_ability(Ab::MYSTIC_SNAKE).assert_any();
    evs.damaged(medusa)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_any();
}

#[test]
fn medusa_stone_gaze_slows_facing_enemy_turn_rate() {
    let ang_diff = |a: u16, b: u16| a.wrapping_sub(b).min(b.wrapping_sub(a));
    let (mut s, [medusa, sven]) = TestServer::arena([
        rad(HeroId::MEDUSA, 6, &[(Ab::STONE_GAZE, 1)]),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let sp = s.view(sven).pos;
    let measure_turn = |s: &mut TestServer| {
        let f0 = s.view(sven).facing.brads;
        s.hero(sven).move_to(sp + Vec2::from_ints(600, 0));
        s.advance(33.ms());
        ang_diff(s.view(sven).facing.brads, f0)
    };
    s.hero(sven).face_toward(ARENA_WEST);
    s.advance(100.ms());
    let base_turn = measure_turn(&mut s);

    s.hero(sven).at(sp).face_toward(ARENA_WEST);
    s.advance(100.ms());
    s.hero(medusa).refresh().cast(Ab::STONE_GAZE);
    s.wait_until(1.5.s(), "Sven slowed by Stone Gaze", |s| {
        s.view(sven).move_speed < Fixed::from_int(230)
    });
    assert!(measure_turn(&mut s) < base_turn);
}

#[test]
fn medusa_cold_blooded_ignores_unit_target_wrath_beyond_2000u() {
    let counter_cd = |dist: i32| {
        let (mut s, [np, medusa]) = TestServer::arena([
            Seat::rad(HeroId::FURION)
                .east(dist)
                .learn(Ab::WRATH_OF_NATURE, 1),
            Seat::dire(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .learn(Ab::MYSTIC_SNAKE, 1)
                .shard(),
        ])
        .build();
        assert_eq!(
            s.view(medusa).ability_cooldown_remaining(Ab::COLD_BLOODED),
            0.ms()
        );
        s.hero(np)
            .cast_on(Ab::WRATH_OF_NATURE, medusa)
            .until_hit_on(medusa);
        s.view(medusa).ability_cooldown_remaining(Ab::COLD_BLOODED)
    };
    assert!(counter_cd(550) > 0.ms() && counter_cd(2800) == 0.ms());
}

#[test]
fn medusa_gorgons_grasp_hits_an_enemy_only_once_across_volley_overlap() {
    let (mut s, [dusa, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let target = s.view(axe).pos;
    let bursts: Vec<i32> = s
        .measure(dusa, |s| {
            s.hero(dusa).cast_on(Ab::GORGON_GRASP, target).until_cast();
            s.advance(1.7.s());
        })
        .damaged(axe)
        .by_ability(Ab::GORGON_GRASP)
        .amounts()
        .into_iter()
        .filter(|&a| a >= 35)
        .collect();
    assert_eq!(bursts.len(), 1);
}

#[test]
fn medusa_split_shot_reduces_primary_target_attack_damage() {
    let (mut s, [medusa, lion]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).learn(Ab::SPLIT_SHOT, 1),
        Seat::dire(HeroId::LION).east(300),
    ])
    .build();
    let (lo, hi) = (
        s.view(medusa).attack_damage_min,
        s.view(medusa).attack_damage_max,
    );
    let off_dmg = hit_dmg(&mut s, lion, medusa, lion);
    s.advance(0.7.s());
    s.hero(medusa)
        .cast(Ab::SPLIT_SHOT)
        .until_effect(medusa, Ef::MEDUSA_SPLIT_SHOT);
    let on_dmg = hit_dmg(&mut s, lion, medusa, lion);
    // Roll independently, then halve the primary shot before Lion's armor.
    let roll = |raw, percent| {
        dotaoss_core::Damage::whole(raw)
            .percent(percent)
            .mitigate(dotaoss_proto::DamageKind::Physical, s.view(lion).armor, 0)
            .ceil()
    };
    for (amount, pct) in [(off_dmg, 100), (on_dmg, 50)] {
        assert!(
            (roll(lo, pct)..=roll(hi, pct)).contains(&amount),
            "{amount} for {pct}%"
        );
    }
    assert!(on_dmg * 100 <= off_dmg * 56);
}

#[test]
fn medusa_illusions_created_with_split_shot_active_inherit_split_shot() {
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).learn(Ab::SPLIT_SHOT, 1),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .build();
    s.hero(medusa)
        .cast(Ab::SPLIT_SHOT)
        .until_effect(medusa, Ef::MEDUSA_SPLIT_SHOT);
    let ills = s.spawn_manta_illusions(medusa);
    assert_eq!(ills.len(), 2);
    assert!(
        ills.iter()
            .all(|&u| s.unit_view(u).has_effect(Ef::MEDUSA_SPLIT_SHOT))
    );
}

#[test]
fn medusa_mystic_snake_projectile_speed_increases_per_jump() {
    let (mut s, [medusa, axe, lion, zeus]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).learn(Ab::MYSTIC_SNAKE, 4),
        Seat::dire(HeroId::AXE).east(400),
        Seat::dire(HeroId::LION).east(800),
        Seat::dire(HeroId::ZEUS).east(1200),
    ])
    .build();
    for seat in [axe, lion, zeus] {
        s.hero(seat).stun(seat, 6.s());
    }
    let mark = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, axe);
    wait_ab_hit(&mut s, zeus, mark, zeus, Ab::MYSTIC_SNAKE, 6.s());
    let hit_time = |seat| {
        s.events_for(seat)
            .since(mark)
            .damaged(seat)
            .by_ability(Ab::MYSTIC_SNAKE)
            .first_time()
            .unwrap()
    };
    let (t0, t1, t2) = (hit_time(axe), hit_time(lion), hit_time(zeus));
    let (leg1, leg2) = (t1.saturating_sub(t0), t2.saturating_sub(t1));
    assert!(
        leg2 < leg1
            && (590.ms()..=750.ms()).contains(&leg1)
            && (490.ms()..=650.ms()).contains(&leg2)
    );
}

#[test]
fn medusa_gorgons_grasp_volleys_advance_forward_by_volley_spread() {
    let (mut s, [medusa, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).learn(Ab::GORGON_GRASP, 1),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .build();
    s.hero(axe).stun(axe, 4.s());
    let (mark, t_start) = (s.checkpoint(), s.game_time());
    s.hero(medusa).cast_on(Ab::GORGON_GRASP, arena_east(400));
    wait_ab_hit(&mut s, axe, mark, axe, Ab::GORGON_GRASP, 3.s());
    let hit_time = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(Ab::GORGON_GRASP)
        .first_time()
        .unwrap();
    assert!(hit_time.saturating_sub(t_start) >= 1150.ms());
    s.expect_effect(axe, Ef::GORGON_GRASP_ROOT);
}

/// The first volley lands behind the aim point. The second lands on it.
#[test]
fn dotaoss_bug_gorgons_grasp_waits_for_its_first_volley_to_land() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    // With 170% spread and radii 150, 200, 250 the centers are
    // 120 - 150 × 1.7, 120, and 120 + 200 × 1.7.
    let (mut s, [medusa, axe, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .learn(Ab::GORGON_GRASP, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(120).passive(),
        Seat::dire(HeroId::SVEN).east(-135).passive(),
        Seat::dire(HeroId::PUDGE).east(460).passive(),
    ])
    .build();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(120))
        .until_cast();
    // delay = 0.8 s, then volley_interval = 0.25 s between impacts.
    s.advance(900.ms());
    s.observe(sven).rooted.assert_true();
    s.observe(axe).rooted.assert_false();
    s.advance(150.ms());
    s.observe(axe).rooted.assert_true();
    s.observe(pudge).rooted.assert_false();
    s.advance(250.ms());
    s.observe(pudge).rooted.assert_true();
}
