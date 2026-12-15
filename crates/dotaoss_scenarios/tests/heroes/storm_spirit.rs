//! Protocol-only causal E2E tests for Storm Spirit (`npc_dota_hero_storm_spirit`, Dota 7.42a).

use dotaoss_core::rules;
use dotaoss_proto::{DraftedKit, SlotId, Target, UnitActionPhase};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::STORM_SPIRIT)
}

#[test]
fn storm_spirit_l1_stats_and_innate_match_742_vpk() {
    let (s, [hero, _foe]) = TestServer::arena_duel_facing(Hero::STORM_SPIRIT, Hero::PUDGE, 500);
    let st = s.view(hero);
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(24));
    assert_eq!(st.max_hp, 620);
    assert_eq!(st.max_mana, 363);
    assert_eq!(st.move_speed, Fixed::from_int(285));
    assert_eq!(st.attack_range, Fixed::from_int(480));
    assert_eq!(st.ability_level(Ab::GALVANIZED), Some(1));
}

#[test]
fn static_remnant_arms_explodes_on_enemy_and_hits_bkb_magical() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::STATIC_REMNANT, 4),
        pudge_at(150).level(10),
    );
    s.activate_bkb(foe);
    let hp0 = s.view(foe).hp;
    s.hero(hero).cast(Ab::STATIC_REMNANT).until_damage_on(foe);
    assert!(
        s.view(foe).hp < hp0,
        "Static Remnant deals Magical damage through BKB"
    );
}

#[test]
fn point_cast_static_remnant_arms_then_walks_until_it_can_trigger() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::STATIC_REMNANT, 4), pudge_at(650));
    let (target, hp0) = (s.view(foe).pos, s.view(foe).hp);
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::STATIC_REMNANT, target)
        .until_cast();
    // During 0.75s arming phase the remnant has not yet detonated.
    s.advance(0.6.s());
    assert_eq!(s.view(foe).hp, hp0);
    s.wait_for_damage_on(hero, foe, 3.s());
    s.expect_damaged_by(hero, mark, foe, Ab::STATIC_REMNANT);
}

#[test]
fn electric_vortex_stuns_pulls_and_scepter_hits_aoe() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::ELECTRIC_VORTEX, 4),
        pudge_at(250).level(10),
    );
    let (hero_pos, foe_start) = (s.view(hero).pos, s.view(foe).pos);
    s.hero(hero)
        .cast_on(Ab::ELECTRIC_VORTEX, foe)
        .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
    s.expect_status(foe, Sf::STUNNED);
    s.advance(1.s());
    assert!(s.view(foe).pos.distance_squared(hero_pos) < foe_start.distance_squared(hero_pos));

    // Scepter: AoE no-target Electric Vortex pulls multiple enemies within 475u.
    s.hero(hero).scepter().refresh();
    s.wait_effect_end(foe, Ef::ELECTRIC_VORTEX_PULL);
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, hero_pos + Vec2::from_ints(0, 300));
    s.hero(hero)
        .cast(Ab::ELECTRIC_VORTEX)
        .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
    s.expect_effect(creep, Ef::ELECTRIC_VORTEX_PULL);
}

#[test]
fn vortex_attaches_under_bkb_and_scepter_ignores_linkens_and_lotus() {
    for scepter in [false, true] {
        let rad = me().level(7).learn(Ab::ELECTRIC_VORTEX, 4);
        let rad = if scepter { rad.scepter() } else { rad };
        let foe_seat = if scepter {
            pudge_at(300).item(Item::LINKENS_SPHERE)
        } else {
            pudge_at(300)
        };
        let (mut s, [hero, foe]) = duel(rad, foe_seat);
        if scepter {
            s.activate_lotus(foe);
        }
        s.hero(foe).spell_immune(0.6.s());
        let start = s.view(foe).pos;

        if scepter {
            s.hero(hero)
                .cast(Ab::ELECTRIC_VORTEX)
                .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
            assert_eq!(s.view(foe).item_cooldown(Item::LINKENS_SPHERE), 0.s());
        } else {
            s.hero(hero)
                .cast_on(Ab::ELECTRIC_VORTEX, foe)
                .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
        }
        s.expect_no_effect(hero, Ef::ELECTRIC_VORTEX_PULL);
        s.advance(150.ms());
        assert_eq!(s.view(foe).pos, start);
        s.expect_no_status(foe, Sf::STUNNED);

        s.wait_status(foe, Sf::STUNNED);
        s.advance(150.ms());
        assert!(s.view(foe).pos.x < start.x);
    }
}

#[test]
fn overload_slow_activates_when_debuff_immunity_ends() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::STATIC_REMNANT, 1), (Ab::OVERLOAD, 4)]),
        pudge_at(450).passive(),
    ]);
    let speed = s.view(foe).move_speed;
    s.hero(foe).spell_immune(1.2.s());

    s.hero(hero)
        .cast(Ab::STATIC_REMNANT)
        .until_cast()
        .attack(foe)
        .until_effect(foe, Ef::OVERLOAD_DEBUFF)
        .stop();
    assert_eq!(s.view(foe).move_speed, speed);

    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));
}

#[test]
fn overload_triggers_on_cast_and_shard_electric_rave_grants_as_and_charges() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::STATIC_REMNANT, 1), (Ab::OVERLOAD, 4)]),
        pudge_at(350).level(10).passive(),
    ]);

    s.hero(hero)
        .cast(Ab::STATIC_REMNANT)
        .until_effect(hero, Ef::OVERLOAD);
    s.measure(hero, |s| {
        s.hero(hero).attack(foe).until_hit().stop();
    })
    .damaged(foe)
    .by(Ab::OVERLOAD)
    .kind(Dk::Magical)
    .positive()
    .assert_any();
    s.expect_no_effect(hero, Ef::OVERLOAD);
    s.expect_effect(foe, Ef::OVERLOAD_DEBUFF);

    // Overload is passive without Shard, castable as Electric Rave (+40 AS) with Shard.
    assert!(s.view(hero).ability(Ab::OVERLOAD).passive);
    s.hero(hero).shard().refresh();
    assert!(!s.view(hero).ability(Ab::OVERLOAD).passive);
    let as0 = s.view(hero).attack_speed;
    s.hero(hero)
        .cast(Ab::OVERLOAD)
        .until_effect(hero, Ef::ELECTRIC_RAVE);
    assert_eq!(s.view(hero).attack_speed, as0 + 40);
}

#[test]
fn ball_lightning_zips_invulnerably_drains_mana_and_damages_enemies() {
    let (mut s, [hero, foe]) = duel(
        me().level(18).learn(Ab::BALL_LIGHTNING, 3).refresh(),
        pudge_at(600).level(15),
    );
    let (mana0, hp0, dest) = (
        s.view(hero).mana,
        s.view(foe).hp,
        s.view(foe).pos + Vec2::from_ints(200, 0),
    );
    s.hero(hero)
        .cast_on(Ab::BALL_LIGHTNING, dest)
        .until_effect(hero, Ef::BALL_LIGHTNING);
    s.expect_status(hero, Sf::INVULNERABLE);
    s.wait_effect_end(hero, Ef::BALL_LIGHTNING);
    assert!(s.view(hero).mana < mana0 && s.view(foe).hp < hp0);
}

#[test]
fn storm_can_attack_mid_zip() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18).learn(Ab::BALL_LIGHTNING, 3).refresh(),
        pudge_at(300).passive(),
    ]);

    s.hero(hero)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1500))
        .until_effect(hero, Ef::BALL_LIGHTNING);
    let mark = s.checkpoint();
    s.hero(hero).attack(foe);
    let swung = s.observe_until(
        "Storm swings mid-zip",
        |s| {
            matches!(
                s.view(hero).action_phase.map(|p| p.phase),
                Some(UnitActionPhase::AttackWindup | UnitActionPhase::AttackBackswing)
            )
        },
        |s| !s.view(hero).has_effect(Ef::BALL_LIGHTNING),
    );
    let launched = s.events_for(hero).since(mark).attack_launched().any();
    assert!(swung || launched, "Storm must be able to swing mid-zip");
}

#[test]
fn ball_lightning_rejects_an_invulnerable_unit_target() {
    let (mut s, [hero, foe]) =
        arena_facing([me().level(6).learn(Ab::BALL_LIGHTNING, 1), pudge_at(500)]);
    s.hero(foe).invulnerable(true);
    let start_pos = s.view(hero).pos;
    let foe_id = s.entity_of(hero, foe).unwrap();
    s.measure(hero, |s| {
        s.hero(hero)
            .try_cast_on(Ab::BALL_LIGHTNING, Target::Unit(foe_id))
            .allow_rejected();
        s.advance(200.ms());
    })
    .casts()
    .ability(Ab::BALL_LIGHTNING)
    .assert_none();
    assert_eq!(s.view(hero).pos, start_pos);
    s.expect_no_effect(hero, Ef::BALL_LIGHTNING);
}

#[test]
fn galvanized_ignores_creep_deaths_and_gains_charges_every_three_levels() {
    let (mut s, [hero, foe]) = duel(me(), pudge_at(300));

    // Killing a lane creep grants 0 Galvanized charges.
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(200));
    s.kill_credited(hero, creep);
    s.wait_gone(creep);
    s.expect_no_effect(hero, Ef::GALVANIZED);

    // Remove the Q16.16 intelligence grant per frame before comparing charges.
    let galv_bonus = |s: &TestServer| {
        let v = s.view(hero);
        let base = v.attributes.intelligence * Fixed::from_ratio(1, 20 * 30);
        v.mana_regen - base.mul_ratio(30, 1)
    };

    let reach_level = |s: &mut TestServer, target_lvl: usize| {
        let cur_xp = s.view_of(hero).player(SlotId(0)).map_or(0, |p| p.xp.max(0));
        let need = rules::XP_THRESHOLDS[target_lvl - 1].saturating_sub(cur_xp);
        if need > 0 {
            s.hero(hero).experience(need as u32);
        }
        assert_eq!(usize::from(s.view(hero).level), target_lvl);
    };

    let b1 = galv_bonus(&s);
    reach_level(&mut s, 3);
    s.expect_effect(hero, Ef::GALVANIZED);
    let b3 = galv_bonus(&s);
    assert_eq!(b1, Fixed::ZERO);
    assert!(b3 > Fixed::ZERO);
    reach_level(&mut s, 5);
    assert_eq!(galv_bonus(&s), b3, "L5 stays at 1 charge");
    reach_level(&mut s, 6);
    let b6 = galv_bonus(&s);
    assert!(b6 > b3);

    // Under Break: L9 milestone still increments to 3, while killing an enemy hero grants 0.
    s.break_passives(hero, 5.s());
    reach_level(&mut s, 9);
    let b9 = galv_bonus(&s);
    assert!(b9 > b6);
    s.kill_credited(hero, foe);
    s.wait_death(foe);
    assert_eq!(galv_bonus(&s), b9, "Kill while broken grants 0 charges");
}

/// Dota 7.42a build 6997 grants only the temporary 0.25 mana/s at each third level.
/// The permanent 0.10 portion is earned on hero kills.
#[test]
fn dotaoss_bug_galvanized_level_milestones_grant_only_temporary_regen() {
    let (mut s, [hero, _]) = duel(me(), pudge_at(1500));
    for level in [3, 6, 9] {
        let needed = rules::XP_THRESHOLDS[level - 1] - s.player(hero).xp;
        s.hero(hero).experience(needed as u32);
        let v = s.view(hero);
        assert_eq!(usize::from(v.level), level);
        let base = v.attributes.intelligence * Fixed::from_ratio(1, 20 * 30);
        let charge = Fixed::from_ratio((level / 3) as i32, 4 * 30);
        assert_eq!(v.mana_regen, (base + charge).mul_ratio(30, 1));
    }
}

#[test]
fn galvanized_keeps_earned_regen_through_break_and_loses_temp_stacks_on_death() {
    let (mut s, [hero, foe]) = TestServer::arena([me().level(10), pudge_at(300)])
        .fixed_respawn(0.5.s())
        .facing_each_other()
        .passive()
        .build();
    let regen_base = s.view(hero).mana_regen;

    for _ in 0..3 {
        s.hero(foe).at(arena_east(300));
        s.kill_credited(hero, foe);
        s.wait_death(foe);
        s.wait_respawn(foe);
    }
    let regen_after_kill = s.view(hero).mana_regen;
    assert!(regen_after_kill > regen_base);

    // Break preserves earned Galvanized mana regen.
    s.hero(foe).at(arena_east(300));
    s.break_passives(hero, 5.s());
    assert_eq!(s.view(hero).mana_regen, regen_after_kill);

    // Death drops temporary Galvanized stacks while keeping permanent regen.
    s.deal_damage(foe, hero, 10_000, Dk::Pure);
    s.wait_death(hero);
    s.wait_respawn(hero);
    s.hero(hero).at(ARENA_WEST);
    s.advance(3.5.s());
    let regen_after_death = s.view(hero).mana_regen;
    assert!(regen_after_death > regen_base && regen_after_death < regen_after_kill);
}

#[test]
fn storm_spirit_talents_and_reset_teardown_work_cleanly() {
    let (mut s, [hero, _foe]) = duel(me().level(25).learn(Ab::STATIC_REMNANT, 4), pudge_at(800));
    s.hero(hero).cast(Ab::STATIC_REMNANT).until_cast();
    let cd_before = s.view(hero).ability_cooldown_remaining(Ab::STATIC_REMNANT);

    s.hero(hero)
        .talent(TalentSlot(4))
        .refresh()
        .cast(Ab::STATIC_REMNANT)
        .until_cast();
    let cd_after = s.view(hero).ability_cooldown_remaining(Ab::STATIC_REMNANT);
    assert!(cd_after < cd_before && cd_after >= 2230.ms() && cd_after <= 2270.ms());

    s.hero(hero).reset_hero();
    s.advance(1.s());
}

#[test]
fn drafted_galvanized_loses_main_heros_temporary_charge_when_clone_dies() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::STATIC_REMNANT, Ab::ELECTRIC_VORTEX, Ab::OVERLOAD],
            Ab::DIVIDED_WE_STAND,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [main, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(0.5.s())
        .ability_draft(kits)
        .facing_each_other()
        .passive()
        .seats([
            me().at(ARENA_WEST).level(12).learn(Ab::DIVIDED_WE_STAND, 1),
            pudge_at(300),
        ])
        .build();
    let clone = s.require_unit(main, |u| {
        !u.is_illusion && u.hero == Some(Hero::STORM_SPIRIT)
    });

    let regen0 = s.view(main).mana_regen;
    for _ in 0..3 {
        s.hero(foe).at(arena_east(300));
        s.kill_credited(main, foe);
        s.wait_death(foe);
        s.wait_respawn(foe);
    }
    let regen_after_kill = s.view(main).mana_regen;
    s.expect_effect(main, Ef::GALVANIZED);
    assert!(regen_after_kill > regen0);

    s.hero(foe).at(arena_east(300));
    s.deal_damage(foe, clone, 10_000, Dk::Pure);
    s.wait_death(main);
    s.wait_respawn(main);
    s.hero(main).at(ARENA_WEST);
    s.advance(3.5.s());
    assert!(s.view(main).mana_regen > regen0 && s.view(main).mana_regen < regen_after_kill);
}

#[test]
fn storm_spirit_galvanized_gains_l3_charge_while_broken() {
    let measure_galv = |broken: bool| {
        let (mut s, [storm, axe]) = arena_of([me(), axe_at(110).item("item_silver_edge")]);
        if broken {
            s.hero(axe).use_item("item_silver_edge").until_cast();
            s.wait_status(axe, Sf::INVISIBLE);
            s.hero(axe).attack(storm);
            s.wait_status(storm, Sf::BROKEN);
        }
        s.hero(storm).level(3);
        assert_eq!(s.view(storm).level, 3);
        assert_eq!(s.view(storm).has_status(Sf::BROKEN), broken);
        s.view(storm).mana_regen
    };
    assert_eq!(
        measure_galv(true),
        measure_galv(false),
        "Galvanized L3 regen survives Break"
    );
}

#[test]
fn storm_spirit_galvanized_keeps_earned_mana_regen_when_silver_edge_breaks_him() {
    let (mut s, [storm, _axe]) = TestServer::arena_duel_at(Hero::STORM_SPIRIT, Hero::AXE, 110);
    let baseline = s.view(storm).mana_regen;
    s.hero(storm).level(3);
    let earned = s.view(storm).mana_regen;
    assert!(earned > baseline);
    s.break_passives(storm, 4.s());
    assert_eq!(s.view(storm).mana_regen, earned);
}

#[test]
fn storm_spirit_galvanized_adds_exactly_point_three_five_mana_regen_for_one_kill() {
    let (mut s, [storm, axe]) = arena_of([me().item("item_dagon"), axe_at(250).pools(10, 100)]);
    let (level0, baseline) = (s.view(storm).level, s.view(storm).mana_regen);
    s.hero(storm)
        .use_item_on("item_dagon", axe)
        .until_death_of(axe);
    assert_eq!(s.view(storm).level, level0);
    let delta = s.view(storm).mana_regen - baseline;
    // A kill grants both the 0.10 permanent and 0.25 temporary portions.
    assert_eq!(delta, Fixed::from_ratio(35, 100 * 30).mul_ratio(30, 1));
}

#[test]
fn storm_brewling_dispel_magic_dispels_invulnerable_cyclone_target() {
    let (mut s, [brew, axe]) = arena_of([
        Seat::rad(Hero::BREWMASTER)
            .level(18)
            .learn(Ab::PRIMAL_SPLIT, 3),
        axe_at(250).passive(),
    ]);
    s.hero(axe).root_self(20.s());
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let storm = s.wait_spawn(brew, "Storm Brewling", |u| {
        u.abilities.iter().any(|a| a.id == Ab::STORM_CYCLONE)
    });
    s.unit(storm)
        .cast_on(Ab::STORM_CYCLONE, axe)
        .until_effect(axe, Ef::STORM_CYCLONE);
    let axe_pos = s.view(axe).pos;
    s.unit(storm)
        .cast_on(Ab::DISPEL_MAGIC, axe_pos)
        .until_cast();
    s.wait_effect_end(axe, Ef::STORM_CYCLONE);
}

#[test]
fn static_remnant_and_ball_lightning_grant_unobstructed_vision() {
    let (mut s, [storm, axe]) =
        TestServer::arena([me().level(8).learn(Ab::STATIC_REMNANT, 4), axe_at(460)])
            .with_fog()
            .build();
    let (remnant_spot, loot_spot) = (arena_east(400), arena_east(460));
    s.hero(axe)
        .item("item_branches")
        .at(loot_spot)
        .drop_item("item_branches", loot_spot);
    s.wait_for_loot(axe, "item_branches", 2.s());
    s.hero(axe).at(arena_east(-400));

    s.hero(storm)
        .at(remnant_spot)
        .cast_on(Ab::STATIC_REMNANT, remnant_spot)
        .until_cast();
    s.advance(150.ms());
    // Beyond Storm's 1800 day vision from the loot: only the remnant sees it.
    s.hero(storm).at(east(loot_spot, 1900));
    s.advance(350.ms());
    assert!(
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    );

    // Ball Lightning grants 400u unobstructed vision during flight.
    s.hero(storm).learn(Ab::BALL_LIGHTNING, 1);
    s.time_of_day(true);
    let zip_loot = arena_offset(1500, 250);
    s.hero(axe)
        .item("item_branches")
        .at(zip_loot)
        .drop_item("item_branches", zip_loot);
    s.wait_for_loot(axe, "item_branches", 2.s());
    s.hero(axe).at(arena_east(-400));
    s.hero(storm)
        .at(arena_east(2000))
        .refresh()
        .cast_on(Ab::BALL_LIGHTNING, arena_east(1000))
        .until_cast();
    s.wait_until(1.5.s(), "Ball Lightning flight reveals loot", |s| {
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(zip_loot, Fixed::from_int(32)))
    });
}

/// Electric Vortex stuns and phases pulled victims in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_electric_vortex_phases_pulled_victim() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [storm, sven]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(7)
            .learn(Ab::ELECTRIC_VORTEX, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(180).passive(),
    ])
    .build();
    s.hero(storm)
        .cast_on(Ab::ELECTRIC_VORTEX, sven)
        .until_cast();
    s.advance(200.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}
