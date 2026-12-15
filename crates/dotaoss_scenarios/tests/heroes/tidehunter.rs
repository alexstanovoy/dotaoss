//! Protocol-only causal E2E tests for Tidehunter (`npc_dota_hero_tidehunter`, Dota 7.42a).

use dotaoss_core::{NeutralKind, Talent};
use dotaoss_proto::{BarrierKind, RulePreset, RuneKind};
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::TIDEHUNTER)
}

#[test]
fn gush_damages_slows_reduces_armor_and_is_basic_dispellable() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::GUSH, 4), pudge_at(400));
    let armor0 = s.view(foe).armor;
    assert_eq!(s.view(foe).move_speed.to_int(), 280);

    let dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::GUSH, foe)
                .until_effect(foe, Ef::TIDEHUNTER_GUSH);
        })
        .damaged(foe)
        .by(Ab::GUSH)
        .total();
    assert_eq!(dmg, 205);
    assert_eq!((armor0 - s.view(foe).armor).to_int(), 6);
    assert_eq!(s.view(foe).move_speed.to_int(), 168);

    // Basic dispel removes Gush.
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::TIDEHUNTER_GUSH);
    assert_eq!(s.view(foe).armor, armor0);

    // Linken's Sphere absorbs unit-target Gush on impact.
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(hero).refresh();
    assert_no_ab_dmg(&mut s, hero, foe, Ab::GUSH, |s| {
        s.hero(hero).cast_on(Ab::GUSH, foe).until_cast();
        s.wait_until(1.5.s(), "Linken's absorbs Gush", |s| {
            s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > 0.s()
        });
    });
    s.expect_no_effect(foe, Ef::TIDEHUNTER_GUSH);
}

#[test]
fn gush_talents_increase_slow_damage_and_armor_reduction() {
    let (mut s, [hero, foe]) = duel(
        me().level(20)
            .learn(Ab::GUSH, 4)
            .talent(Talent::GushSlow)
            .talent(Talent::GushDamage)
            .talent(Talent::GushArmor),
        pudge_at(400),
    );
    let armor0 = s.view(foe).armor;
    let dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::GUSH, foe)
                .until_effect(foe, Ef::TIDEHUNTER_GUSH);
        })
        .damaged(foe)
        .by(Ab::GUSH)
        .total();
    assert_eq!(dmg, 271);
    assert_eq!((armor0 - s.view(foe).armor).to_int(), 10);
    assert_eq!(s.view(foe).move_speed.to_int(), 112);
}

#[test]
fn gush_scepter_becomes_ground_wave_with_lower_cd_and_hits_multiple_enemies() {
    let (mut s, [hero, foe, foe2]) = arena_passive([
        me().level(7).learn(Ab::GUSH, 4).scepter(),
        pudge_at(500),
        sven_at(900),
    ]);

    let log = s.measure(hero, |s| {
        s.hero(hero)
            .cast_on(Ab::GUSH, arena_east(1200))
            .until_cast();
        // Scepter cooldown is 7s instead of 12s.
        assert_eq!(s.view(hero).ability_cooldown_remaining(Ab::GUSH), 7.s());
        s.wait_for_effect(foe2, Ef::TIDEHUNTER_GUSH, 1.5.s());
        s.expect_effect(foe, Ef::TIDEHUNTER_GUSH);
    });
    assert_eq!(log.damaged(foe).by(Ab::GUSH).total(), 205);
    assert_eq!(log.damaged(foe2).by(Ab::GUSH).total(), 205);
}

#[test]
fn kraken_shell_passive_blocks_hero_and_half_vs_creep_and_breaks() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(7).learn(Ab::KRAKEN_SHELL, 4).passive(),
        sven_at(120).item("item_demon_edge").item("item_demon_edge"),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    let swing = |s: &mut TestServer| {
        s.measure(hero, |s| {
            s.hero(foe).attack(hero).until_hit().stop();
        })
        .damaged(hero)
        .kind(Dk::Physical)
        .total()
    };

    let taken_with_shell = swing(&mut s);
    // Pure formula checks for 50% creep penalty & active double block.
    assert_eq!(dotaoss_core::kraken_shell_block(3, false, false, 0), 75);
    assert_eq!(dotaoss_core::kraken_shell_block(3, false, true, 0), 37);
    assert_eq!(dotaoss_core::kraken_shell_block(3, true, false, 0), 150);

    // Vanguard does not stack on top of Kraken Shell L4 (75 > 50).
    s.hero(hero).item(Item::VANGUARD);
    let taken_vanguard = swing(&mut s);
    // Both attacks subtract the same 75 block before positive armor, so their
    // difference cannot exceed Sven’s 2 damage roll spread.
    let difference = dotaoss_testkit::Interval::attack_difference(&s.view(foe));
    difference.assert_contains(taken_with_shell - taken_vanguard, "independent attacks");

    // Break disables Kraken Shell block.
    s.hero(hero).drop_item(Item::VANGUARD, arena_east(-300));
    s.break_passives(hero, 3.s());
    let taken_broken = swing(&mut s);
    assert!(taken_with_shell < taken_broken - 40);
}

#[test]
fn kraken_shell_active_doubles_block_and_slows_self() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7).learn(Ab::KRAKEN_SHELL, 4).passive(),
        pudge_at(120).item("item_demon_edge"),
    ]);
    let ms0 = s.view(hero).move_speed.to_int();

    s.hero(hero)
        .cast(Ab::KRAKEN_SHELL)
        .until_effect(hero, Ef::TIDEHUNTER_KRAKEN_SHELL_BOOST);
    assert_eq!(s.view(hero).move_speed.to_int(), ms0 * 60 / 100);

    // Active boost doubles L4 block (75 -> 150), fully blocking a ~110 damage physical hero attack.
    let dmg = s
        .measure(hero, |s| {
            s.hero(foe).attack(hero).until_hit().stop();
        })
        .damaged(hero)
        .kind(Dk::Physical)
        .total();
    assert_eq!(dmg, 0);
}

#[test]
fn kraken_shell_strong_dispels_at_threshold_and_triggers_l20_anchor_smash() {
    let (mut s, [hero, foe]) = duel(
        me().level(20)
            .skills(&[(Ab::KRAKEN_SHELL, 4), (Ab::ANCHOR_SMASH, 4)])
            .talent(Talent::KrakenShellSmash),
        pudge_at(200),
    );
    s.hero(foe).control(hero, ControlKind::Stun, 5.s());
    assert!(s.view(hero).is_stunned());

    let foe_hp = s.view(foe).hp;
    // 600 post-MR Dagon 5 hero damage >= 450 cleanse threshold -> Strong Dispel stun + L20 Anchor Smash.
    s.hit_with_dagon(foe, hero);
    assert!(!s.view(hero).is_stunned() && s.view(foe).hp < foe_hp);
    s.expect_effect(foe, Ef::TIDEHUNTER_ANCHOR_SMASH);
}

#[test]
fn anchor_smash_deals_instant_physical_attack_and_reduces_base_damage() {
    let (mut s, [hero, foe]) = duel(me().level(10).learn(Ab::ANCHOR_SMASH, 4), pudge_at(250));
    assert_eq!(s.view(foe).attack_damage_min, 70);
    let hp0 = s.view(foe).hp;
    s.hero(hero)
        .cast(Ab::ANCHOR_SMASH)
        .until_effect(foe, Ef::TIDEHUNTER_ANCHOR_SMASH);
    assert!(s.view(foe).hp < hp0);
    assert_eq!(s.view(foe).attack_damage_min, 42); // -40% of 70

    // L10 talent increases reduction to -50% (35).
    s.hero(hero)
        .talent(Talent::AnchorSmashReduction)
        .refresh()
        .cast(Ab::ANCHOR_SMASH)
        .until_cast();
    assert_eq!(s.view(foe).attack_damage_min, 35);

    // Against BKB enemy: physical attack damage lands, debuff stays dormant.
    s.wait_for_effect_end(foe, Ef::TIDEHUNTER_ANCHOR_SMASH, 7.s());
    s.activate_bkb(foe);
    s.hero(hero).refresh();
    let (dmg_bkb, bkb_hp) = (s.view(foe).attack_damage_min, s.view(foe).hp);
    s.hero(hero).cast(Ab::ANCHOR_SMASH).until_damage_on(foe);
    assert!(s.view(foe).hp < bkb_hp);
    assert_eq!(s.view(foe).attack_damage_min, dmg_bkb);
}

#[test]
fn anchor_smash_l25_talent_damages_buildings_at_50_pct() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        me().level(25).learn(Ab::ANCHOR_SMASH, 4).passive(),
        pudge_at(3000),
    ])
    .immortal_structures(false)
    .build();
    // Locate a real Dire tier-1 tower on the Dota map (no backdoor protection on tier 1).
    let (tower_id, tower_pos) = s
        .view_of(hero)
        .units()
        .find(|u| {
            u.kind == UnitKind::Tower
                && u.team == Team::Dire
                && (u.statuses.bits & Sf::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire tier-1 tower");
    let tower = s.unit_handle(hero, tower_id);
    s.hero(hero).at(east(tower_pos, -180));

    let tower_hp = s.unit_view(tower).hp;
    s.hero(hero).cast(Ab::ANCHOR_SMASH).until_cast();
    s.advance(150.ms());
    assert_eq!(s.unit_view(tower).hp, tower_hp);

    s.hero(hero)
        .talent(Talent::AnchorSmashBuildings)
        .refresh()
        .cast(Ab::ANCHOR_SMASH)
        .until_damage_on(tower);
    assert!(s.unit_view(tower).hp < tower_hp);
}

#[test]
fn ravage_expanding_ring_stuns_hits_invisible_and_delays_damage() {
    let (mut s, [hero, foe, far_foe]) = arena_passive([
        me().level(25)
            .learn(Ab::RAVAGE, 3)
            .talent(Talent::RavageCooldown)
            .talent(Talent::RavageStun),
        pudge_at(200).item("item_invis_sword"),
        sven_at(900),
    ]);

    // Near foe turns invisible via Shadow Blade; Ravage must still hit invisible units.
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_until(1.s(), "near foe invisible", |s| s.view(foe).is_invisible());

    // The invisible foe's side sees what lands on him: all-vision lifts no invisibility.
    let log = s.measure(foe, |s| {
        s.hero(hero).cast(Ab::RAVAGE).until_cast();
        // L15 cooldown talent cuts 140s -> 125s.
        assert_eq!(s.view(hero).ability_cooldown_remaining(Ab::RAVAGE), 125.s());

        s.wait_status(foe, Sf::STUNNED);
        let t_near = s.game_time();
        assert!(!s.view(far_foe).is_stunned());

        s.wait_for_status(far_foe, Sf::STUNNED, 2.s());
        let delta = s.game_time() - t_near;
        assert!(
            delta >= 900.ms() && delta <= 1050.ms(),
            "ring delta {delta:?}"
        );

        // Delayed damage (0.533s knock-up) on both heroes: 455 Magical * 0.73 = 333 each.
        s.wait_for_damage_on(hero, far_foe, 1.5.s());
    });
    assert_eq!(log.damaged(foe).by(Ab::RAVAGE).total(), 333);
    assert_eq!(log.damaged(far_foe).by(Ab::RAVAGE).total(), 333);
}

#[test]
fn dead_in_the_water_shard_leashes_clamps_speed_and_anchor_is_destructible() {
    let (mut s, [hero, foe]) = arena_facing([me().level(12).shard().passive(), pudge_at(250)]);

    s.hero(hero)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    let anchor = s.wait_spawn(hero, "anchor unit", |u| {
        u.team == Team::Radiant
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(Ab::DEAD_IN_THE_WATER)))
    });
    let anchor_start = s.unit_view(anchor).pos;

    // Walk victim far away (> 350 chain length): speed clamps to 100 and anchor drags behind.
    s.hero(foe).move_to(arena_east(1200));
    s.advance(1.9.s());
    assert_eq!(s.view(foe).move_speed.to_int(), 100);
    assert!(s.unit_view(anchor).pos.x > anchor_start.x);

    // 4 hero attacks destroy the anchor and immediately remove the leash.
    s.hero(foe).item("item_moon_shard");
    for _ in 0..4 {
        if s.try_unit_view(anchor).is_none() {
            break;
        }
        s.hero(foe).attack(anchor).until_hit();
    }
    s.wait_gone(anchor);
    s.expect_no_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
}

#[test]
fn dead_in_the_water_projectile_is_disjointable() {
    let (mut s, [hero, foe]) = duel(
        me().level(12).shard(),
        pudge_at(320).item(Item::BLINK_DAGGER),
    );
    s.hero(hero)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_launched();
    let blink_to = east(s.view(foe).pos, 700);
    s.hero(foe)
        .use_item_on(Item::BLINK_DAGGER, blink_to)
        .until_cast();
    s.wait_for_no_projectiles(hero, 1.5.s());
    s.expect_no_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
}

#[test]
fn leviathans_catch_grants_stacks_on_even_levels_and_hero_kill_fish() {
    let (mut s, [hero, foe]) = duel(me().level(4), pudge_at(120));
    // Level 4 -> 2 even levels (2 and 4) -> 2 stacks (+4 attack range = 154).
    assert_eq!(s.view(hero).attack_range.to_int(), 154);

    // Killing nearby enemy hero spawns a fish that Tidehunter immediately eats (+1 stack -> 156).
    s.kill_credited(hero, foe);
    s.wait_until(1.s(), "foe dies and Tidehunter eats fish", |s| {
        !s.is_alive(foe) && s.view(hero).attack_range.to_int() == 156
    });
}

#[test]
fn scepter_gush_wave_reveals_enemies_in_fog() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(7).learn(Ab::GUSH, 4).scepter(), pudge_at(1950)])
            .with_fog()
            .build();
    assert!(s.entity_of(hero, foe).is_none());
    s.hero(hero)
        .cast_on(Ab::GUSH, arena_east(1950))
        .until_cast();
    s.wait_until(2.s(), "Scepter Gush reveals foe in fog", |s| {
        s.entity_of(hero, foe).is_some()
    });
}

#[test]
fn dead_in_the_water_anchor_and_fish_are_visible_without_true_sight_and_destructible_by_attack_order()
 {
    const {
        assert!(!dotaoss_core::DEAD_IN_THE_WATER_ANCHOR.hides);
        assert!(!dotaoss_core::DEAD_IN_THE_WATER_ANCHOR.neutral_ward_target);
        assert!(!dotaoss_core::LEVIATHANS_CATCH_FISH.hides);
        assert!(!dotaoss_core::LEVIATHANS_CATCH_FISH.neutral_ward_target);
    };
    let (mut s, [hero, foe]) = TestServer::arena([me().level(12).shard().passive(), pudge_at(220)])
        .with_fog()
        .build();

    s.hero(hero)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    let anchor = s.wait_spawn(foe, "enemy sees anchor without True Sight", |u| {
        u.team == Team::Radiant
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(Ab::DEAD_IN_THE_WATER)))
    });
    s.hero(foe).attack(anchor);
    s.wait_for_unit_gone(anchor, 8.s());
    s.expect_no_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
}

#[test]
fn kraken_shell_counts_player_damage_from_enemy_and_skips_barrier_neutral_ally_and_self() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(20).learn(Ab::KRAKEN_SHELL, 4),
        pudge_at(1500),
        Seat::rad(Hero::LION).east(1400),
    ]);

    // 1. Damage absorbed by a Shield Rune barrier does NOT trigger Kraken Shell cleanse.
    s.grant_rune(hero, RuneKind::Shield);
    assert!(s.view(hero).barrier_of_kind(BarrierKind::All) > 0);
    s.hero(foe).control(hero, ControlKind::Stun, 3.s());
    s.hero(foe).damage_on(hero, 500, Dk::Pure);
    assert!(s.view(hero).is_stunned());

    // 2. Neutral, ally, and self-damage do NOT cleanse Kraken Shell.
    let neutral = s.spawn_demo_neutral_at(hero, NeutralKind::Kobold, arena_east(150));
    s.unit(neutral).damage_on(hero, 500, Dk::Pure);
    assert!(s.view(hero).is_stunned());
    s.hero(ally).damage_on(hero, 500, Dk::Pure);
    assert!(s.view(hero).is_stunned());
    s.hero(hero).damage(500, Dk::Pure);
    assert!(s.view(hero).is_stunned());

    // 3. Real unblocked enemy hero damage >= 450 triggers Strong Dispel.
    s.hero(hero).refresh();
    s.hero(foe).control(hero, ControlKind::Stun, 3.s());
    let rem = s.view(hero).barrier_of_kind(BarrierKind::All);
    if rem > 0 {
        s.hero(ally).damage_on(hero, rem as u16, Dk::Pure);
    }
    s.hit_with_dagon(foe, hero);
    assert!(!s.view(hero).is_stunned());
}

#[test]
fn silver_edge_break_disables_kraken_shell_until_immunity_suppresses_it() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(7).learn(Ab::KRAKEN_SHELL, 4).passive(),
        sven_at(120).item("item_demon_edge").item("item_demon_edge"),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();

    let swing = |s: &mut TestServer| -> i32 {
        s.hero(hero).set_pools(100, 100);
        s.measure(hero, |s| {
            s.hero(foe).attack(hero).until_hit().stop();
        })
        .damaged(hero)
        .kind(Dk::Physical)
        .amounts()[0]
    };
    let blocked = swing(&mut s);
    s.apply_silver_edge_break(hero);
    let broken = swing(&mut s);
    assert!(broken > blocked + 40);

    // Activating BKB suppresses Silver Edge Break and restores Kraken Shell block.
    s.activate_bkb(hero);
    assert!(!s.view(hero).is_broken());
    let restored = swing(&mut s);
    // Both attacks subtract the same 75 block before positive armor, so their
    // difference cannot exceed Sven’s 2 damage roll spread.
    let difference = dotaoss_testkit::Interval::attack_difference(&s.view(foe));
    difference.assert_contains(blocked - restored, "independent attacks");
}

#[test]
fn anchor_smash_rolls_attack_crits_on_enemy_heroes() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().learn(Ab::ANCHOR_SMASH, 1).item(Item::DAEDALUS),
        pudge_at(150),
    ])
    .immortal_heroes(true)
    .wtf(true)
    .facing_each_other()
    .passive()
    .build();

    let damages: Vec<i32> = (0..30)
        .map(|_| {
            total_dmg(&mut s, hero, foe, |s| {
                s.hero(hero).cast(Ab::ANCHOR_SMASH).until_damage_on(foe);
            })
        })
        .collect();
    let (min_d, max_d) = (
        *damages.iter().min().unwrap(),
        *damages.iter().max().unwrap(),
    );
    // Daedalus crits deal 2.25x normal Anchor Smash damage.
    assert!(max_d >= min_d * 2, "min={min_d}, max={max_d}");
}

#[test]
fn anchor_smash_lifesteals_from_enemy_heroes() {
    let (mut s, [hero, foe]) = duel(
        me().learn(Ab::ANCHOR_SMASH, 1).item("item_satanic"),
        pudge_at(150),
    );
    s.hero(hero).set_pools(40, 100);
    let (tide0, foe0) = (s.view(hero).hp, s.view(foe).hp);
    s.hero(hero).cast(Ab::ANCHOR_SMASH).until_damage_on(foe);
    let (dealt, healed) = (foe0 - s.view(foe).hp, s.view(hero).hp - tide0);
    assert!(dealt > 0 && healed >= dealt / 5);
}

#[test]
fn tidehunter_eats_a_leviathans_catch_fish_250_units_away() {
    let (mut s, [tide, lion]) = arena_of([me().learn(Ab::GUSH, 1), dire(Hero::LION, 450)]);
    s.hero(tide)
        .cast_on(Ab::GUSH, lion)
        .until_effect(lion, Ef::TIDEHUNTER_GUSH);
    s.hero(tide).stop().at(arena_east(-150));
    let hp0 = s.view(tide).max_hp;
    s.hero(lion).set_pools(1, 100).damage(1000, Dk::Pure);
    s.wait_death(lion);
    let fish = s.wait_spawn(tide, "Leviathan's Catch fish", |u| {
        u.kind == UnitKind::WardCombat && u.team == Team::Radiant
    });
    let fish_pos = s.unit_view(fish).pos;
    // Outside 275 pickup radius -> still uneaten.
    s.hero(tide).at(east(fish_pos, -300)).stop();
    s.advance(68.ms());
    assert_eq!(s.view(tide).max_hp, hp0);
    // Within 275 pickup radius (250u) -> eaten for +5 max HP.
    s.hero(tide).at(east(fish_pos, -250)).stop();
    s.wait_until(0.5.s(), "fish eaten within 275u", |s| {
        s.view(tide).max_hp > hp0
    });
    assert_eq!(s.view(tide).max_hp - hp0, 5);
}

#[test]
fn dead_in_the_water_anchor_uses_742_quarter_pip_damage_for_illusions() {
    let (mut s, [tide, axe]) = arena_of([me().shard(), axe_at(250).item(Item::MANTA)]);
    s.hero(tide).hold();
    let ill = s.spawn_manta_illusions(axe)[0];
    s.hero(axe).hold();
    let real_pos = s.view(axe).pos;
    let axe_target = s
        .view_of(tide)
        .units()
        .find(|u| u.hero == Some(Hero::AXE) && u.pos == real_pos)
        .expect("real Axe visible to Tidehunter")
        .id;
    s.hero(tide).cast_on(Ab::DEAD_IN_THE_WATER, axe_target);
    let anchor = s.wait_spawn(axe, "Anchor spawns", |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.kind != UnitKind::Hero
            && dist_units(u.pos, real_pos) < 500
    });
    let init_hp = s.unit_view(anchor).hit_health.expect("anchor hit_health");
    let anchor_pos = s.unit_view(anchor).pos;
    s.unit(ill).at(east(anchor_pos, 80)).attack(anchor);
    s.wait_until(2.s(), "illusion hits anchor", |s| {
        s.unit_view(anchor).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s.unit_view(anchor).hit_health.unwrap();
    assert_eq!(init_hp.raw / (init_hp - after).raw, 16);
}

#[test]
fn tidehunter_kraken_shell_ignores_allied_hero_damage() {
    let (mut s, [tide, oracle, veno]) = arena_of([
        me().level(10).learn(Ab::KRAKEN_SHELL, 4).item("item_heart"),
        Seat::rad(Hero::ORACLE)
            .east(-180)
            .level(10)
            .learn(Ab::PURIFYING_FLAMES, 4),
        dire(Hero::VENOMANCER, 250).learn(Ab::VENOMOUS_GALE, 1),
    ]);
    let pos = s.view(tide).pos;
    s.hero(veno)
        .cast_on(Ab::VENOMOUS_GALE, pos)
        .until_effect(tide, Ef::VENOMANCER_VENOMOUS_GALE);
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, tide)
        .until_hit();
    s.hero(oracle)
        .refresh()
        .cast_on(Ab::PURIFYING_FLAMES, tide)
        .until_hit();
    s.expect_effect(tide, Ef::VENOMANCER_VENOMOUS_GALE);
}

/// H3-185 (M7): `tidehunter_dead_in_the_water` (Shard) leashes the target, blocking Blink.
#[test]
fn tidehunter_dead_in_the_water_leashes_target_and_blocks_blink() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [tide, am]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities().shard(),
        Seat::dire(Hero::ANTIMAGE)
            .at(east(RIVER, 250))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(25)
    .passive()
    .build();

    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, am)
        .until_effect(am, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    let pos0 = s.view(am).pos;
    s.hero(am)
        .try_cast_on(Ab::ANTIMAGE_BLINK, east(pos0, 800))
        .allow_rejected();
    s.advance(0.6.s());
    assert_eq!(s.view(am).pos, pos0);
}

#[test]
fn dead_in_the_water_is_reflected_by_lotus_orb() {
    let (mut s, [tide, axe]) = arena_passive([
        me().level(15).shard(),
        axe_at(300).level(15).item("item_lotus_orb"),
    ]);
    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, axe)
        .until_effect(axe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    s.wait_for_effect(tide, Ef::TIDEHUNTER_DEAD_IN_THE_WATER, 1.5.s());
}

#[test]
fn ravage_phases_during_lift_and_clears_phased_after_landing() {
    let (mut s, [tide, sven]) = arena_passive([me().level(6).learn(Ab::RAVAGE, 1), sven_at(130)]);
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    s.wait_effect(sven, Ef::TIDEHUNTER_RAVAGE);
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
    s.wait_for_effect_end(sven, Ef::TIDEHUNTER_RAVAGE, 1.s());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_false();
}

/// Dota 7.42a build 6997 phases victims while Ravage lifts them.
#[test]
fn dotaoss_bug_ravage_phases_victim_during_lift() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tidehunter, sven]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(6)
            .learn(Ab::RAVAGE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(tidehunter).cast(Ab::RAVAGE).until_cast();
    s.advance(200.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}
