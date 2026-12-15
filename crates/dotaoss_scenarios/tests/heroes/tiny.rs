//! Protocol-only causal E2E tests for Tiny (`npc_dota_hero_tiny`, Dota 7.42a).

use dotaoss_core::exact_attack_speed;
use dotaoss_proto::{Attribute, ModifierSpec, Target};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::TINY)
}

#[test]
fn tiny_l1_stats_and_innate_insurmountable_match_742_vpk_and_replay() {
    let (mut s, [hero, _foe]) = duel(me(), pudge_at(400));
    let st = s.view(hero);
    assert_eq!(st.primary, Some(Attribute::Strength));
    assert_eq!(st.attributes.strength, Fixed::from_int(30));
    assert_eq!(st.attributes.agility, Fixed::ZERO);
    assert_eq!(st.attributes.intelligence, Fixed::from_int(19));
    assert_eq!((st.max_hp, st.max_mana), (800, 303));
    assert_eq!((st.attack_damage_min, st.attack_damage_max), (61, 67));
    assert_eq!(st.move_speed, Fixed::from_int(275));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.ability_level(Ab::TINY_INSURMOUNTABLE), Some(1));
    // 30 STR -> 3% status resist.
    assert_eq!(
        st.status_resist,
        Fixed::from_ratio(3, 100),
        "Insurmountable 3% status resist"
    );

    // Break suppresses Insurmountable status resistance.
    s.break_passives(hero, 2.s());
    assert_eq!(s.view(hero).status_resist, Fixed::ZERO);
}

#[test]
fn tiny_insurmountable_reduces_percentage_movement_slows_until_broken() {
    let (mut s, [hero, foe]) = duel(
        me(),
        dire(Hero::TIDEHUNTER, 400).level(7).learn(Ab::GUSH, 4),
    );
    // Gush L4 applies 40% slow; Insurmountable (4.5% slow resist) -> 275 * 0.618 = 169.95.
    s.hero(foe)
        .cast_on(Ab::GUSH, hero)
        .until_effect(hero, Ef::TIDEHUNTER_GUSH);
    assert_eq!(
        s.view(hero).move_speed,
        Fixed::from_ratio(275 * 618, 1000),
        "Insurmountable reduces 40% slow by 4.5%"
    );

    // Under Break, full 40% slow applies (275 * 0.6 = 165).
    s.break_passives(hero, 2.s());
    s.hero(foe)
        .refresh()
        .cast_on(Ab::GUSH, hero)
        .until_effect(hero, Ef::TIDEHUNTER_GUSH);
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(165));
}

#[test]
fn tiny_tree_throw_follows_tree_grab_and_spends_no_skill_points() {
    let (mut s, [hero, _foe]) = duel(me().level(7), pudge_at(400));
    for level in 0..4u8 {
        assert_eq!(s.view(hero).ability_level(Ab::TINY_TREE_GRAB), Some(level));
        s.hero(hero).learn_ability_order(Ab::TINY_TREE_GRAB);
    }
    assert_eq!(s.view(hero).ability_level(Ab::TINY_TREE_GRAB), Some(4));

    // Grabbing a tree swaps the slot to Tree Throw at rank 4 without spending extra points.
    let spot = arena_east(120);
    s.plant_tree(hero, spot);
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, spot)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    assert_eq!(s.view(hero).ability_level(Ab::TINY_TOSS_TREE), Some(4));
}

#[test]
fn tiny_tree_grab_damages_enemy_buildings_and_consumes_charges() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([me().level(7).learn(Ab::TINY_TREE_GRAB, 4), pudge_at(3000)])
            .immortal_structures(false)
            .build();
    let (tower_id, tower_pos) = s
        .view_of(hero)
        .units()
        .find(|u| {
            u.kind == UnitKind::Tower
                && u.team == Team::Dire
                && (u.statuses.bits & Sf::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("Dire tier-1 tower");
    let tower = s.unit_handle(hero, tower_id);
    let stand = east(tower_pos, -180);
    s.hero(hero).at(stand);

    // Ordinary hit on tower.
    let hp0 = s.unit_view(tower).hp;
    s.hero(hero).attack(tower).until_hit().stop();
    let ordinary = hp0 - s.unit_view(tower).hp;
    assert!(ordinary > 0);

    // Plant tree, grab it, hit tower -> deals >= 1.5x ordinary damage and drops charges 8 -> 7.
    let tree_spot = east(stand, -120);
    s.plant_tree(hero, tree_spot);
    s.hero(hero)
        .at(stand)
        .cast_on(Ab::TINY_TREE_GRAB, tree_spot)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    let hp1 = s.unit_view(tower).hp;
    s.hero(hero).attack(tower).until_hit().stop();
    let with_tree = hp1 - s.unit_view(tower).hp;
    assert!(
        with_tree >= ordinary * 3 / 2,
        "{with_tree} vs 1.5 * {ordinary}"
    );
    assert_eq!(s.view(hero).effect_stacks(Ef::TINY_TREE_GRAB), Some(7));
}

#[test]
fn tiny_avalanche_deals_multi_wave_damage_stuns_and_respects_742_bkb() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::TINY_AVALANCHE, 4), pudge_at(300));
    let foe_pos = s.view(foe).pos;
    let normal_hits = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::TINY_AVALANCHE, foe_pos)
                .until_cast();
            s.advance(2.s());
        })
        .damaged(foe)
        .by(Ab::TINY_AVALANCHE)
        .amounts();
    assert_eq!(normal_hits, [53; 5]);

    // 7.42 BKB: Magical damage reduced by +60% MR (22 * 5), debuff attaches dormant.
    s.hero(hero).refresh();
    s.hero(foe).refresh();
    s.activate_bkb(foe);
    let bkb_hits = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::TINY_AVALANCHE, foe_pos)
                .until_effect(foe, Ef::TINY_AVALANCHE_STUN);
            assert!(!s.view(foe).is_stunned());
            s.advance(2.s());
        })
        .damaged(foe)
        .by(Ab::TINY_AVALANCHE)
        .amounts();
    assert_eq!(bkb_hits, [22; 5]);
}

#[test]
fn tiny_avalanche_deals_the_same_pulse_damage_to_tossed_and_grounded_enemies() {
    let (mut s, [hero, foe]) = duel(
        me().level(2)
            .skills(&[(Ab::TINY_AVALANCHE, 1), (Ab::TINY_TOSS, 1)]),
        pudge_at(100),
    );
    let grounded = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, grounded)
        .until_effect(foe, Ef::TINY_TOSS);
    s.expect_no_effect(grounded, Ef::TINY_TOSS);

    // L1 Avalanche 18 raw * 0.73 = 14 (no Toss multiplier in 7.42).
    let hits = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::TINY_AVALANCHE, ARENA_WEST)
                .until_cast();
            s.advance(250.ms());
        })
        .damaged(foe)
        .by(Ab::TINY_AVALANCHE)
        .amounts();
    assert_eq!(hits, [14]);
}

#[test]
fn tiny_toss_grabs_nearest_unit_and_l20l_allows_ground_target() {
    let (mut s, [hero, foe]) = duel(
        me().level(20).skills(&[
            (Ab::TINY_AVALANCHE, 4),
            (Ab::TINY_TOSS, 4),
            (Ab::TINY_GROW, 3),
        ]),
        pudge_at(150).level(18),
    );
    let target_creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(400));

    // Without L20L talent, ground-targeted Toss is refused.
    assert!(
        !s.hero(hero)
            .try_cast_on(Ab::TINY_TOSS, Target::Pos(arena_east(400)))
            .is_accepted()
    );

    // Unit-targeted Toss grabs nearby foe and throws to target_creep; Avalanche + Toss + Grow >= 500.
    let (hp0, dest) = (s.view(foe).hp, s.unit_view(target_creep).pos);
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, target_creep)
        .until_effect(foe, Ef::TINY_TOSS)
        .cast_on(Ab::TINY_AVALANCHE, dest)
        .until_cast();
    s.wait_for_effect_end(foe, Ef::TINY_TOSS, 2.s());
    s.advance(1.s());
    assert!(hp0 - s.view(foe).hp >= 500);

    // L20L talent enables ground-targeted Toss.
    s.hero(hero).talent(TalentSlot(4)).refresh();
    let grab_creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(80));
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, arena_east(500))
        .until_effect(grab_creep, Ef::TINY_TOSS);
}

#[test]
fn tiny_toss_skips_an_immune_enemy_and_grabs_an_immune_ally() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().learn(Ab::TINY_TOSS, 1),
        pudge_at(100),
        Seat::rad(Hero::PUDGE).east(175),
    ]);
    let target = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(400));
    s.activate_bkb(foe);
    s.activate_bkb(ally);

    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, target)
        .until_effect(ally, Ef::TINY_TOSS);
    s.expect_no_effect(foe, Ef::TINY_TOSS);
    s.hero(hero).reset_hero();
    s.expect_no_effect(ally, Ef::TINY_TOSS);
}

#[test]
fn tiny_tree_grab_tree_throw_shard_and_scepter_tree_volley_work() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .skills(&[
                (Ab::TINY_AVALANCHE, 1),
                (Ab::TINY_TOSS, 1),
                (Ab::TINY_TREE_GRAB, 4),
                (Ab::TINY_GROW, 3),
            ])
            .shard()
            .scepter(),
        pudge_at(200),
    );
    let tree_spot = arena_offset(0, 120);
    s.plant_tree(hero, tree_spot);
    let dmg0 = s.view(hero).attack_damage_min;

    s.hero(hero)
        .cast_on(Ab::TINY_TREE_GRAB, tree_spot)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(300));
    assert_eq!(s.view(hero).attack_damage_min, dmg0 + 40);

    // Tree Throw consumes Tree Grab, damages enemy, and applies Shard slow.
    let (foe_pos, foe_hp) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS_TREE, foe_pos)
        .until_effect(foe, Ef::TINY_GROW_LAND_SLOW);
    s.expect_no_effect(hero, Ef::TINY_TREE_GRAB);
    assert!(s.view(foe).hp < foe_hp);

    // Scepter Tree Volley throws nearby planted trees toward foe and applies Shard slow.
    s.wait_for_effect_end(foe, Ef::TINY_GROW_LAND_SLOW, 4.s());
    let base = s.view(hero).pos;
    for (dx, dy) in [(0, 140), (150, 100)] {
        s.plant_tree(hero, base + Vec2::from_ints(dx, dy));
    }
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(Ab::TINY_TREE_CHANNEL, foe_pos)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_before);
    s.expect_effect(foe, Ef::TINY_GROW_LAND_SLOW);
    s.hero(hero).reset_hero();
}

#[test]
fn tiny_grow_scales_total_attack_speed_with_fractional_precision() {
    let (mut s, [hero, _foe]) = duel(me().level(19).items(["item_moon_shard"; 2]), pudge_at(1200));
    // Tiny has 85 base AS + 0 natural AGI + 280 from 2 Moon Shards = 365.
    let before = 85 + 2 * 140;
    assert_eq!(s.view(hero).attack_speed, before);
    assert_eq!(
        exact_attack_speed(s.view(hero).as_view()),
        Fixed::from_int(before)
    );

    s.hero(hero).learn(Ab::TINY_GROW, 3);
    assert_eq!(s.view(hero).ability_level(Ab::TINY_GROW), Some(3));
    assert_eq!(
        exact_attack_speed(s.view(hero).as_view()),
        Fixed::from_int(before).mul_ratio(65, 100)
    );
    assert_eq!(s.view(hero).attack_speed, before * 65 / 100);
}

#[test]
fn tiny_grow_stats_and_break_interaction() {
    let (mut s, [hero, _foe]) = duel(me().level(18), pudge_at(400));
    let (base_armor, base_ms) = (s.view(hero).armor, s.view(hero).move_speed);

    s.hero(hero).learn(Ab::TINY_GROW, 3);
    assert_eq!(s.view(hero).armor, base_armor + Fixed::from_int(15));
    assert_eq!(s.view(hero).move_speed, base_ms + Fixed::from_int(30));

    // Grow has no IsBreakable flag in Dota 7.42a KV and persists under Break.
    s.break_passives(hero, 2.s());
    assert_eq!(s.view(hero).armor, base_armor + Fixed::from_int(15));
}

#[test]
fn avalanche_resists_status_once() {
    let (mut s, [hero, foe]) = duel(me().learn(Ab::TINY_AVALANCHE, 1), pudge_at(350));
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, foe_pos)
        .until_effect(foe, Ef::TINY_AVALANCHE_STUN);
    let base_dur = s
        .view(foe)
        .effect_duration(Ef::TINY_AVALANCHE_STUN)
        .unwrap();

    // With 50% Status Resistance, Avalanche stun pulse duration is unchanged.
    s.wait_for_effect_end(foe, Ef::TINY_AVALANCHE_STUN, 3.s());
    s.hero(hero).refresh();
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let foe_pos2 = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, foe_pos2)
        .until_effect(foe, Ef::TINY_AVALANCHE_STUN);
    assert_eq!(
        s.view(foe)
            .effect_duration(Ef::TINY_AVALANCHE_STUN)
            .unwrap(),
        base_dur
    );
}

#[test]
fn talented_tiny_orders_toss_at_a_ground_point() {
    let (mut s, [hero, foe]) = duel(
        me().level(20).learn(Ab::TINY_TOSS, 4).talent(TalentSlot(4)),
        pudge_at(140),
    );
    let point = arena_east(480);
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, point)
        .until_effect(foe, Ef::TINY_TOSS);
    let t0 = s.game_time();
    s.wait_for_effect_end(foe, Ef::TINY_TOSS, 2.s());
    let air = s.game_time() - t0;
    assert!(air >= 1.s() && air <= 1.25.s(), "Toss airtime {air:?}");
    assert!(s.view(foe).pos.within(point, Fixed::from_int(32)));
}

#[test]
fn tiny_tree_throw_applies_witch_blade_poison_beyond_melee_range() {
    let (mut s, [tiny, axe, hood]) = arena_of([
        me().learn(Ab::TINY_TREE_GRAB, 1).item(Item::WITCH_BLADE),
        axe_at(1200).passive(),
        Seat::rad(Hero::HOODWINK)
            .east(120)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1)
            .passive(),
    ]);
    let tree = arena_offset(10, 150);
    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, tree)
        .until_cast();
    s.wait_until(1.2.s(), "Acorn tree planted", |s| {
        s.view_of(tiny).planted_trees.contains(&tree)
    });
    s.hero(tiny)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(tiny, Ef::TINY_TREE_GRAB);
    s.hero(axe).at(arena_east(550)).stop();
    let hp0 = s.view(axe).hp;
    s.hero(tiny)
        .cast_on(Ab::TINY_TOSS_TREE, axe)
        .until_damage_on(axe);
    assert!(s.view(axe).hp < hp0);
    s.expect_effect(axe, Ef::WITCH_BLADE_SLOW);
}

#[test]
fn tiny_avalanche_stun_ignores_status_resistance() {
    let (mut s, [tiny, axe]) = duel(me().learn(Ab::TINY_AVALANCHE, 1), axe_at(250));
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    let pos = s.view(axe).pos;
    s.hero(tiny).cast_on(Ab::TINY_AVALANCHE, pos);
    s.wait_status(axe, Sf::STUNNED);
    s.assert_stays(1.s(), "zero unstunned gaps during Avalanche", |s| {
        s.view(axe).has_status(Sf::STUNNED)
    });
}

#[test]
fn tiny_shard_toss_bonus_damage_excludes_tossed_unit() {
    let (mut s, [tiny, axe, sven]) = arena_of([
        me().level(7)
            .skills(&[(Ab::TINY_TOSS, 1), (Ab::TINY_GROW, 1)])
            .shard(),
        axe_at(100),
        sven_at(500),
    ]);
    let log = s.measure(tiny, |s| {
        s.hero(tiny)
            .cast_on(Ab::TINY_TOSS, sven)
            .until_damage_on(sven);
    });
    let tossed = log.damaged(axe).by(Ab::TINY_TOSS).amounts()[0];
    let landed = log.damaged(sven).by(Ab::TINY_TOSS).amounts()[0];
    assert!(
        tossed < landed && (tossed * 118 / 100..=(tossed * 122 + 99) / 100).contains(&landed),
        "tossed={tossed}, landed={landed}"
    );
}

#[test]
fn tiny_tree_grab_cooldown_starts_when_tree_is_thrown() {
    let (mut s, [tiny, _axe]) = duel(me().learn(Ab::TINY_TREE_GRAB, 1), axe_at(3000));
    let spot = arena_east(100);
    s.plant_tree(tiny, spot);
    s.hero(tiny)
        .cast_on(Ab::TINY_TREE_GRAB, spot)
        .until_effect(tiny, Ef::TINY_TREE_GRAB);
    s.advance(16.s());
    s.expect_effect(tiny, Ef::TINY_TREE_GRAB);
    assert_eq!(
        s.view(tiny).ability_cooldown_remaining(Ab::TINY_TREE_GRAB),
        0.s()
    );

    s.hero(tiny).cast_on(Ab::TINY_TOSS_TREE, arena_east(400));
    s.wait_effect_end(tiny, Ef::TINY_TREE_GRAB);
    assert!(s.view(tiny).ability_cooldown_remaining(Ab::TINY_TREE_GRAB) >= 15.5.s());
}

#[test]
#[allow(clippy::float_arithmetic)]
fn tiny_insurmountable_slow_resistance_reduces_enemy_attack_speed_slows() {
    let (mut s, [tiny, phoenix]) = duel(
        me().level(30)
            .item("item_sange_and_yasha")
            .items(["item_hyperstone"; 2]),
        dire(Hero::PHOENIX, 400).learn(Ab::FIRE_SPIRITS, 4),
    );
    let str_val = f64::from(s.view(tiny).attributes.strength.raw) / f64::from(Fixed::ONE.raw);
    let insurm_sr = (str_val * 0.0015).clamp(0.0, 1.0);
    let total_sr = 1.0 - (1.0 - insurm_sr) * (1.0 - 0.30);
    let expected_lost = (140.0 * (1.0 - total_sr)).ceil() as i32;
    let as0 = s.view(tiny).attack_speed;

    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    s.wait_until(0.5.s(), "Launch Fire Spirit ready", |s| {
        s.view(phoenix)
            .try_ability(Ab::LAUNCH_FIRE_SPIRIT)
            .is_some()
    });
    let pos = s.view(tiny).pos;
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, pos)
        .until_effect(tiny, Ef::FIRE_SPIRIT_BURN);
    let as_lost = as0 - s.view(tiny).attack_speed;
    // Flooring the reduced attack speed rounds a loss from an integral speed up.
    assert_eq!(as_lost, expected_lost);
}

#[test]
fn tiny_grow_armor_persists_under_break_oracle() {
    let (mut s, [tiny, viper]) = TestServer::arena([
        Seat::rad(Hero::TINY)
            .level(18)
            .learn(Ab::TINY_GROW, 3)
            .no_auto_attack(),
        Seat::dire(Hero::VIPER)
            .east(260)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3)
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.observe(tiny).armor.assert_eq(Fixed::from_int(15));
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, tiny);
    s.advance(1.s());
    s.observe(tiny).broken.assert_true();
    s.observe(tiny).armor.assert_eq(Fixed::from_int(15));
}

/// Toss stuns and phases the grabbed unit for its flight.
#[test]
fn dotaoss_bug_tiny_toss_phases_the_airborne_unit() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tiny, foe]) = TestServer::arena([
        Seat::rad(HeroId::TINY).learn(Ab::TINY_TOSS, 1).passive(),
        Seat::dire(HeroId::SVEN).east(120).passive(),
    ])
    .build();
    s.hero(tiny).cast_on(Ab::TINY_TOSS, foe).until_cast();
    s.advance(166.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).phased.assert_true();
}

#[test]
fn tiny_toss_can_land_an_allied_hero_at_a_visible_bounty_rune() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::Fixed;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::RuneKind;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [tiny, axe, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            Seat::rad(HeroId::TINY)
                .at(ARENA)
                .learn(AbilityId::TINY_TOSS, 1),
            Seat::rad(HeroId::AXE).at(offset(0, 90)),
            Seat::dire(HeroId::SVEN).at(east(900)),
        ])
        .build();
    s.spawn_rune(RuneKind::Bounty, ARENA);
    let rune_pos = s.full_view().rune_of_kind(RuneKind::Bounty).unwrap().pos;
    s.hero(tiny).at(rune_pos - Vec2::from_ints(430, 0));
    let tiny_pos = s.view(tiny).pos;
    s.hero(axe).at(tiny_pos + Vec2::from_ints(0, 90));
    let rune = *s.view_of(tiny).rune_of_kind(RuneKind::Bounty).unwrap();

    s.hero(tiny)
        .cast_on(AbilityId::TINY_TOSS, rune.id)
        .until_cast_within(1.5.s());
    s.wait_until(2.5.s(), "Toss lands Axe at bounty rune", |s| {
        s.view(axe).pos.within(rune.pos, Fixed::from_int(100))
    });
    assert!(s.view_of(tiny).runes.iter().any(|r| r.id == rune.id));
}
