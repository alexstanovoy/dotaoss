//! Protocol-only causal E2E tests for Warlock (`npc_dota_hero_warlock`).

use crate::common::*;
use std::time::Duration;

use bota_core::rules;
use bota_proto::SlotId;

fn me() -> Seat {
    Seat::rad(Hero::WARLOCK)
}

#[test]
fn warlock_l1_stats_fatal_bonds_non_recursive_share_and_linkens() {
    let (mut s, [w, foe]) = duel(me(), pudge_at(400));
    {
        let st = s.view(w);
        assert_eq!(st.attack_damage_min, 52);
        assert_eq!(st.attack_damage_max - st.attack_damage_min, 10);
        assert_eq!(st.move_speed, Fixed::from_int(300));
        assert_eq!(st.attack_range, Fixed::from_int(600));
    }

    s.hero(w).level(10).learn(Ab::FATAL_BONDS, 4);
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, east(s.view(foe).pos, 200));

    s.hero(w).cast_on(Ab::FATAL_BONDS, foe).until_cast();
    s.expect_effect(foe, Ef::FATAL_BONDS);
    s.expect_effect(creep, Ef::FATAL_BONDS);

    // 200 Pure damage on foe shares 24% (48) to creep without recursing back onto foe.
    let log = s.measure(w, |s| {
        s.hero(w).damage_on(foe, 200, Dk::Pure);
    });
    assert_eq!(log.damaged(foe).total(), 200);
    assert_eq!(log.damaged(creep).amounts(), [48]);

    // Linken's Sphere blocks Fatal Bonds.
    s.dispel(foe, false, false);
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(w)
        .refresh_hero(true, true)
        .cast_on(Ab::FATAL_BONDS, foe)
        .until_cast();
    s.expect_no_effect(foe, Ef::FATAL_BONDS);
}

#[test]
fn shadow_word_heals_ally_damages_enemy_bkb_aoe_talents_and_dispel_polarity() {
    let (mut s, [w, foe]) = duel(
        me().level(15)
            .learn(Ab::SHADOW_WORD, 4)
            .talent(TalentSlot(0)) // L10L +8% MS
            .talent(TalentSlot(2)), // L15L +15 dmg/heal
        pudge_at(600),
    );

    // Self-cast Shadow Word: heals ally, boosts MS, resists Debuffs dispel, removed by Buffs dispel.
    s.hero(w).set_pools(50, 100);
    let (ms0, hp0) = (s.view(w).move_speed, s.view(w).hp);
    s.hero(w).cast_on(Ab::SHADOW_WORD, w).until_cast();
    s.advance(secs(1.0));
    s.expect_effect(w, Ef::SHADOW_WORD);
    assert!(s.view(w).hp > hp0 + 30 && s.view(w).move_speed > ms0);
    s.dispel(w, false, false);
    s.expect_effect(w, Ef::SHADOW_WORD);
    s.dispel(w, false, true);
    s.expect_no_effect(w, Ef::SHADOW_WORD);

    // Enemy cast: periodic Magical damage + L10 slow, resists Buffs dispel, removed by Debuffs dispel.
    s.hero(w).refresh_hero(true, true);
    let foe_ms0 = s.view(foe).move_speed;
    let enemy_dmg = s
        .measure(w, |s| {
            s.hero(w).cast_on(Ab::SHADOW_WORD, foe).until_cast();
            s.advance(secs(1.0));
        })
        .damaged(foe)
        .by(Ab::SHADOW_WORD)
        .total();
    s.expect_effect(foe, Ef::SHADOW_WORD);
    assert!(enemy_dmg > 0 && s.view(foe).move_speed < foe_ms0);
    s.dispel(foe, false, true);
    s.expect_effect(foe, Ef::SHADOW_WORD);
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::SHADOW_WORD);

    // 7.42 BKB: Shadow Word AoE Magical DoT hits BKB'd enemy while L10 slow is suppressed.
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, east(s.view(foe).pos, 100));
    s.activate_bkb(foe);
    let bkb_ms0 = s.view(foe).move_speed;
    let bkb_dmg = s
        .measure(w, |s| {
            s.hero(w)
                .refresh_hero(true, true)
                .cast_on(Ab::SHADOW_WORD, creep)
                .until_cast();
            s.advance(secs(1.0));
        })
        .damaged(foe)
        .by(Ab::SHADOW_WORD)
        .total();
    assert!(bkb_dmg > 0);
    assert_eq!(s.view(foe).move_speed, bkb_ms0);
}

#[test]
fn upheaval_channel_ramping_slow_bkb_magical_dot_shard_imps_and_reset_teardown() {
    let (mut s, [w, foe]) = duel(
        me().level(20)
            .learn(Ab::UPHEAVAL, 4)
            .talent(TalentSlot(3)) // L15R ally AS
            .talent(TalentSlot(4)) // L20L +50 base/max dmg
            .shard(),
        pudge_at(500),
    );

    let zone_center = east(s.view(w).pos, 150);
    let mut imp = None;
    let dmg = s
        .measure(w, |s| {
            s.hero(w).cast_on(Ab::UPHEAVAL, zone_center).until_cast();
            imp = Some(s.wait_spawn(w, "Shard Upheaval Minor Imp", |u| {
                u.summoned_by == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING))
            }));
        })
        .damaged(foe)
        .by(Ab::UPHEAVAL)
        .total();
    s.expect_effect(foe, Ef::UPHEAVAL);
    assert!(dmg > 0);
    s.expect_effect(imp.unwrap(), Ef::WARLOCK_IMP_SPEED);

    // 7.42 BKB: Upheaval Magical DoT hits BKB'd enemy.
    s.activate_bkb(foe);
    let bkb_dmg = s
        .measure(w, |s| {
            s.advance(secs(1.1));
        })
        .damaged(foe)
        .by(Ab::UPHEAVAL)
        .total();
    assert!(bkb_dmg > 0);
    s.expect_effect(foe, Ef::UPHEAVAL);

    // ResetHero removes Upheaval zone and despawns all Warlock Imps.
    s.hero(w).reset_hero();
    assert_eq!(s.ground_zone_count(w, Ab::UPHEAVAL), 0);
    assert!(
        s.find_units(w, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING)))
            .is_empty()
    );
}

#[test]
fn chaotic_offering_bkb_stun_golem_immolation_splash_break_scepter_cap_last_hit_and_death_talent() {
    let (mut s, [w, foe]) = duel(me().level(25).learn(Ab::CHAOTIC_OFFERING, 3), pudge_at(300));
    s.activate_bkb(foe);

    let foe_pos = s.view(foe).pos;
    s.hero(w)
        .cast_on(Ab::CHAOTIC_OFFERING, foe_pos)
        .until_cast();
    assert!(!s.view(foe).is_stunned());
    s.wait_effect(foe, Ef::STUNNED);

    let golem = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::CHAOTIC_OFFERING))
    });
    s.expect_effect(golem, Ef::WARLOCK_GOLEM_IMMOLATION);

    // Permanent Immolation damages nearby BKB'd enemy on 1s tick.
    let imm_dmg = s
        .measure(w, |s| {
            s.advance(secs(1.1));
        })
        .damaged(foe)
        .total();
    assert!(imm_dmg > 0);

    // Flaming Fists deals 60 Pure AoE to nearby enemy creep.
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, east(foe_pos, 120));
    let ff_log = s.measure(w, |s| {
        s.unit(golem).attack(foe).until_hit();
        s.unit(golem).stop();
    });
    assert!(ff_log.damaged(creep).amounts().contains(&60));

    // Golem last hit credits Warlock gold and CS.
    s.set_unit_hp(creep, 30);
    let (gold0, cs0) = (
        s.player(w).gold(),
        s.player(w).creep_score.map_or(0, |c| c.last_hits),
    );
    s.unit(golem).attack(creep);
    s.wait_for_unit_gone(creep, secs(3.0));
    assert!(s.player(w).gold() > gold0);
    assert_eq!(s.player(w).creep_score.map_or(0, |c| c.last_hits), cs0 + 1);

    // Scepter spawns 2 Golems, capped at MAX_WARLOCK_GOLEMS_PER_OWNER (4).
    s.hero(w).scepter();
    for _ in 0..3 {
        s.hero(w)
            .refresh_hero(true, true)
            .cast_on(Ab::CHAOTIC_OFFERING, foe_pos)
            .until_cast();
    }
    s.advance(secs(0.6));
    let golem_count = s
        .find_units(w, |u| {
            u.summoned_by == Some(Inflictor::Ability(Ab::CHAOTIC_OFFERING))
        })
        .len();
    assert_eq!(golem_count, 4);

    // L25 Right talent (slot 7): spawns a Golem on Warlock's death.
    s.hero(w).talent(TalentSlot(7));
    s.deal_damage(w, w, 50_000, Dk::Pure);
    s.wait_death(w);
    assert!(
        !s.find_units(w, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::CHAOTIC_OFFERING)))
            .is_empty()
    );
}

#[test]
fn eldritch_summoning_innate_spawns_exploding_imps_and_respects_break() {
    let (mut s, [w, foe]) = duel(
        me().level(12)
            .skills(&[(Ab::FATAL_BONDS, 4), (Ab::SHADOW_WORD, 4)]),
        pudge_at(300),
    );
    let foe_pos = s.view(foe).pos;

    // Enemy creep dying under Fatal Bonds spawns a Minor Imp.
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, east(foe_pos, 200));
    s.hero(w).cast_on(Ab::FATAL_BONDS, creep).until_cast();
    s.expect_effect(creep, Ef::FATAL_BONDS);
    s.deal_damage_unit(w, creep, 5000, Dk::Pure);
    s.wait_for_unit_gone(creep, secs(1.0));
    let imp = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING))
    });

    // Enemy kill defuses the Imp (no ELDRITCH_SUMMONING blast damage).
    let bystander = s.spawn_demo_melee_creep(w, Team::Dire, east(foe_pos, 180));
    assert_no_ab_dmg(&mut s, w, foe, Ab::ELDRITCH_SUMMONING, |s| {
        s.deal_damage_unit(foe, imp, 5000, Dk::Pure);
        s.wait_for_unit_gone(imp, secs(1.0));
    });

    // TimedLife expiry (15s) detonates: full hero damage > reduced creep damage > 0.
    let creep_exp = s.spawn_demo_melee_creep(w, Team::Dire, east(foe_pos, 20));
    s.hero(w)
        .refresh_hero(true, true)
        .cast_on(Ab::FATAL_BONDS, creep_exp)
        .until_cast();
    s.deal_damage_unit(w, creep_exp, 5000, Dk::Pure);
    s.wait_for_unit_gone(creep_exp, secs(1.0));
    let timed_imp = s.require_unit(w, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING))
    });
    s.unit(timed_imp).at(east(foe_pos, 60)).stop();
    s.unit(bystander).at(east(foe_pos, 80)).stop();
    let exp_log = s.measure(w, |s| {
        s.wait_for_unit_gone(timed_imp, secs(16.5));
    });
    let hero_blast = exp_log.damaged(foe).by(Ab::ELDRITCH_SUMMONING).total();
    let creep_blast = exp_log
        .damaged(bystander)
        .by(Ab::ELDRITCH_SUMMONING)
        .total();
    assert!(hero_blast > 0 && creep_blast > 0 && creep_blast < hero_blast);

    // Break suppresses Eldritch Summoning.
    s.break_passives(w, secs(4.0));
    let creep2 = s.spawn_demo_melee_creep(w, Team::Dire, east(foe_pos, 250));
    s.hero(w)
        .refresh_hero(true, true)
        .cast_on(Ab::FATAL_BONDS, creep2)
        .until_cast();
    s.deal_damage_unit(w, creep2, 5000, Dk::Pure);
    s.wait_for_unit_gone(creep2, secs(1.0));
    assert!(
        s.find_units(w, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::ELDRITCH_SUMMONING)))
            .is_empty()
    );
}

#[test]
fn warlock_golem_slow_resistance_mitigates_crystal_nova() {
    // PATH-05: Warlock Golem (60% Slow Resistance) under Crystal Nova 50% slow keeps 80% MS (~288, not 180).
    let (mut s, [wl, cm]) = arena_of([
        me().level(18).max_abilities().item("item_mystic_staff"),
        dire(Hero::CRYSTAL_MAIDEN, 900)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 4),
    ]);
    s.hero(wl)
        .refresh()
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(200));
    let golem = s.wait_spawn(wl, "Warlock Golem", |u| {
        u.owner == Some(SlotId(0)) && u.kind != UnitKind::Hero && u.kind != UnitKind::Courier
    });
    let g_pos = s.unit_view(golem).pos;
    assert_eq!(s.unit_view(golem).move_speed, Fixed::from_int(360));
    s.hero(cm).refresh().cast_on(Ab::CRYSTAL_NOVA, g_pos);
    s.wait_until(secs(1.5), "Crystal Nova slows Golem", |s| {
        s.unit_view(golem).move_speed < Fixed::from_int(360)
    });
    let slowed_ms = s.unit_view(golem).move_speed;
    assert!(
        slowed_ms >= Fixed::from_int(280) && slowed_ms <= Fixed::from_int(296),
        "slowed_ms={slowed_ms:?}"
    );
}

#[test]
fn shadow_word_applies_its_first_damage_tick_in_half_a_second() {
    let (mut s, [warlock, axe]) = arena_of([me().level(6).max_abilities().refresh(), axe_at(250)]);
    s.measure(warlock, |s| {
        s.hero(warlock)
            .cast_on(Ab::SHADOW_WORD, axe)
            .until_effect(axe, Ef::SHADOW_WORD);
        s.advance(ms(550));
    })
    .damaged(axe)
    .by(Ab::SHADOW_WORD)
    .assert_any();
}

#[test]
fn shadow_word_follows_its_carrier_to_a_new_nearby_enemy() {
    let (mut s, [warlock, axe, sven]) = arena_of([
        me().level(6).max_abilities().refresh(),
        axe_at(250),
        sven_at(650),
    ]);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, axe)
        .until_effect(axe, Ef::SHADOW_WORD);
    s.expect_no_effect(sven, Ef::SHADOW_WORD);
    let mark = s.checkpoint();
    s.hero(axe).at(arena_east(520));
    s.wait_until(secs(1.5), "Shadow Word damages nearby Sven", |s| {
        s.events_for(warlock)
            .since(mark)
            .damaged(sven)
            .by(Ab::SHADOW_WORD)
            .any()
    });
}

#[test]
fn fatal_bonds_casts_before_and_after_refresher_keep_separate_link_groups() {
    let (mut s, [warlock, axe, lina, sven, am]) = arena_of([
        me().level(18)
            .max_abilities()
            .refresh()
            .item("item_refresher"),
        axe_at(-450),
        dire(Hero::LINA, -560),
        sven_at(450),
        dire(Hero::ANTIMAGE, 560),
    ]);
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, axe)
        .until_effect(axe, Ef::FATAL_BONDS);
    s.expect_effect(lina, Ef::FATAL_BONDS);
    s.expect_no_effect(sven, Ef::FATAL_BONDS);
    s.hero(warlock)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::FATAL_BONDS, sven)
        .until_effect(sven, Ef::FATAL_BONDS);
    s.expect_effect(am, Ef::FATAL_BONDS);

    let log = s.measure(warlock, |s| {
        s.hero(warlock).damage_on(axe, 300, Dk::Pure);
        s.advance(ms(70));
    });
    log.damaged(lina).by(Ab::FATAL_BONDS).assert_any();
    log.damaged(sven).by(Ab::FATAL_BONDS).assert_none();
    log.damaged(am).by(Ab::FATAL_BONDS).assert_none();
}

#[test]
fn fatal_bonds_skips_an_invisible_secondary_target() {
    let (mut s, [warlock, axe, bh]) = TestServer::arena([
        me().level(6).max_abilities(),
        axe_at(250),
        dire(Hero::BOUNTY_HUNTER, 430).level(6).max_abilities(),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_for_status(bh, Sf::INVISIBLE, secs(1.5));
    assert!(s.entity_of(warlock, bh).is_none());
    s.hero(warlock).cast_on(Ab::FATAL_BONDS, axe).until_cast();
    s.advance(ms(500));
    s.expect_effect(axe, Ef::FATAL_BONDS);
    s.expect_no_effect(bh, Ef::FATAL_BONDS);
}

#[test]
fn chaotic_offering_fells_a_planted_tree_in_its_impact_area() {
    let (mut s, [wl, _axe]) = arena_of([
        me().learn(Ab::CHAOTIC_OFFERING, 1),
        Seat::dire(Hero::AXE).at(ARENA_EAST),
    ]);
    let tree = Vec2::from_ints(8032, 5024);
    s.plant_tree(wl, tree);
    assert!(s.view_of(wl).planted_trees.contains(&tree));
    s.hero(wl).cast_on(Ab::CHAOTIC_OFFERING, tree).until_cast();
    s.wait_until(secs(2.0), "Golem landed at tree", |s| {
        s.view_of(wl).units().any(|u| {
            u.team == Team::Radiant
                && u.kind != UnitKind::Hero
                && u.pos.within(tree, rules::units(100))
        })
    });
    assert!(!s.view_of(wl).planted_trees.contains(&tree));
}

#[test]
fn killing_a_warlock_imp_with_laguna_blade_does_not_detonate_it() {
    let (mut s, [wl, lina]) = arena_of([
        me().learn(Ab::UPHEAVAL, 1).shard(),
        Seat::dire(Hero::LINA)
            .at(ARENA_WEST + Vec2::from_ints(0, 330))
            .learn(Ab::LAGUNA_BLADE, 1),
    ]);
    let center = s.view(wl).pos;
    s.hero(wl).cast_on(Ab::UPHEAVAL, center);
    let imp = s.wait_spawn(wl, "Minor Imp", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    s.hero(wl).stun(imp, secs(3.0)).stop();
    assert_no_ab_dmg(&mut s, lina, lina, Ab::ELDRITCH_SUMMONING, |s| {
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, imp).until_cast();
        s.wait_for_unit_gone(imp, secs(1.0));
        s.advance(secs(0.15));
    });
}

/// S09-20: Warlock Minor Imp explodes when killed by enemy lane creeps (non-hero kill).
#[test]
fn warlock_minor_imp_explodes_when_killed_by_creeps() {
    let (mut s, [warlock, axe]) = duel(me().learn(Ab::FATAL_BONDS, 1), axe_at(150));

    let victim = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(180));
    let killer = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(210));
    s.hero(warlock)
        .control(victim, ControlKind::Root, secs(20.0));
    s.hero(warlock)
        .control(killer, ControlKind::Root, secs(20.0));

    let victim_w = s.unit_handle(
        warlock,
        s.view_of(warlock)
            .units()
            .find(|u| u.team == Team::Dire && u.pos.within(arena_east(180), Fixed::from_int(30)))
            .expect("victim creep visible")
            .id,
    );
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, victim_w)
        .until_effect(victim_w, Ef::FATAL_BONDS);
    s.hero(warlock).destroy(victim_w);
    let imp_w = s.wait_spawn(warlock, "Minor Imp", |u| {
        u.team == Team::Radiant && u.effects.iter().any(|e| e.id == Ef::WARLOCK_IMP_SPEED)
    });
    let imp_a = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.effects.iter().any(|e| e.id == Ef::WARLOCK_IMP_SPEED)
    });
    s.hero(axe).control(imp_a, ControlKind::Root, secs(10.0));
    let imp_pos = s.unit_view(imp_a).pos;
    s.unit(killer).at(east(imp_pos, 60)).hold();
    let hp = s.unit_view(imp_a).hp;
    if hp > 25 {
        s.hero(axe).damage_on(imp_a, (hp - 15) as u16, Dk::Pure);
    }

    s.measure(warlock, |s| {
        s.unit(killer).attack(imp_a);
        s.wait_for_unit_gone(imp_w, secs(3.0));
        s.advance(ms(150));
    })
    .damaged(axe)
    .by(Ab::ELDRITCH_SUMMONING)
    .assert_any();
}

/// M1 / heroes-04 WRL-01: Fatal Bonds transfers pre-mitigation damage of SAME DamageKind & mutes Blink.
#[test]
fn warlock_fatal_bonds_transfers_pre_mitigation_same_damage_kind_and_breaks_blink() {
    let (mut s, [warlock, axe, sven]) = arena_of([
        me().level(15).max_abilities(),
        axe_at(250).level(15).max_abilities(),
        sven_at(350)
            .level(15)
            .max_abilities()
            .item(Item::BLINK_DAGGER)
            .items(["item_platemail"; 4]),
    ]);

    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, axe)
        .until_effect(axe, Ef::FATAL_BONDS);
    s.expect_effect(sven, Ef::FATAL_BONDS);

    s.measure(sven, |s| {
        s.hero(warlock).attack(axe).until_damage_on(sven);
    })
    .damaged(sven)
    .by(Ab::FATAL_BONDS)
    .kind(Dk::Physical)
    .removal(false)
    .positive()
    .assert_any();
    assert_eq!(
        s.view(sven).item_cooldown(Item::BLINK_DAGGER),
        Duration::ZERO
    );
    assert!(s.view(sven).item_mute(Item::BLINK_DAGGER) > Duration::ZERO);
}

/// M2 / heroes-04 WRL-07: Chaotic Offering stuns after a 0.5s delay, NOT on cast-completion tick.
#[test]
fn warlock_rain_of_chaos_stuns_after_half_second_delay_not_on_cast_tick() {
    let (mut s, [warlock, axe]) = duel(
        me().level(11).max_abilities(),
        axe_at(250).level(11).max_abilities(),
    );
    let target_pos = s.view(axe).pos;
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, target_pos)
        .until_cast();
    s.expect_no_status(axe, Sf::STUNNED);
    s.wait_for_status(axe, Sf::STUNNED, secs(1.0));
}
