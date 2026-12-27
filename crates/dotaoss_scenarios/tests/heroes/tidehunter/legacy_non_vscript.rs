//! Tidehunter engine/wire/fog/structure/anchor-unit checks outside the VScript oracle surface:
//! Anchor Smash L25L buildings, crits & lifesteal, Dead in the Water 4-hero / 16-illusion hits
//! & fog visibility, Scepter Gush fog vision, Kraken Shell formulas & barrier/neutral/ally/self
//! exclusions, Leviathan's Catch 250u fish pickup & range stacks, and Ability Draft pool.

use dotaoss_core::{NeutralKind, Talent};
use dotaoss_proto::{BarrierKind, RuneKind};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::TIDEHUNTER)
}

#[test]
fn tidehunter_anchor_smash_l25l_buildings_crits_lifesteal_and_ad_pool() {
    // L25L talent lets Anchor Smash damage buildings at 50%.
    let (mut s, [hero, _foe]) = TestServer::arena([
        me().level(25).learn(Ab::ANCHOR_SMASH, 4).passive(),
        pudge_at(3000),
    ])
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

    // Anchor Smash rolls Daedalus crits and lifesteals via Satanic.
    let (mut s2, [hero2, foe2]) = TestServer::arena([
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
            total_dmg(&mut s2, hero2, foe2, |s| {
                s.hero(hero2).cast(Ab::ANCHOR_SMASH).until_damage_on(foe2);
            })
        })
        .collect();
    assert!(*damages.iter().max().unwrap() >= *damages.iter().min().unwrap() * 2);

    let (mut s3, [hero3, foe3]) = duel(
        me().learn(Ab::ANCHOR_SMASH, 1).item("item_satanic"),
        pudge_at(150),
    );
    s3.hero(hero3).set_pools(40, 100);
    let (tide0, foe0) = (s3.view(hero3).hp, s3.view(foe3).hp);
    s3.hero(hero3).cast(Ab::ANCHOR_SMASH).until_damage_on(foe3);
    let (dealt, healed) = (foe0 - s3.view(foe3).hp, s3.view(hero3).hp - tide0);
    assert!(dealt > 0 && healed >= dealt / 5);

    let pool = dotaoss_core::draftable_kit(Hero::TIDEHUNTER).expect("tidehunter ad pool");
    assert_eq!(pool.basics, [Ab::GUSH, Ab::KRAKEN_SHELL, Ab::ANCHOR_SMASH]);
    assert_eq!(pool.ultimate, Ab::RAVAGE);
}

#[test]
fn tidehunter_dead_in_the_water_anchor_hits_fog_visibility_and_scepter_gush_fog() {
    const {
        assert!(!dotaoss_core::DEAD_IN_THE_WATER_ANCHOR.hides);
        assert!(!dotaoss_core::DEAD_IN_THE_WATER_ANCHOR.neutral_ward_target);
        assert!(!dotaoss_core::LEVIATHANS_CATCH_FISH.hides);
        assert!(!dotaoss_core::LEVIATHANS_CATCH_FISH.neutral_ward_target);
    };
    // Visible without True Sight and destructible in 4 hero attacks.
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

    // Illusion attacks deal 1/4 pip (16 hits to destroy).
    let (mut s2, [tide, axe]) = arena_of([me().shard(), axe_at(250).item(Item::MANTA)]);
    s2.hero(tide).hold();
    let ill = s2.spawn_manta_illusions(axe)[0];
    s2.hero(axe).hold();
    let real_pos = s2.view(axe).pos;
    let axe_target = s2
        .view_of(tide)
        .units()
        .find(|u| u.hero == Some(Hero::AXE) && u.pos == real_pos)
        .expect("real Axe visible")
        .id;
    s2.hero(tide).cast_on(Ab::DEAD_IN_THE_WATER, axe_target);
    let anchor2 = s2.wait_spawn(axe, "Anchor spawns", |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.kind != UnitKind::Hero
            && dist_units(u.pos, real_pos) < 500
    });
    let init_hp = s2.unit_view(anchor2).hit_health.expect("anchor hit_health");
    let anchor_pos = s2.unit_view(anchor2).pos;
    s2.unit(ill).at(east(anchor_pos, 80)).attack(anchor2);
    s2.wait_until(2.s(), "illusion hits anchor", |s| {
        s.unit_view(anchor2).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s2.unit_view(anchor2).hit_health.unwrap();
    assert_eq!(init_hp.raw / (init_hp - after).raw, 16);

    // Scepter Gush wave reveals enemies in fog.
    let (mut s3, [hero3, foe3]) =
        TestServer::arena([me().level(7).learn(Ab::GUSH, 4).scepter(), pudge_at(1950)])
            .with_fog()
            .build();
    assert!(s3.entity_of(hero3, foe3).is_none());
    s3.hero(hero3)
        .cast_on(Ab::GUSH, arena_east(1950))
        .until_cast();
    s3.wait_until(2.s(), "Scepter Gush reveals foe in fog", |s| {
        s.entity_of(hero3, foe3).is_some()
    });
}

#[test]
fn tidehunter_kraken_shell_formula_exclusions_and_fish_250u_pickup() {
    assert_eq!(dotaoss_core::kraken_shell_block(3, false, false, 0), 75);
    assert_eq!(dotaoss_core::kraken_shell_block(3, false, true, 0), 37);
    assert_eq!(dotaoss_core::kraken_shell_block(3, true, false, 0), 150);

    // Barrier, neutral, ally, and self-damage do NOT trigger Kraken Shell cleanse.
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(20).learn(Ab::KRAKEN_SHELL, 4),
        pudge_at(1500),
        Seat::rad(Hero::LION).east(1400),
    ]);
    s.grant_rune(hero, RuneKind::Shield);
    assert!(s.view(hero).barrier_of_kind(BarrierKind::All) > 0);
    s.hero(foe).control(hero, ControlKind::Stun, 3.s());
    s.hero(foe).damage_on(hero, 500, Dk::Pure);
    assert!(s.view(hero).is_stunned());
    let neutral = s.spawn_demo_neutral_at(hero, NeutralKind::Kobold, arena_east(150));
    s.unit(neutral).damage_on(hero, 500, Dk::Pure);
    assert!(s.view(hero).is_stunned());
    s.hero(ally).damage_on(hero, 500, Dk::Pure);
    assert!(s.view(hero).is_stunned());
    s.hero(hero).damage(500, Dk::Pure);
    assert!(s.view(hero).is_stunned());

    // Allied Oracle Purifying Flames does NOT cleanse Kraken Shell.
    let (mut s2, [tide, oracle, veno]) = arena_of([
        me().level(10).learn(Ab::KRAKEN_SHELL, 4).item("item_heart"),
        Seat::rad(Hero::ORACLE)
            .east(-180)
            .level(10)
            .learn(Ab::PURIFYING_FLAMES, 4),
        dire(Hero::VENOMANCER, 250).learn(Ab::VENOMOUS_GALE, 1),
    ]);
    let pos = s2.view(tide).pos;
    s2.hero(veno)
        .cast_on(Ab::VENOMOUS_GALE, pos)
        .until_effect(tide, Ef::VENOMANCER_VENOMOUS_GALE);
    s2.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, tide)
        .until_hit();
    s2.hero(oracle)
        .refresh()
        .cast_on(Ab::PURIFYING_FLAMES, tide)
        .until_hit();
    s2.expect_effect(tide, Ef::VENOMANCER_VENOMOUS_GALE);

    // Leviathan's Catch fish pickup radius: uneaten at 300u, eaten at 250u (+5 max HP, +2 range).
    let (mut s3, [tide3, lion]) =
        arena_of([me().level(4).learn(Ab::GUSH, 1), dire(Hero::LION, 450)]);
    assert_eq!(s3.view(tide3).attack_range.to_int(), 154);
    s3.hero(tide3)
        .cast_on(Ab::GUSH, lion)
        .until_effect(lion, Ef::TIDEHUNTER_GUSH);
    s3.hero(tide3).stop().at(arena_east(-150));
    let hp0 = s3.view(tide3).max_hp;
    s3.hero(lion).set_pools(1, 100).damage(1000, Dk::Pure);
    s3.wait_death(lion);
    let fish = s3.wait_spawn(tide3, "Leviathan's Catch fish", |u| {
        u.kind == UnitKind::WardCombat && u.team == Team::Radiant
    });
    let fish_pos = s3.unit_view(fish).pos;
    s3.hero(tide3).at(east(fish_pos, -300)).stop();
    s3.advance(68.ms());
    assert_eq!(s3.view(tide3).max_hp, hp0);
    s3.hero(tide3).at(east(fish_pos, -250)).stop();
    s3.wait_until(0.5.s(), "fish eaten within 275u", |s| {
        s.view(tide3).max_hp > hp0
    });
    assert_eq!(s3.view(tide3).max_hp - hp0, 5);
    assert_eq!(s3.view(tide3).attack_range.to_int(), 156);

    // Kraken Shell Strong Dispel at >=450 threshold triggers L20R 50% Anchor Smash (requires player-owned attacker on live Dota).
    let (mut s4, [tide4, foe4]) = duel(
        me().level(20)
            .skills(&[(Ab::KRAKEN_SHELL, 4), (Ab::ANCHOR_SMASH, 4)])
            .talent(Talent::KrakenShellSmash),
        pudge_at(200),
    );
    s4.hero(foe4).control(tide4, ControlKind::Stun, 5.s());
    assert!(s4.view(tide4).is_stunned());
    let foe4_hp = s4.view(foe4).hp;
    s4.hit_with_dagon(foe4, tide4);
    assert!(!s4.view(tide4).is_stunned() && s4.view(foe4).hp < foe4_hp);
    s4.expect_effect(foe4, Ef::TIDEHUNTER_ANCHOR_SMASH);

    // Aegis pop does NOT spawn a Leviathan's Catch fish (requires player-owned victim on live Dota).
    let (mut s5, [tide5, aeg]) = duel(
        me().level(10).item("item_dagon_5"),
        dire(Hero::LION, 150).item("item_aegis"),
    );
    s5.advance(100.ms());
    let hp_pre = s5.view(tide5).max_hp;
    s5.hero(aeg).set_vitals(Some(10), None);
    s5.hero(tide5).use_item_on("item_dagon_5", aeg).until_cast();
    s5.advance(400.ms());
    assert_eq!(s5.view(tide5).max_hp, hp_pre);
}
