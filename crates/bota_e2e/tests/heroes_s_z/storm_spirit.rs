//! Protocol-only causal E2E tests for Storm Spirit (`npc_dota_hero_storm_spirit`, Dota 7.42a).

use bota_core::rules;
use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId,
    SlotId, TalentSlot, Target, Team, UnitActionPhase, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn storm_spirit_l1_stats_and_innate_match_742_vpk() {
    let (s, [hero, _foe]) = TestServer::arena_duel_facing(HeroId::STORM_SPIRIT, HeroId::PUDGE, 500);
    let st = s.view(hero);
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(24));
    assert_eq!(st.max_hp, 620);
    assert_eq!(st.max_mana, 363);
    assert_eq!(st.move_speed, Fixed::from_int(285));
    assert_eq!(st.attack_range, Fixed::from_int(480));
    assert_eq!(st.ability_level(AbilityId::GALVANIZED), Some(1));
}

#[test]
fn static_remnant_arms_explodes_on_enemy_and_hits_bkb_magical() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STATIC_REMNANT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(10),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.activate_bkb(foe);
    let hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast(AbilityId::STATIC_REMNANT)
        .until_damage_on(foe);
    assert!(
        s.view(foe).hp < hp_before,
        "Static Remnant must deal Magical damage through 7.42 BKB"
    );
}

#[test]
fn point_cast_static_remnant_arms_then_walks_until_it_can_trigger() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STATIC_REMNANT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let target = s.view(foe).pos;
    let hp_before = s.view(foe).hp;

    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::STATIC_REMNANT, target)
        .until_cast();
    // During the 0.75s arming phase the remnant has not yet detonated on the distant foe.
    s.advance(secs(0.6));
    assert_eq!(s.view(foe).hp, hp_before);
    // After arming, the remnant walks east to `foe` and detonates!
    s.wait_for_damage_on(hero, foe, secs(3.0));
    s.events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::STATIC_REMNANT))
        .positive()
        .assert_any();
}

#[test]
fn electric_vortex_stuns_pulls_and_scepter_hits_aoe() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ELECTRIC_VORTEX, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(10),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let hero_pos = s.view(hero).pos;
    let foe_start = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::ELECTRIC_VORTEX, foe)
        .until_effect(foe, EffectId::ELECTRIC_VORTEX_PULL);
    assert!(s.view(foe).is_stunned());
    s.advance(secs(1.0));
    assert!(
        s.view(foe).pos.distance_squared(hero_pos) < foe_start.distance_squared(hero_pos),
        "Electric Vortex must pull enemy closer to Storm Spirit"
    );

    // Scepter: AoE no-target Electric Vortex pulls multiple enemies within 475u.
    s.hero(hero).scepter().refresh();
    s.wait_for_effect_end(foe, EffectId::ELECTRIC_VORTEX_PULL, secs(3.0));
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, hero_pos + Vec2::from_ints(0, 300));
    s.hero(hero)
        .cast(AbilityId::ELECTRIC_VORTEX)
        .until_effect(foe, EffectId::ELECTRIC_VORTEX_PULL);
    assert!(
        s.unit_view(creep)
            .has_effect(EffectId::ELECTRIC_VORTEX_PULL)
    );
}

#[test]
fn vortex_attaches_under_bkb_and_scepter_ignores_linkens_and_lotus() {
    for scepter in [false, true] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::STORM_SPIRIT)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::ELECTRIC_VORTEX, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(10.0));
        if scepter {
            s.hero(hero).scepter();
            s.hero(foe).item(ItemId::LINKENS_SPHERE);
            s.activate_lotus(foe);
        }
        s.hero(foe).spell_immune(secs(0.6));
        let start = s.view(foe).pos;

        if scepter {
            s.hero(hero)
                .cast(AbilityId::ELECTRIC_VORTEX)
                .until_effect(foe, EffectId::ELECTRIC_VORTEX_PULL);
        } else {
            s.hero(hero)
                .cast_on(AbilityId::ELECTRIC_VORTEX, foe)
                .until_effect(foe, EffectId::ELECTRIC_VORTEX_PULL);
        }
        assert!(!s.view(hero).has_effect(EffectId::ELECTRIC_VORTEX_PULL));
        if scepter {
            assert_eq!(s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE), secs(0.0));
        }
        s.advance(ms(150));
        assert_eq!(s.view(foe).pos, start);
        assert!(!s.view(foe).is_stunned());

        s.wait_until(secs(1.0), "BKB ends and Vortex takes hold", |srv| {
            srv.view(foe).is_stunned()
        });
        s.advance(ms(150));
        assert!(s.view(foe).pos.x < start.x);
    }
}

#[test]
fn overload_slow_activates_when_debuff_immunity_ends() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STATIC_REMNANT, 1)
                .learn(AbilityId::OVERLOAD, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let speed = s.view(foe).move_speed;
    s.hero(foe).spell_immune(secs(1.2));

    s.hero(hero).cast(AbilityId::STATIC_REMNANT).until_cast();
    s.hero(hero)
        .attack(foe)
        .until_effect(foe, EffectId::OVERLOAD_DEBUFF);
    s.hero(hero).stop();
    assert_eq!(s.view(foe).move_speed, speed);

    s.wait_until(secs(1.5), "BKB expires", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    // Overload -80% slow clamps to Dota's 100 MS floor.
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));
}

#[test]
fn overload_triggers_on_cast_and_shard_electric_rave_grants_as_and_charges() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STATIC_REMNANT, 1)
                .learn(AbilityId::OVERLOAD, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(10),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    s.hero(hero)
        .cast(AbilityId::STATIC_REMNANT)
        .until_effect(hero, EffectId::OVERLOAD);
    let m0 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(!s.view(hero).has_effect(EffectId::OVERLOAD));
    assert!(s.view(foe).has_effect(EffectId::OVERLOAD_DEBUFF));
    s.events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::OVERLOAD))
        .kind(DamageKind::Magical)
        .positive()
        .assert_any();

    // Overload is passive without Shard, castable as Electric Rave (+40 AS) with Shard.
    assert!(s.view(hero).ability(AbilityId::OVERLOAD).passive);
    s.hero(hero).shard().refresh();
    assert!(!s.view(hero).ability(AbilityId::OVERLOAD).passive);
    let as_before = s.view(hero).attack_speed;
    s.hero(hero)
        .cast(AbilityId::OVERLOAD)
        .until_effect(hero, EffectId::ELECTRIC_RAVE);
    assert_eq!(s.view(hero).attack_speed, as_before + 40);
}

#[test]
fn ball_lightning_zips_invulnerably_drains_mana_and_damages_enemies() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::BALL_LIGHTNING, 3)
                .refresh(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(600, 0))
                .level(15),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let mana_before = s.view(hero).mana;
    let hp_before = s.view(foe).hp;
    let dest = s.view(foe).pos + Vec2::from_ints(200, 0);

    s.hero(hero)
        .cast_on(AbilityId::BALL_LIGHTNING, dest)
        .until_effect(hero, EffectId::BALL_LIGHTNING);
    assert!(s.view(hero).is_invulnerable());

    s.wait_for_effect_end(hero, EffectId::BALL_LIGHTNING, secs(2.0));
    assert!(s.view(hero).mana < mana_before);
    assert!(s.view(foe).hp < hp_before);
}

#[test]
fn storm_can_attack_mid_zip() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::BALL_LIGHTNING, 3)
                .refresh(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    let dest = ARENA_WEST + Vec2::from_ints(1500, 0);
    s.hero(hero)
        .cast_on(AbilityId::BALL_LIGHTNING, dest)
        .until_effect(hero, EffectId::BALL_LIGHTNING);
    let mark = s.checkpoint();
    s.hero(hero).attack(foe);
    let mut swung = false;
    while s.view(hero).has_effect(EffectId::BALL_LIGHTNING) {
        if matches!(
            s.view(hero).action_phase.map(|p| p.phase),
            Some(UnitActionPhase::AttackWindup | UnitActionPhase::AttackBackswing)
        ) {
            swung = true;
        }
        s.advance(ms(34));
    }
    let launched = s
        .events_for(hero)
        .since(mark)
        .all()
        .any(|e| matches!(e.kind, bota_proto::EventKind::AttackLaunched { .. }));
    assert!(
        swung || launched,
        "Storm must still be able to start a swing mid-zip"
    );
}

#[test]
fn ball_lightning_rejects_an_invulnerable_unit_target() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::BALL_LIGHTNING, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(foe).invulnerable(true);
    let start_pos = s.view(hero).pos;
    let mark = s.checkpoint();
    let foe_id = s.entity_of(hero, foe).unwrap();
    let _ = s
        .hero(hero)
        .try_cast_on(AbilityId::BALL_LIGHTNING, Target::Unit(foe_id));
    s.advance(ms(200));
    assert!(
        !s.events_for(hero)
            .since(mark)
            .casts()
            .ability(AbilityId::BALL_LIGHTNING)
            .any()
    );
    assert_eq!(s.view(hero).pos, start_pos);
    assert!(!s.view(hero).has_effect(EffectId::BALL_LIGHTNING));
}

#[test]
fn galvanized_ignores_creep_deaths_and_gains_charges_every_three_levels() {
    let (mut s, [hero, foe]) =
        TestServer::arena_duel_facing(HeroId::STORM_SPIRIT, HeroId::PUDGE, 300);
    s.disarm_all(&[hero, foe], secs(20.0));

    // Killing a lane creep grants 0 Galvanized charges.
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(200, 0));
    s.kill_unit_attributed(hero, creep);
    s.wait_for_unit_gone(creep, secs(1.0));
    assert!(!s.view(hero).has_effect(EffectId::GALVANIZED));

    // Galvanized bonus mana regen (beyond base 0.5 + 0.05*INT) rises by +0.30/s every 3 levels
    // (0.10 permanent + 0.20 temporary per charge: L3 -> 1, L5 -> 1, L6 -> 2, L9 -> 3).
    let galv_bonus = |srv: &TestServer| -> Fixed {
        let v = srv.view(hero);
        v.mana_regen - v.attributes.intelligence.mul_ratio(5, 100)
    };
    let b1 = galv_bonus(&s);
    let reach_level = |srv: &mut TestServer, target_lvl: usize| {
        let cur_xp = srv
            .view_of(hero)
            .player(SlotId(0))
            .map_or(0, |p| p.xp.max(0));
        let need = rules::XP_THRESHOLDS[target_lvl - 1].saturating_sub(cur_xp);
        if need > 0 {
            srv.hero(hero).experience(need as u32);
        }
        assert_eq!(usize::from(srv.view(hero).level), target_lvl);
    };
    reach_level(&mut s, 3);
    assert!(s.view(hero).has_effect(EffectId::GALVANIZED));
    let b3 = galv_bonus(&s);
    assert!(
        b3 > b1 + Fixed::from_ratio(25, 100),
        "L3 grants 1 Galvanized charge ({b1:?} -> {b3:?})"
    );
    reach_level(&mut s, 5);
    assert_fixed_near(
        galv_bonus(&s),
        b3,
        bota_proto::Fixed { raw: 128 },
        "L5 stays at 1 Galvanized charge",
    );
    reach_level(&mut s, 6);
    let b6 = galv_bonus(&s);
    assert!(
        b6 > b3 + Fixed::from_ratio(25, 100),
        "L6 grants 2nd Galvanized charge ({b3:?} -> {b6:?})"
    );

    // Under Break: level 9 milestone still increments to 3, while killing an enemy hero grants 0!
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    reach_level(&mut s, 9);
    let b9 = galv_bonus(&s);
    assert!(
        b9 > b6 + Fixed::from_ratio(25, 100),
        "L9 under Break grants 3rd charge ({b6:?} -> {b9:?})"
    );
    s.kill_attributed(hero, foe);
    s.wait_until(secs(1.0), "foe dies while Storm is broken", |srv| {
        !srv.is_alive(foe)
    });
    assert_fixed_near(
        galv_bonus(&s),
        b9,
        bota_proto::Fixed { raw: 128 },
        "Kill while broken grants 0 Galvanized charges",
    );
}

#[test]
fn galvanized_keeps_earned_regen_through_break_and_loses_temp_stacks_on_death() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(10),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    let regen_base = s.view(hero).mana_regen;

    // Killing enemy hero 3 times grants +3 permanent (+0.30) and +3 temporary (+0.75) mana regen,
    // so dying (which drops 2 temporary charges = -0.50) still leaves permanent regen above base.
    for _ in 0..3 {
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
        s.kill_attributed(hero, foe);
        s.wait_until(secs(1.0), "foe dies", |srv| !srv.is_alive(foe));
        s.wait_for_respawn(foe, secs(2.0));
    }
    let regen_after_kill = s.view(hero).mana_regen;
    assert!(regen_after_kill > regen_base);

    // Break preserves earned Galvanized mana regen.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    assert_eq!(
        s.view(hero).mana_regen,
        regen_after_kill,
        "Break preserves Galvanized mana regen from earned stacks"
    );

    // Death drops temporary Galvanized stacks while keeping permanent regen.
    s.deal_damage(foe, hero, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "Storm dies", |srv| !srv.is_alive(hero));
    s.wait_for_respawn(hero, secs(2.0));
    s.hero(hero).at(ARENA_WEST);
    s.advance(secs(3.5));
    let regen_after_death = s.view(hero).mana_regen;
    assert!(
        regen_after_death > regen_base && regen_after_death < regen_after_kill,
        "Death must drop temp Galvanized charges while keeping permanent regen ({regen_base:?} < {regen_after_death:?} < {regen_after_kill:?})"
    );
}

#[test]
fn storm_spirit_talents_and_reset_teardown_work_cleanly() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::STATIC_REMNANT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
        ])
        .build();
    s.hero(hero).cast(AbilityId::STATIC_REMNANT).until_cast();
    let cd_before = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::STATIC_REMNANT);

    s.hero(hero).talent(TalentSlot(4)).refresh();
    s.hero(hero).cast(AbilityId::STATIC_REMNANT).until_cast();
    let cd_after = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::STATIC_REMNANT);
    assert!(cd_after < cd_before);
    assert!(
        cd_after >= ms(2230) && cd_after <= ms(2270),
        "L10R Static Remnant CD ~2.25s (got {cd_after:?})"
    );

    // ResetHero tears down active remnants cleanly without panicking.
    s.hero(hero).reset_hero();
    s.advance(secs(1.0));
}

#[test]
fn drafted_galvanized_loses_main_heros_temporary_charge_when_clone_dies() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::STATIC_REMNANT,
                AbilityId::ELECTRIC_VORTEX,
                AbilityId::OVERLOAD,
            ],
            AbilityId::DIVIDED_WE_STAND,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [main, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.disarm_all(&[main, foe], secs(20.0));
    let clone = s.require_unit(main, |u| {
        !u.is_illusion && u.hero == Some(HeroId::STORM_SPIRIT)
    });

    let regen_before_kill = s.view(main).mana_regen;
    for _ in 0..3 {
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
        s.kill_attributed(main, foe);
        s.wait_until(secs(1.0), "foe dies", |srv| !srv.is_alive(foe));
        s.wait_for_respawn(foe, secs(2.0));
    }
    let regen_after_kill = s.view(main).mana_regen;
    assert!(
        s.view(main).has_effect(EffectId::GALVANIZED) && regen_after_kill > regen_before_kill,
        "kill must award Galvanized mana regen ({regen_before_kill:?} -> {regen_after_kill:?})"
    );

    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
    s.deal_damage_unit(foe, clone, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "main dies with clone", |srv| !srv.is_alive(main));
    s.wait_for_respawn(main, secs(2.0));
    s.hero(main).at(ARENA_WEST);
    s.advance(secs(3.5));
    assert!(
        s.view(main).mana_regen > regen_before_kill && s.view(main).mana_regen < regen_after_kill,
        "clone death must drop main hero's temporary Galvanized charge while keeping permanent regen"
    );
}

#[test]
fn storm_spirit_galvanized_gains_l3_charge_while_broken() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Storm Spirit Galvanized gains its L3 charge while Broken.
    let measure_galv = |broken: bool| {
        let (mut s, [storm, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::STORM_SPIRIT).at(ARENA),
                SeatSpec::dire(HeroId::AXE)
                    .at(arena_east(110))
                    .item("item_silver_edge"),
            ])
            .build();
        if broken {
            s.hero(axe).use_item("item_silver_edge").until_cast();
            s.advance(ms(500));
            s.hero(axe).attack(storm);
            s.wait_for_status(storm, StatusFlags::BROKEN, secs(2.0));
        }
        s.hero(storm).level(3);
        assert_eq!(s.view(storm).level, 3);
        assert_eq!(s.view(storm).has_status(StatusFlags::BROKEN), broken);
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
    use bota_proto::HeroId;
    use bota_testkit::TestServer;

    let (mut s, [storm, _axe]) = TestServer::arena_duel_at(HeroId::STORM_SPIRIT, HeroId::AXE, 110);
    let baseline = s.view(storm).mana_regen;
    s.hero(storm).level(3);
    let earned = s.view(storm).mana_regen;
    assert!(earned > baseline);
    s.apply_silver_edge_break(storm);
    assert_eq!(s.view(storm).mana_regen, earned);
}

#[test]
fn storm_spirit_galvanized_adds_exactly_point_three_five_mana_regen_for_one_kill() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;

    let (mut s, [storm, axe]) = TestServer::arena_duel_at(HeroId::STORM_SPIRIT, HeroId::AXE, 250);
    s.hero(storm).item("item_dagon");
    s.hero(axe).set_pools(10, 100);
    let level0 = s.view(storm).level;
    let baseline = s.view(storm).mana_regen;
    s.hero(storm)
        .use_item_on("item_dagon", axe)
        .until_death_of(axe);
    assert_eq!(s.view(storm).level, level0);
    let delta = s.view(storm).mana_regen - baseline;
    assert!((delta - Fixed::from_ratio(35, 100)).abs() < Fixed::from_ratio(1, 1000));
}

#[test]
fn storm_brewling_dispel_magic_dispels_invulnerable_cyclone_target() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [brew, axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 250);
    s.hero(brew)
        .level(18)
        .skills(&[(AbilityId::PRIMAL_SPLIT, 3)]);
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(250));
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Storm Brewling spawns", |s| {
        s.find_unit(brew, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
        })
        .is_some()
    });
    let storm = s.controlled_with_ability(brew, AbilityId::STORM_CYCLONE);
    s.unit(storm)
        .cast_on(AbilityId::STORM_CYCLONE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::STORM_CYCLONE, secs(1.0));
    let axe_pos = s.view(axe).pos;
    s.unit(storm)
        .cast_on(AbilityId::DISPEL_MAGIC, axe_pos)
        .until_cast();
    s.advance(secs(0.8));
    assert!(!s.view(axe).has_effect(EffectId::STORM_CYCLONE));
}

#[test]
fn static_remnant_and_ball_lightning_grant_unobstructed_vision() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [storm, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(8)
                .learn(AbilityId::STATIC_REMNANT, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(460)),
        ])
        .build();
    let remnant_spot = arena_east(400);
    let loot_spot = arena_east(460);
    s.hero(axe).item("item_branches").at(loot_spot);
    let slot = ItemSlot(
        s.view(axe)
            .items
            .iter()
            .position(|it| it.is_some())
            .expect("branch slot") as u8,
    );
    s.hero(axe).order(Order::Put {
        slot,
        target: Target::Pos(loot_spot),
    });
    s.advance(ms(200));
    s.hero(axe).at(arena_east(3000));

    s.hero(storm)
        .at(remnant_spot)
        .cast_on(AbilityId::STATIC_REMNANT, remnant_spot)
        .until_cast();
    s.advance(ms(150));
    s.hero(storm).at(arena_offset(-4000, 0));
    s.advance(ms(350));
    assert!(
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    );

    // Ball Lightning grants 400u unobstructed vision during flight!
    s.hero(storm).skills(&[(AbilityId::BALL_LIGHTNING, 1)]);
    s.time_of_day(true);
    let zip_loot = arena_offset(-1500, 250);
    s.hero(axe).item("item_branches").at(zip_loot);
    let slot2 = ItemSlot(
        s.view(axe)
            .items
            .iter()
            .position(|it| it.is_some())
            .expect("branch2 slot") as u8,
    );
    s.hero(axe).order(Order::Put {
        slot: slot2,
        target: Target::Pos(zip_loot),
    });
    s.advance(ms(200));
    s.hero(axe).at(arena_east(3000));
    s.hero(storm).at(arena_offset(-2000, 0)).refresh();
    s.hero(storm)
        .cast_on(AbilityId::BALL_LIGHTNING, arena_offset(-1000, 0))
        .until_cast();
    s.wait_until(secs(1.5), "Ball Lightning flight reveals loot", |s| {
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(zip_loot, Fixed::from_int(32)))
    });
}
