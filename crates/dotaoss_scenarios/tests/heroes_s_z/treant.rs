//! Protocol-only causal E2E tests for Treant Protector (`npc_dota_hero_treant`, Dota 7.42a).

use crate::common::*;
use dotaoss_core::NeutralKind;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::TREANT)
}

#[test]
fn guise_walks_through_trees_after_damage_and_cools_down_on_attack() {
    let (mut s, [hero, foe]) = arena_facing([me(), pudge_at(130).passive()]);

    // Plant tree within Nature's Guise radius -> passive speed boost (308 MS), not yet invisible.
    s.plant_tree(hero, arena_offset(0, 80));
    s.wait_until(0.5.s(), "Guise MS boost active", |s| {
        s.view(hero).move_speed.to_int() == 308
    });
    assert!(!s.view(hero).is_invisible());

    // Casting Nature's Guise turns Treant invisible; hero AoE damage preserves invisibility.
    s.hero(hero).cast(Ab::NATURES_GUISE).until_cast();
    assert!(s.view(hero).is_invisible());
    s.hero(foe)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_cast();
    s.wait_for_damage_on(hero, hero, 1.s());
    assert!(s.view(hero).is_invisible());

    // Attacking foe breaks invisibility and puts Nature's Guise on its 35s attack cooldown.
    s.hero(hero).attack(foe).until_hit();
    assert!(!s.view(hero).is_invisible());
    assert!(s.view(hero).ability_cooldown_remaining(Ab::NATURES_GUISE) >= 34.s());
}

#[test]
fn guise_ignores_grasp_vines_and_lingers_one_second_outside_trees() {
    let (mut s, [hero, _foe]) = duel(me().level(18).learn(Ab::NATURES_GRASP, 4), pudge_at(1500));
    // Dota 7.42a build 6997: Nature's Grasp vines on bare ground do not enable Nature's Guise.
    s.hero(hero)
        .cast_on(Ab::NATURES_GRASP, arena_east(450))
        .until_cast();
    s.advance(0.85.s());
    assert_eq!(s.view(hero).move_speed.to_int(), 280);
    s.hero(hero).try_cast(Ab::NATURES_GUISE).allow_rejected();
    s.advance(0.1.s());
    assert!(!s.view(hero).is_invisible());

    // Standing beside a real tree activates Nature's Guise; moving outside trees lingers 1.0s,
    // then fades and enters the 18s non-attack cooldown.
    s.plant_tree(hero, arena_offset(0, 80));
    s.wait_until(0.5.s(), "Guise MS boost active", |s| {
        s.view(hero).move_speed.to_int() == 308
    });
    s.hero(hero).cast(Ab::NATURES_GUISE).until_cast();
    assert!(s.view(hero).is_invisible());

    s.hero(hero).at(Vec2::from_ints(8000, 8000));
    s.advance(900.ms());
    assert!(s.view(hero).is_invisible());
    s.wait_until(0.5.s(), "Guise linger expires", |s| {
        !s.view(hero).is_invisible()
    });
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::NATURES_GUISE),
        18.0.s()
    );
}

#[test]
fn grasp_latches_after_creation_and_tree_contact_does_not_change_damage() {
    for plant in [false, true] {
        let (mut s, [hero, foe]) = duel(me().level(18).learn(Ab::NATURES_GRASP, 4), pudge_at(350));
        let target = s.view(foe).pos;
        if plant {
            s.plant_tree(hero, target + Vec2::from_ints(0, 90));
            s.hero(hero).at(ARENA_WEST);
        }
        let first = s
            .measure(hero, |s| {
                s.hero(hero)
                    .cast_on(Ab::NATURES_GRASP, target)
                    .until_damage_on(foe);
            })
            .damaged(foe)
            .by(Ab::NATURES_GRASP)
            .amounts();
        s.expect_effect(foe, Ef::NATURES_GRASP);
        assert_eq!(first[0], 30); // 40 DPS * 73% = 29.2 -> 30 regardless of tree contact
    }
}

#[test]
fn leech_seed_manual_and_autocast_land_attack_then_apply_control_and_heal() {
    for manual in [true, false] {
        let (mut s, [hero, foe]) = arena_facing([
            me().level(18).learn(Ab::LEECH_SEED, 4),
            pudge_at(110).passive(),
        ]);
        s.hero(hero).set_pools(50, 100);
        let hp0 = s.view(hero).hp;

        s.measure(hero, |s| {
            if manual {
                s.hero(hero)
                    .cast_on(Ab::LEECH_SEED, foe)
                    .until_effect(foe, Ef::LEECH_SEED);
            } else {
                s.hero(hero)
                    .toggle_auto(Ab::LEECH_SEED)
                    .attack(foe)
                    .until_effect(foe, Ef::LEECH_SEED);
            }
            s.hero(hero).stop();
        })
        .damaged(foe)
        .kind(Dk::Physical)
        .positive()
        .assert_any();
        assert!(s.view(foe).is_rooted() && s.view(foe).is_disarmed());
        assert!(s.view(hero).hp > hp0 + 45);

        // Second pulse fires and debuff expires.
        let hp1 = s.view(hero).hp;
        s.wait_for_effect_end(foe, Ef::LEECH_SEED, 2.5.s());
        assert!(s.view(hero).hp > hp1 + 40);
    }
}

#[test]
fn leech_seed_consumes_linkens_on_the_hit_and_lotus_reflects_the_seed() {
    // 1. Linken's Sphere blocks Leech Seed debuff on hit while attack damage still lands.
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18).learn(Ab::LEECH_SEED, 4),
        pudge_at(110).item(Item::LINKENS_SPHERE).passive(),
    ]);
    let hp0 = s.view(foe).hp;
    s.hero(hero)
        .cast_on(Ab::LEECH_SEED, foe)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp0);
    s.expect_no_effect(foe, Ef::LEECH_SEED);
    assert!(s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > 0.s());

    // 2. Lotus Orb reflects Leech Seed onto Treant.
    let (mut s2, [hero2, foe2]) = arena_facing([
        me().level(18).learn(Ab::LEECH_SEED, 4),
        pudge_at(110).passive(),
    ]);
    s2.activate_lotus(foe2);
    s2.hero(hero2)
        .cast_on(Ab::LEECH_SEED, foe2)
        .until_effect(foe2, Ef::LEECH_SEED);
    s2.expect_effect(hero2, Ef::LEECH_SEED);
}

#[test]
fn living_armor_blocks_only_player_damage_and_ends_on_the_exhausting_hit() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(18).learn(Ab::LIVING_ARMOR, 4),
        dire(Hero::BANE, 1400).level(4).learn(Ab::BRAIN_SAP, 2),
        Seat::rad(Hero::SVEN).east(1600).level(15),
    ]);
    s.hero(hero)
        .cast_on(Ab::LIVING_ARMOR, ally)
        .until_effect(ally, Ef::LIVING_ARMOR);

    // Non-player neutral damage is NOT blocked by Living Armor.
    let neutral = s.spawn_demo_neutral_at(hero, NeutralKind::Kobold, east(s.view(ally).pos, 150));
    let neut_dmg = s
        .measure(hero, |s| {
            s.unit(neutral).damage_on(ally, 100, Dk::Pure);
        })
        .damaged(ally)
        .total();
    assert_eq!(neut_dmg, 100);

    // Player hits (L2 Brain Sap = 160 Pure) decay block 120->20, ending on the 6th hit.
    for block in [120, 100, 80, 60, 40, 20, 0] {
        s.hero(foe).refresh_hero(true, true);
        s.hero(ally).set_pools(100, 100);
        let dmg = s
            .measure(hero, |s| {
                s.hero(foe).cast_on(Ab::BRAIN_SAP, ally).until_cast();
            })
            .damaged(ally)
            .total();
        assert_eq!(dmg, 160 - block);
        assert_eq!(s.view(ally).has_effect(Ef::LIVING_ARMOR), block > 20);
    }
}

#[test]
fn living_armor_on_another_unit_ends_when_its_source_is_despawned() {
    let (mut s, [hero, _foe]) = arena_of([Seat::rad(Hero::SVEN), pudge_at(1500)]);
    let helper = s.spawn_created_hero(hero, Hero::TREANT, false, arena_east(150));
    s.unit(helper)
        .level(18)
        .learn(Ab::LIVING_ARMOR, 4)
        .cast_on(Ab::LIVING_ARMOR, hero)
        .until_effect(hero, Ef::LIVING_ARMOR);
    s.unit(helper).remove_hero();
    s.expect_no_effect(hero, Ef::LIVING_ARMOR);
}

#[test]
fn eyes_keep_their_host_when_another_tree_is_cut_and_lose_vision_with_it() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(18)
            .learn(Ab::OVERGROWTH, 3)
            .shard()
            .item("item_quelling_blade"),
        pudge_at(1550).item("item_quelling_blade"),
    ])
    .with_fog()
    .passive()
    .build();

    let (tree, other) = (arena_east(100), arena_offset(0, 100));
    s.plant_tree(hero, other);
    s.plant_tree(hero, tree);
    s.hero(hero)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree)
        .until_cast();
    s.wait_summons(hero, Ab::EYES_IN_THE_FOREST, 1);

    // Move Treant far away and foe beside enchanted tree -> Radiant sees foe via Eye, Dire misses Eye.
    s.hero(hero).at(arena_east(-2600));
    s.hero(foe).at(east(tree, 225));
    assert!(s.entity_of(hero, foe).is_some());
    assert!(
        s.view_of(foe)
            .units()
            .all(|u| u.summoned_by != Some(Inflictor::Ability(Ab::EYES_IN_THE_FOREST)))
    );

    // Cutting `other` leaves Eye intact; distant Overgrowth doesn't root foe via Eye in 7.42.
    s.hero(foe)
        .use_item_on("item_quelling_blade", other)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::EYES_IN_THE_FOREST))
            .count(),
        1
    );
    s.hero(hero).cast(Ab::OVERGROWTH).until_cast();
    s.advance(200.ms());
    s.expect_no_effect(foe, Ef::OVERGROWTH);

    // Cutting host tree destroys Eye and immediately loses vision over foe.
    s.hero(foe)
        .refresh()
        .use_item_on("item_quelling_blade", tree)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::EYES_IN_THE_FOREST))
            .count(),
        0
    );
    assert!(s.entity_of(hero, foe).is_none());
}

#[test]
fn eyes_are_revealed_by_true_sight_and_take_two_hero_hits() {
    let (mut s, [hero, foe]) = TestServer::arena([me().shard().passive(), pudge_at(175)])
        .with_fog()
        .build();

    let at = arena_east(100);
    s.plant_tree(hero, at);
    s.hero(hero)
        .cast_on(Ab::EYES_IN_THE_FOREST, at)
        .until_cast();
    s.wait_summons(hero, Ab::EYES_IN_THE_FOREST, 1);
    assert!(
        s.view_of(foe)
            .units()
            .all(|u| u.summoned_by != Some(Inflictor::Ability(Ab::EYES_IN_THE_FOREST)))
    );

    // Sentry Ward reveals Eye; 2 hero attacks destroy it while keeping host tree standing.
    s.hero(foe)
        .item("item_ward_sentry")
        .use_item_on("item_ward_sentry", arena_offset(180, 100))
        .until_cast();
    let eye = s.wait_spawn(foe, "Sentry reveals Eye", |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::EYES_IN_THE_FOREST))
    });
    s.hero(foe).attack(eye).until_hit();
    assert!(s.try_unit_view(eye).is_some());
    s.hero(foe).attack(eye).until_hit();
    s.wait_gone(eye);
    assert!(!s.view_of(hero).planted_trees.is_empty());
}

#[test]
fn overgrowth_suppresses_invisibility_and_pierces_immunity_gained_before_or_after() {
    for immune_at_cast in [false, true] {
        let (mut s, [hero, foe]) = duel(
            me().level(18)
                .learn(Ab::OVERGROWTH, 3)
                .scepter()
                .item(Item::BOOTS),
            pudge_at(350).item("item_invis_sword"),
        );
        if immune_at_cast {
            s.activate_bkb(foe);
        }
        let strength = s.view(hero).attributes.strength;
        s.hero(hero)
            .cast(Ab::OVERGROWTH)
            .until_effect(foe, Ef::OVERGROWTH);
        if !immune_at_cast {
            s.hero(foe).spell_immune(3.s());
        }
        s.hero(foe).use_item("item_invis_sword").until_cast();
        s.advance(0.4.s());

        assert!(s.view(foe).is_debuff_immune());
        assert!(s.entity_of(hero, foe).is_some());
        assert!(s.view(foe).is_rooted() && s.view(foe).is_disarmed());

        // Scepter Overgrowth doubles STR, sets 345 MS (with Boots), and phases Treant.
        let bloom = s.view(hero);
        assert_eq!(bloom.attributes.strength, strength * Fixed::from_int(2));
        assert_eq!(bloom.move_speed, Fixed::from_int(345));
        assert!(bloom.is_phased());
    }
}

#[test]
fn grasp_recast_uses_its_own_damage_while_the_first_vines_are_still_active() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(18).learn(Ab::NATURES_GRASP, 1), pudge_at(350)])
            .wtf(true)
            .facing_each_other()
            .passive()
            .build();
    let aim = s.view(foe).pos;

    s.hero(hero).cast_on(Ab::NATURES_GRASP, aim).until_cast();
    s.advance(0.85.s());
    s.hero(hero).learn(Ab::NATURES_GRASP, 3);
    let dmg = s
        .measure(hero, |s| {
            s.hero(hero).cast_on(Ab::NATURES_GRASP, aim).until_cast();
            s.advance(1.5.s());
        })
        .damaged(foe)
        .by(Ab::NATURES_GRASP)
        .amounts();
    assert!(dmg.contains(&13) && dmg.contains(&30), "{dmg:?}");
}

#[test]
fn an_autocast_leech_seed_spends_soul_ring_mana_first() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::LEECH_SEED, 4)
            .item("item_soul_ring"),
        pudge_at(110).passive(),
    ]);
    s.hero(hero).set_pools(100, 10);
    let mana_base = s.view(hero).mana;
    let cost = s.view(hero).ability(Ab::LEECH_SEED).mana_cost.unwrap();

    s.hero(hero).use_item("item_soul_ring").until_cast();
    assert!((mana_base + 170..=mana_base + 173).contains(&s.view(hero).mana));

    s.hero(hero)
        .toggle_auto(Ab::LEECH_SEED)
        .attack(foe)
        .until_effect(foe, Ef::LEECH_SEED);
    s.hero(hero).stop();
    // After Soul Ring expires (10s), base mana is intact because temp mana was spent first.
    s.advance(10.5.s());
    assert!(
        s.view(hero).mana >= mana_base,
        "mana={}, base={mana_base}, cost={cost}",
        s.view(hero).mana
    );
}

#[test]
fn treant_eyes_in_the_forest_awards_50_gold_bounty_when_destroyed() {
    let (mut s, [treant, axe]) = TestServer::arena([
        me().shard(),
        axe_at(200).item("item_gem").item("item_moon_shard"),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let tree_pos = *s
        .map_trees()
        .iter()
        .min_by_key(|pos| pos.distance_squared(ARENA_WEST))
        .expect("tree near arena");
    s.hero(treant).at(east(tree_pos, 120)).stop();
    s.hero(axe).at(tree_pos + Vec2::from_ints(120, 120)).stop();
    s.hero(treant)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree_pos)
        .until_cast();
    let eye = s.wait_spawn(axe, "Dire sees Eye with Gem", |u| {
        u.team == Team::Radiant
            && matches!(
                u.kind,
                UnitKind::Ward | UnitKind::WardCombat | UnitKind::Summon
            )
    });
    let gold0 = s.player(axe).gold();
    s.hero(axe).attack(eye);
    s.wait_for_unit_gone(eye, 6.s());
    assert_eq!(s.player(axe).gold() - gold0, 50);
}
