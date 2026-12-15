//! Black-box causal end-to-end tests for Hoodwink (`npc_dota_hero_hoodwink`, Dota 7.42a).

use dotaoss_core::item_by_key;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ModifierSpec, Order, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn hw_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::HOODWINK).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .passive()
    .build()
}

fn plant_acorn_tree(s: &mut TestServer, hw: SeatHandle, pos: Vec2) {
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, pos)
        .until_cast();
    s.wait_until(1.s(), "Acorn plants tree", |s| {
        !s.spectator().current().unwrap().planted_trees.is_empty()
    });
}

#[test]
fn hoodwink_l1_stats_and_mistwoods_wayfarer_redirects_scaling_with_level() {
    let (s, [hw, _]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK),
        Seat::dire(HeroId::PUDGE).east(200),
    ])
    .build();
    let st = s.view(hw);
    assert_eq!(
        (
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence
        ),
        (
            Fixed::from_int(16),
            Fixed::from_int(22),
            Fixed::from_int(21)
        )
    );
    assert_eq!(
        (st.max_hp, st.max_mana, st.move_speed),
        (520, 327, Fixed::from_int(315))
    );
    assert_eq!(st.ability_level(Ab::HOODWINK_MISTWOODS_WAYFARER), Some(1));

    // Mistwoods Wayfarer redirects attacks onto nearby non-Acorn trees (11% at L1 vs 35% at L25).
    let count_redirects = |lvl: u8| {
        let (mut s, [hw, np, foe]) = TestServer::arena([
            Seat::rad(HeroId::HOODWINK).level(lvl).passive(),
            Seat::rad(HeroId::FURION)
                .east(-300)
                .level(7)
                .learn(Ab::SPROUT, 4)
                .passive(),
            Seat::dire(HeroId::PUDGE)
                .east(120)
                .item("item_monkey_king_bar")
                .items(["item_hyperstone"; 3]),
        ])
        .with_spectator()
        .build();
        s.hero(foe).root_self(60.s());
        let mut redirects = 0u32;
        for _ in 0..40 {
            if s.spectator().current().unwrap().planted_trees.is_empty() {
                s.hero(np)
                    .refresh()
                    .cast_on(Ab::SPROUT, ARENA_WEST)
                    .until_cast();
                s.wait_until(1.s(), "Sprout plants trees", |s| {
                    !s.spectator().current().unwrap().planted_trees.is_empty()
                });
            }
            s.hero(hw).set_pools(100, 100);
            let mark = s.checkpoint();
            s.hero(foe).attack(hw);
            s.wait_until(2.s(), "attack launches", |s| {
                s.events_for(foe).since(mark).attack_launched().any()
            });
            s.hero(foe).stop();
            s.advance(100.ms());
            if s.events_for(hw)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::TreeFelled { .. }))
            {
                redirects += 1;
            }
        }
        redirects
    };
    let (r_l1, r_l25) = (count_redirects(1), count_redirects(25));
    assert!(r_l25 > 0 && r_l25 > r_l1, "L1={r_l1}, L25={r_l25}");
}

#[test]
fn hoodwink_acorn_shot_point_and_alt_cast_plant_tree_and_bounce() {
    let (mut s, [hw, foe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(7)
            .learn(Ab::HOODWINK_ACORN_SHOT, 4),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .with_spectator()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(hw, Team::Dire, arena_east(470));
    s.unit(creep).root_self(20.s()).disarm_self(20.s());

    let plant_pos = arena_east(250);
    let (foe_hp0, creep_hp0) = (s.view(foe).hp, s.unit_view(creep).hp);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, plant_pos)
        .until_cast();
    s.advance(1.2.s());
    assert!(
        s.spectator()
            .current()
            .unwrap()
            .planted_trees
            .iter()
            .any(|t| t.within(plant_pos, Fixed::from_int(64)))
    );
    assert!(s.view(foe).hp < foe_hp0 || s.unit_view(creep).hp < creep_hp0);

    // Alt-cast unit-target Acorn Shot plants a tree at target's position.
    let (mut s2, [hw2, foe2]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK).learn(Ab::HOODWINK_ACORN_SHOT, 1),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .with_spectator()
    .passive()
    .build();
    let at = s2.view(foe2).pos;
    s2.hero(hw2).toggle_auto(Ab::HOODWINK_ACORN_SHOT);
    s2.advance(50.ms());
    s2.hero(hw2)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe2)
        .until_cast();
    s2.advance(0.5.s());
    assert!(
        s2.spectator()
            .current()
            .unwrap()
            .planted_trees
            .iter()
            .any(|t| t.within(at, Fixed::from_int(64)))
    );
}

#[test]
fn hoodwink_acorn_shot_bounces_skip_invisible_enemies() {
    for invisible in [false, true] {
        let (mut s, [hw, foe]) = TestServer::arena([
            Seat::rad(HeroId::HOODWINK)
                .level(7)
                .learn(Ab::HOODWINK_ACORN_SHOT, 4),
            Seat::dire(HeroId::PUDGE)
                .east(350)
                .item(ItemId::SHADOW_BLADE),
        ])
        .with_fog()
        .passive()
        .build();
        if invisible {
            s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
            s.advance(0.5.s());
        }
        let hp0 = s.view(foe).hp;
        s.hero(hw)
            .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(250))
            .until_cast();
        s.advance(1.2.s());
        assert_eq!(s.view(foe).hp < hp0, !invisible, "invisible={invisible}");
    }
}

#[test]
fn hoodwink_bushwhack_traps_releases_on_tree_fell_and_respects_bkb() {
    let (mut s, [hw, lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(7)
            .skills(&[(Ab::HOODWINK_ACORN_SHOT, 1), (Ab::HOODWINK_BUSHWHACK, 4)]),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .level(7)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .with_spectator()
    .passive()
    .build();
    let tree_spot = arena_east(450);
    plant_acorn_tree(&mut s, hw, tree_spot);
    let hp0 = s.view(foe).hp;
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(0.6.s());
    assert!(s.view(foe).hp < hp0);

    // Felling the bound tree via LSA releases Bushwhack immediately.
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, tree_spot)
        .until_cast();
    s.wait_until(1.2.s(), "LSA fells tree", |s| {
        s.spectator().current().unwrap().planted_trees.is_empty()
    });
    s.advance(100.ms());
    s.expect_no_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);

    // After LSA stun ends, replant tree + BKB: mitigated Magical damage without trap.
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(hw).refresh();
    plant_acorn_tree(&mut s, hw, tree_spot);
    s.activate_bkb(foe);
    let hp_bkb0 = s.view(foe).hp;
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_cast();
    s.advance(0.8.s());
    s.expect_no_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    assert!(s.view(foe).hp < hp_bkb0);
}

#[test]
fn hoodwink_bushwhack_exact_rank_beats_and_status_resist() {
    let run_creep_bushwhack = |rank: u8, half_sr: bool| {
        let (mut s, [hw, _]) = TestServer::arena([
            Seat::rad(HeroId::HOODWINK)
                .level(7)
                .skills(&[(Ab::HOODWINK_ACORN_SHOT, 1), (Ab::HOODWINK_BUSHWHACK, rank)]),
            Seat::dire(HeroId::PUDGE).east(2500),
        ])
        .with_spectator()
        .passive()
        .build();
        let aim = arena_east(400);
        plant_acorn_tree(&mut s, hw, aim + Vec2::from_ints(120, 0));
        let creep = s.spawn_demo_melee_creep(hw, Team::Dire, aim);
        s.unit(creep).root_self(25.s()).disarm_self(25.s());
        let mut spec = ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        };
        if half_sr {
            spec.status_resist = 5_000;
        }
        s.hero(hw).apply_modifier(creep, spec, 25.s());
        let mark = s.checkpoint();
        s.hero(hw)
            .cast_on(Ab::HOODWINK_BUSHWHACK, aim)
            .until_effect(creep, Ef::HOODWINK_BUSHWHACK_TRAP);
        let ticks_total = s
            .unit_view(creep)
            .effect(Ef::HOODWINK_BUSHWHACK_TRAP)
            .unwrap()
            .ticks_total
            .unwrap();
        s.advance(3.s());
        s.expect_no_effect(creep, Ef::HOODWINK_BUSHWHACK_TRAP);
        let reports = s
            .events_for(hw)
            .since(mark)
            .damaged_unit(creep.id())
            .by_ability(Ab::HOODWINK_BUSHWHACK)
            .amounts();
        (ticks_total, reports)
    };

    for (rank, expected) in [
        (1u8, &[20, 20, 20, 20, 13][..]),
        (2, &[34, 34, 34, 34, 34, 12]),
        (3, &[45; 6]),
        (4, &[54, 54, 54, 54, 54, 54, 36]),
    ] {
        assert_eq!(run_creep_bushwhack(rank, false).1, expected, "rank {rank}");
    }
    assert_eq!(
        run_creep_bushwhack(4, true).0.count(),
        run_creep_bushwhack(4, false).0.count() / 2
    );
    assert_eq!(run_creep_bushwhack(1, true).1, [20, 20, 7]);
}

#[test]
fn hoodwink_scurry_scepter_decoy_and_shard_hunters_boomerang() {
    let (mut s, [hw, foe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .skills(&[
                (Ab::HOODWINK_ACORN_SHOT, 1),
                (Ab::HOODWINK_BUSHWHACK, 4),
                (Ab::HOODWINK_SCURRY, 4),
                (Ab::HOODWINK_SHARPSHOOTER, 3),
            ])
            .scepter()
            .shard()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .build();
    s.hero(foe).root_self(30.s());

    // Scurry L4: +32% MS + PHASED.
    let ms0 = s.view(hw).move_speed;
    s.hero(hw)
        .cast(Ab::HOODWINK_SCURRY)
        .until_effect(hw, Ef::HOODWINK_SCURRY_ACTIVE);
    assert_eq!(s.view(hw).move_speed, ms0.mul_ratio(132, 100));
    s.expect_status(hw, StatusFlags::PHASED);

    // Scepter Decoy: invis breaks on attack; enemy attacking decoy detonates -> Bushwhack trap.
    s.hero(hw)
        .cast(Ab::HOODWINK_DECOY)
        .until_effect(hw, Ef::HOODWINK_DECOY_INVIS);
    let decoy = s.illusions_on_team(hw, Team::Radiant)[0];
    s.hero(hw).attack(foe).until_hit();
    s.hero(hw).stop();
    s.expect_no_effect(hw, Ef::HOODWINK_DECOY_INVIS);

    s.unit(decoy).root_self(10.s()).at(arena_east(280));
    let decoy_wire = s
        .require_unit(foe, |u| {
            u.team == Team::Radiant && u.pos.within(arena_east(280), Fixed::from_int(32))
        })
        .id();
    s.hero(foe).order(Order::Attack {
        target: Target::Unit(decoy_wire),
    });
    s.wait_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.hero(foe).stop();
    assert!(s.illusions_on_team(hw, Team::Radiant).is_empty());

    // Shard Hunter's Boomerang: +15% spell amp taken.
    s.wait_effect_end(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.hero(foe).disarm_self(20.s()).set_pools(100, 100);
    let dagon_base = s
        .measure(hw, |s| {
            s.hero(hw).use_item_on(ItemId::DAGON, foe).until_cast();
            s.advance(50.ms());
        })
        .damaged(foe)
        .by_item(ItemId::DAGON)
        .total();
    assert_eq!(dagon_base, 292);

    let foe_hp0 = s.view(foe).hp;
    s.hero(hw)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, arena_east(350))
        .until_effect(foe, Ef::HOODWINK_BOOMERANG_MARK);
    assert!(s.view(foe).hp < foe_hp0);
    let dagon_marked = s
        .measure(hw, |s| {
            s.hero(hw)
                .refresh()
                .use_item_on(ItemId::DAGON, foe)
                .until_cast();
            s.advance(50.ms());
        })
        .damaged(foe)
        .by_item(ItemId::DAGON)
        .total();
    assert!(dagon_marked > dagon_base + 30);
}

#[test]
fn hoodwink_decoy_skips_invisible_or_unlearned_sharpshooter() {
    // 1. Invisible enemy in fog -> Decoy fires no Sharpshooter bolt.
    let (mut s1, [hw1, foe1]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s1.hero(foe1).use_item(ItemId::SHADOW_BLADE).until_cast();
    s1.advance(0.5.s());
    let hp1_0 = s1.view(foe1).hp;
    s1.hero(hw1).cast(Ab::HOODWINK_DECOY).until_cast();
    s1.advance(4.5.s());
    assert_eq!(s1.view(foe1).hp, hp1_0);

    // 2. Unlearned Sharpshooter -> Decoy fires no bolt.
    let (mut s2, [hw2, foe2]) = hw_duel(
        5,
        &[(Ab::HOODWINK_ACORN_SHOT, 2), (Ab::HOODWINK_BUSHWHACK, 2)],
        HeroId::PUDGE,
        400,
    );
    s2.hero(hw2).scepter();
    let hp2_0 = s2.view(foe2).hp;
    s2.hero(hw2).cast(Ab::HOODWINK_DECOY).until_cast();
    s2.advance(4.5.s());
    assert_eq!(s2.view(foe2).hp, hp2_0);
}

#[test]
fn hoodwink_decoy_bolt_survives_despawn_and_uses_hoodwink_spell_amp() {
    let decoy_bolt_dmg = |with_kaya: bool| {
        let (mut s, [hw, foe]) =
            hw_duel(18, &[(Ab::HOODWINK_SHARPSHOOTER, 3)], HeroId::PUDGE, 1400);
        s.hero(hw).scepter();
        if with_kaya {
            s.hero(hw).item(ItemId::KAYA_AND_SANGE);
        }
        s.measure(hw, |s| {
            s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
            let decoy = s.illusions_on_team(hw, Team::Radiant)[0];
            s.wait_effect(decoy, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
            s.wait_for_effect_end(decoy, Ef::HOODWINK_SHARPSHOOTER_WINDUP, 6.s());
            s.hero(hw).destroy(decoy);
            s.advance(1.2.s());
        })
        .damaged(foe)
        .by_ability(Ab::HOODWINK_SHARPSHOOTER)
        .total()
    };
    let (plain, amped) = (decoy_bolt_dmg(false), decoy_bolt_dmg(true));
    assert!(
        plain > 400 && amped > plain + 30,
        "plain={plain}, amped={amped}"
    );
}

#[test]
fn hoodwink_sharpshooter_release_slot_l20_vision_and_rooted_no_recoil() {
    let (mut s, [hw, foe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(20)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 3)
            .talent(TalentSlot(5)),
        Seat::dire(HeroId::PUDGE).east(1900),
    ])
    .with_fog()
    .passive()
    .build();
    assert!(
        !s.view(hw)
            .ability_bar()
            .contains(&Ab::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    let from = s.view(hw).pos;
    s.hero(hw)
        .root_self(5.s())
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(1900))
        .until_cast();
    s.advance(100.ms());
    assert!(
        s.view(hw)
            .ability_bar()
            .contains(&Ab::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    assert!(
        s.can_see(hw, foe),
        "L20R charge sights reveal along aim line"
    );
    s.hero(hw)
        .cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE)
        .until_cast();
    s.advance(200.ms());
    assert!(
        !s.view(hw)
            .ability_bar()
            .contains(&Ab::HOODWINK_SHARPSHOOTER_RELEASE)
    );
    assert_eq!(s.view(hw).pos, from, "rooted Sharpshooter must not recoil");
}

#[test]
fn hoodwink_sharpshooter_pierces_creeps_breaks_and_recoils() {
    let (mut s, [hw, foe]) = hw_duel(18, &[(Ab::HOODWINK_SHARPSHOOTER, 3)], HeroId::PUDGE, 500);
    let creep = s.spawn_demo_melee_creep(hw, Team::Dire, arena_east(240));
    s.unit(creep).root_self(20.s()).disarm_self(20.s());

    let (pos0, hp0) = (s.view(hw).pos, s.view(foe).hp);
    let creep_dmg = s
        .measure(hw, |s| {
            s.hero(hw)
                .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(500))
                .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
            s.advance(2.s());
            s.hero(hw)
                .cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE)
                .until_cast();
            s.expect_no_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
            s.advance(1.s());
        })
        .damaged_unit(creep.id())
        .by_ability(Ab::HOODWINK_SHARPSHOOTER)
        .total();
    assert!(s.view(foe).hp < hp0 - 400);
    s.expect_effect(foe, Ef::HOODWINK_SHARPSHOOTER_DEBUFF);
    s.expect_status(foe, StatusFlags::BROKEN);
    s.expect_status(creep, StatusFlags::BROKEN);
    // Release adds one order frame. Power rises linearly from 200 to 1000 per mille in 3s, creeps take half.
    assert_eq!(
        creep_dmg,
        1200 * (200 + 800 * (2 * 30 + 1) / (3 * 30)) / 1000 / 2
    );
    assert!(s.view(hw).pos.x < pos0.x - Fixed::from_int(200));
}

#[test]
fn hoodwink_decoy_does_not_counter_trigger_on_shivas_guard_area_damage() {
    let (mut s, [hw, lina]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .max_abilities()
            .scepter()
            .item("item_heavens_halberd")
            .refresh(),
        Seat::dire(HeroId::LINA).east(450).item("item_shivas_guard"),
    ])
    .build();
    s.hero(hw)
        .use_item_on("item_heavens_halberd", lina)
        .until_completed();
    s.expect_status(lina, StatusFlags::DISARMED);
    s.hero(hw).cast(Ab::HOODWINK_DECOY);
    let decoy = s.wait_spawn(hw, "Decoy illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    let hp0 = s.unit_view(decoy).hp;
    let shivas = item_by_key("item_shivas_guard").expect("shivas");
    let dmg = s
        .measure(hw, |s| {
            let m = s.checkpoint();
            s.hero(lina).use_item("item_shivas_guard");
            s.wait_until(2.s(), "Shiva's damages Decoy", |s| {
                s.events_for(hw)
                    .since(m)
                    .damaged_unit(decoy.id())
                    .by(Inflictor::Item(shivas))
                    .positive()
                    .any()
            });
        })
        .damaged_unit(decoy.id())
        .by(Inflictor::Item(shivas))
        .amounts()[0];
    assert!(dmg < hp0 && s.try_unit_view(decoy).is_some());
}

#[test]
fn hoodwink_bushwhack_ignores_enemies_invisible_from_shadow_blade() {
    let center = arena_offset(250, 0);
    let (mut s, [hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .at(center + Vec2::from_ints(0, -230))
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(center + Vec2::from_ints(0, -100))
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s.plant_tree(hw, center);
    s.hero(axe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_status(axe, StatusFlags::INVISIBLE);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, center)
        .until_cast();
    s.advance(1.s());
    s.expect_status(axe, StatusFlags::INVISIBLE);
    s.expect_no_status(axe, StatusFlags::STUNNED);
}

#[test]
fn hoodwink_bushwhack_pulls_each_enemy_to_its_nearest_tree() {
    let center = arena_offset(250, 0);
    let (west, east) = (
        center + Vec2::from_ints(-95, 0),
        center + Vec2::from_ints(175, 0),
    );
    let (mut s, [hw, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .at(center + Vec2::from_ints(0, -230))
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE).at(west + Vec2::from_ints(0, -100)),
        Seat::dire(HeroId::SVEN).at(east + Vec2::from_ints(0, -100)),
    ])
    .passive()
    .build();
    s.plant_tree(hw, west);
    s.plant_tree(hw, east);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, center)
        .until_cast();
    s.wait_status(axe, StatusFlags::STUNNED);
    s.wait_status(sven, StatusFlags::STUNNED);
    let sven_pos = s.view(sven).pos;
    assert!(sven_pos.distance_squared(east) < sven_pos.distance_squared(west));
}

#[test]
fn hoodwink_decoy_aims_and_fires_sharpshooter_without_player_input() {
    let (mut s, [hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).at(arena_offset(650, 0)),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    s.wait_until(5.5.s(), "Decoy fires Sharpshooter at Axe", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(Ab::HOODWINK_SHARPSHOOTER)
            .any()
    });
}

#[test]
fn hoodwink_mistwoods_wayfarer_does_not_target_acorn_or_bushwhack_tree() {
    let (mut s, [hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(30)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1)
            .items([ItemId::HEART; 5]),
        Seat::dire(HeroId::AXE)
            .east(900)
            .items(["item_moon_shard"; 4]),
    ])
    .build();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_offset(0, 120))
        .until_cast();
    s.wait_until(1.s(), "Acorn tree planted", |s| {
        !s.view_of(hw).planted_trees.is_empty()
    });
    s.hero(axe).at(arena_east(120)).attack(hw);
    s.advance(10.s());
    assert!(!s.view_of(hw).planted_trees.is_empty());
}

#[test]
fn hoodwink_sharpshooter_stops_on_spirit_bear_for_full_damage() {
    let (mut s, [hw, ld]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(6)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 1),
        Seat::dire(HeroId::LONE_DRUID).east(350),
    ])
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bpos = s.unit_view(bear).pos;
    let druid_pos = Vec2::from_ints(
        2 * bpos.x.to_int() - ARENA_WEST.x.to_int(),
        2 * bpos.y.to_int() - ARENA_WEST.y.to_int(),
    );
    s.hero(ld).at(druid_pos).stop();
    s.unit(bear).stop();
    s.advance(150.ms());

    let (bear_hp0, druid_hp0) = (s.unit_view(bear).hp, s.view(ld).hp);
    let mark = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, druid_pos)
        .until_cast();
    s.advance(6.s());
    assert!(bear_hp0 - s.unit_view(bear).hp >= 350);
    s.expect_no_damage(ld, mark, ld);
    assert!(s.view(ld).hp >= druid_hp0);
}

#[test]
#[allow(clippy::float_arithmetic)]
fn hoodwink_acorn_shot_bonus_damage_is_not_reduced_by_base_damage_pct() {
    let (mut s, [hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK).level(15).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(15).max_abilities(),
    ])
    .passive()
    .build();

    let atk = f64::from(s.view(hw).attack_damage);
    let armor = f64::from(s.view(axe).armor.raw) / 65536.0;
    let mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let expected_dota = (0.8 * atk + 180.0) * mult;
    let midpoint = (expected_dota + 0.8 * (atk + 180.0) * mult) * 0.5;

    let dmg = s
        .measure(axe, |s| {
            s.hero(hw)
                .cast_on(Ab::HOODWINK_ACORN_SHOT, axe)
                .until_damage_on(axe);
        })
        .damaged(axe)
        .kind(DamageKind::Physical)
        .amounts()[0];
    assert!(
        f64::from(dmg) > midpoint,
        "Acorn Shot Lv4 must deal ~{expected_dota:.1}, got {dmg}"
    );
}

#[test]
fn hoodwink_sharpshooter_sets_disarmed_phased_not_rooted() {
    let (mut s, [hood, _foe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 3),
        Seat::dire(HeroId::AXE).east(500).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(hood)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(500));
    s.advance(0.5.s());

    s.observe(hood).disarmed.assert_true();
    s.observe(hood).phased.assert_true();
    s.observe(hood).rooted.assert_false();
}

/// Dota 7.42a build 6997 phases an enemy while Bushwhack holds it.
#[test]
fn dotaoss_bug_bushwhack_phases_trapped_enemy() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [hoodwink, pudge]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(8)
            .learn(Ab::HOODWINK_BUSHWHACK, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(260).passive(),
    ])
    .build();
    s.plant_tree(hoodwink, arena_east(310));
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(260))
        .until_effect(pudge, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(400.ms());
    s.observe(pudge).phased.assert_true();
}

/// Dota 7.42a build 6997 leaves Hunter's Boomerang ready when Hoodwink issues a unit cast on herself.
#[test]
fn dotaoss_bug_hunters_boomerang_rejects_the_caster_as_a_unit_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [hoodwink]) =
        TestServer::arena([Seat::rad(HeroId::HOODWINK).shard().passive()]).build();
    s.hero(hoodwink)
        .try_cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, hoodwink)
        .allow_rejected();
    s.advance(550.ms());
    s.observe(hoodwink)
        .ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .cooldown
        .assert_eq(0.s());
}

/// Dota 7.42a build 6997 preserves Scurry's second charge on an immediate repeat cast.
#[test]
fn dotaoss_bug_scurry_preserves_the_second_charge_on_an_immediate_recast() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [hoodwink]) = TestServer::arena([Seat::rad(HeroId::HOODWINK)
        .level(7)
        .learn(Ab::HOODWINK_SCURRY, 4)
        .passive()])
    .build();
    s.hero(hoodwink).cast(Ab::HOODWINK_SCURRY).until_cast();
    s.advance(100.ms());
    s.hero(hoodwink)
        .try_cast(Ab::HOODWINK_SCURRY)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hoodwink)
        .ability(Ab::HOODWINK_SCURRY)
        .charges
        .assert_eq(1);
}

/// Dota 7.42a build 6997 keeps Hoodwink phased during Sharpshooter's recoil after the disarm ends.
#[test]
fn dotaoss_bug_sharpshooter_phases_hoodwink_during_recoil() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [hoodwink]) = TestServer::arena([Seat::rad(HeroId::HOODWINK)
        .level(6)
        .learn(Ab::HOODWINK_SHARPSHOOTER, 1)
        .passive()])
    .build();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(500))
        .until_cast();
    s.observe(hoodwink).disarmed.assert_true();
    s.hero(hoodwink)
        .try_cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE)
        .allow_rejected();
    s.advance(166.ms());
    let recoil = s.observe(hoodwink);
    recoil.disarmed.assert_false();
    recoil.phased.assert_true();
}
