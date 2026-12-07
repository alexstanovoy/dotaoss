//! Protocol-only causal E2E tests for Treant Protector (`npc_dota_hero_treant`, Dota 7.42a).

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn guise_walks_through_trees_after_damage_and_cools_down_on_attack() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .item("item_branches"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(130, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Plant a tree within Nature's Guise radius -> passive speed boost (308 MS), not yet invisible.
    let tree = ARENA_WEST + Vec2::from_ints(0, 80);
    s.hero(hero).use_item_on("item_branches", tree).until_cast();
    s.advance(ms(100));
    assert_eq!(s.view(hero).move_speed.to_int(), 308);
    assert!(!s.view(hero).is_invisible());

    // Casting Nature's Guise turns Treant invisible; taking hero damage (Shiva's AoE) preserves invisibility!
    s.hero(hero).cast(AbilityId::NATURES_GUISE).until_cast();
    assert!(s.view(hero).is_invisible());
    s.hero(foe).item("item_shivas_guard");
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.wait_for_damage_on(hero, hero, secs(1.0));
    assert!(s.view(hero).is_invisible());

    // Attacking foe breaks invisibility and puts Nature's Guise on its 35s attack cooldown.
    s.hero(hero).attack(foe).until_hit();
    assert!(!s.view(hero).is_invisible());
    assert!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::NATURES_GUISE)
            >= secs(34.0),
        "Attacking out of Nature's Guise triggers 35s cooldown"
    );
}

#[test]
fn guise_counts_grasp_vines_and_lingers_one_second_outside_trees() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::NATURES_GRASP, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let to = ARENA_WEST + Vec2::from_ints(450, 0);
    let away = Vec2::from_ints(8000, 8000);

    // Nature's Grasp vines count as trees for Nature's Guise!
    s.hero(hero)
        .cast_on(AbilityId::NATURES_GRASP, to)
        .until_cast();
    s.advance(secs(0.85));
    s.hero(hero).cast(AbilityId::NATURES_GUISE).until_cast();
    assert!(s.view(hero).is_invisible());

    // Moving outside trees lingers 1.0s, then fades and enters 18s non-attack cooldown.
    s.hero(hero).at(away);
    s.advance(ms(900));
    assert!(s.view(hero).is_invisible());
    s.wait_until(secs(0.5), "Guise linger expires", |srv| {
        !srv.view(hero).is_invisible()
    });
    assert!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::NATURES_GUISE)
            >= secs(17.5)
            && s.view(hero)
                .ability_cooldown_remaining(AbilityId::NATURES_GUISE)
                <= secs(18.1)
    );
}

#[test]
fn grasp_latches_after_creation_and_tree_contact_does_not_change_damage() {
    for plant in [false, true] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TREANT)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::NATURES_GRASP, 4)
                    .item("item_branches"),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(10.0));
        let target = s.view(foe).pos;
        if plant {
            s.hero(hero)
                .at(target + Vec2::from_ints(-100, 0))
                .use_item_on("item_branches", target + Vec2::from_ints(0, 90))
                .until_cast();
            s.hero(hero).at(ARENA_WEST);
        }

        let mark = s.checkpoint();
        s.hero(hero)
            .cast_on(AbilityId::NATURES_GRASP, target)
            .until_damage_on(foe);
        assert!(s.view(foe).has_effect(EffectId::NATURES_GRASP));
        let first = s
            .events_for(hero)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::NATURES_GRASP))
            .amounts();
        assert_eq!(
            first[0], 30,
            "40 DPS * 73% = 29.2 -> 30 regardless of tree contact"
        );
    }
}

#[test]
fn leech_seed_manual_and_autocast_land_attack_then_apply_control_and_heal() {
    for manual in [true, false] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TREANT)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::LEECH_SEED, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(110, 0)),
            ])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
        s.hero(hero).set_pools(50, 100);
        let hp_before = s.view(hero).hp;

        let mark = s.checkpoint();
        if manual {
            s.hero(hero)
                .cast_on(AbilityId::LEECH_SEED, foe)
                .until_effect(foe, EffectId::LEECH_SEED);
        } else {
            s.hero(hero).toggle_auto(AbilityId::LEECH_SEED);
            s.hero(hero)
                .attack(foe)
                .until_effect(foe, EffectId::LEECH_SEED);
        }
        s.hero(hero).stop();
        assert!(s.view(foe).is_rooted() && s.view(foe).is_disarmed());
        s.events_for(hero)
            .since(mark)
            .damaged(foe)
            .kind(DamageKind::Physical)
            .positive()
            .assert_any();
        assert!(s.view(hero).hp > hp_before + 45);

        // Second pulse fires and debuff expires.
        let hp_after_first = s.view(hero).hp;
        s.wait_for_effect_end(foe, EffectId::LEECH_SEED, secs(2.5));
        assert!(s.view(hero).hp > hp_after_first + 40);
    }
}

#[test]
fn leech_seed_consumes_linkens_on_the_hit_and_lotus_reflects_the_seed() {
    // 1. Linken's Sphere blocks Leech Seed debuff on hit while attack damage still lands.
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::LEECH_SEED, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(110, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::LEECH_SEED, foe)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_before);
    assert!(!s.view(foe).has_effect(EffectId::LEECH_SEED));
    assert!(s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0));

    // 2. Lotus Orb reflects Leech Seed onto Treant.
    let (mut s2, [hero2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::LEECH_SEED, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(110, 0)),
        ])
        .build();
    s2.hero(foe2).control(foe2, ControlKind::Disarm, secs(10.0));
    s2.activate_lotus(foe2);
    s2.hero(hero2)
        .cast_on(AbilityId::LEECH_SEED, foe2)
        .until_effect(foe2, EffectId::LEECH_SEED);
    assert!(s2.view(hero2).has_effect(EffectId::LEECH_SEED));
}

#[test]
fn living_armor_blocks_only_player_damage_and_ends_on_the_exhausting_hit() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::LIVING_ARMOR, 4),
            SeatSpec::dire(HeroId::BANE)
                .at(ARENA_WEST + Vec2::from_ints(1400, 0))
                .level(4)
                .learn(AbilityId::BRAIN_SAP, 2),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(1600, 0))
                .level(15),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(20.0));

    s.hero(hero)
        .cast_on(AbilityId::LIVING_ARMOR, ally)
        .until_effect(ally, EffectId::LIVING_ARMOR);

    // Non-player neutral damage is NOT blocked by Living Armor.
    let neutral = s.spawn_demo_neutral_at(
        hero,
        NeutralKind::Kobold,
        s.view(ally).pos + Vec2::from_ints(150, 0),
    );
    let m_neut = s.checkpoint();
    s.unit(neutral).damage_on(ally, 100, DamageKind::Pure);
    assert_eq!(s.events_for(hero).since(m_neut).damaged(ally).total(), 100);

    // Player-source hits (L2 Brain Sap = 160 Pure) decay block 120 -> 100 -> 80 -> 60 -> 40 -> 20, ending on the 6th hit.
    for block in [120, 100, 80, 60, 40, 20] {
        s.hero(foe).refresh_hero(true, true);
        s.hero(ally).set_pools(100, 100);
        let m = s.checkpoint();
        s.hero(foe).cast_on(AbilityId::BRAIN_SAP, ally).until_cast();
        assert_eq!(
            s.events_for(hero).since(m).damaged(ally).total(),
            160 - block
        );
        assert_eq!(s.view(ally).has_effect(EffectId::LIVING_ARMOR), block > 20);
    }
    s.hero(foe).refresh_hero(true, true);
    s.hero(ally).set_pools(100, 100);
    let m_after = s.checkpoint();
    s.hero(foe).cast_on(AbilityId::BRAIN_SAP, ally).until_cast();
    assert_eq!(s.events_for(hero).since(m_after).damaged(ally).total(), 160);
}

#[test]
fn living_armor_on_another_unit_ends_when_its_source_is_despawned() {
    let (mut s, [hero, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let _ = ally;
    let helper = s.spawn_created_hero(
        hero,
        HeroId::TREANT,
        false,
        ARENA_WEST + Vec2::from_ints(150, 0),
    );
    s.unit(helper)
        .level(18)
        .learn(AbilityId::LIVING_ARMOR, 4)
        .cast_on(AbilityId::LIVING_ARMOR, hero)
        .until_effect(hero, EffectId::LIVING_ARMOR);
    s.unit(helper).remove_hero();
    assert!(!s.view(hero).has_effect(EffectId::LIVING_ARMOR));
}

#[test]
fn eyes_keep_their_host_when_another_tree_is_cut_and_lose_vision_with_it() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TREANT, HeroId::PUDGE, 1550);
    s.hero(hero)
        .level(18)
        .learn(AbilityId::OVERGROWTH, 3)
        .shard()
        .item("item_branches")
        .item("item_branches")
        .item("item_quelling_blade");
    s.hero(foe).item("item_quelling_blade");
    s.disarm_all(&[hero, foe], secs(20.0));

    let tree = ARENA_WEST + Vec2::from_ints(100, 0);
    let other = ARENA_WEST + Vec2::from_ints(0, 100);
    s.hero(hero)
        .use_item_on("item_branches", other)
        .until_cast();
    s.hero(hero).use_item_on("item_branches", tree).until_cast();
    s.hero(hero)
        .cast_on(AbilityId::EYES_IN_THE_FOREST, tree)
        .until_cast();
    s.wait_until(secs(1.0), "Eye in the Forest spawns", |srv| {
        srv.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST))
            .count()
            == 1
    });

    // Move Treant far away and foe beside enchanted tree -> Radiant sees foe via Eye, Dire doesn't see Eye!
    s.hero(hero).at(ARENA_WEST + Vec2::from_ints(-2600, 0));
    s.hero(foe).at(tree + Vec2::from_ints(225, 0));
    assert!(s.entity_of(hero, foe).is_some());
    assert!(
        s.view_of(foe)
            .units
            .iter()
            .all(|u| u.summoned_by != Some(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST)))
    );

    // Cutting `other` tree leaves Eye intact; casting Overgrowth far away doesn't root foe via Eye in 7.42.
    s.hero(foe)
        .use_item_on("item_quelling_blade", other)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST))
            .count(),
        1
    );
    s.hero(hero).cast(AbilityId::OVERGROWTH).until_cast();
    s.advance(ms(200));
    assert!(!s.view(foe).has_effect(EffectId::OVERGROWTH));

    // Cutting the host tree destroys the Eye and immediately loses vision over foe!
    s.hero(foe).refresh();
    s.hero(foe)
        .use_item_on("item_quelling_blade", tree)
        .until_cast();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST))
            .count(),
        0
    );
    assert!(s.entity_of(hero, foe).is_none());
}

#[test]
fn eyes_are_revealed_by_true_sight_and_take_two_hero_hits() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TREANT, HeroId::PUDGE, 175);
    s.hero(hero).shard().item("item_branches");
    s.hero(hero).control(hero, ControlKind::Disarm, secs(15.0));

    let at = ARENA_WEST + Vec2::from_ints(100, 0);
    s.hero(hero).use_item_on("item_branches", at).until_cast();
    s.hero(hero)
        .cast_on(AbilityId::EYES_IN_THE_FOREST, at)
        .until_cast();
    s.wait_until(secs(1.0), "Eye spawns", |srv| {
        srv.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST))
            .count()
            == 1
    });
    // Without True Sight, Dire cannot see the Eye.
    assert!(
        s.view_of(foe)
            .units
            .iter()
            .all(|u| u.summoned_by != Some(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST)))
    );

    // Planting a Sentry Ward reveals the Eye; 2 hero attacks destroy it while keeping the tree standing!
    s.hero(foe)
        .item("item_ward_sentry")
        .use_item_on("item_ward_sentry", ARENA_WEST + Vec2::from_ints(180, 100))
        .until_cast();
    let eye_id = s
        .view_of(foe)
        .units
        .iter()
        .find(|u| u.summoned_by == Some(Inflictor::Ability(AbilityId::EYES_IN_THE_FOREST)))
        .expect("Sentry Ward reveals Eye in the Forest")
        .id;
    let eye = s.unit_handle(foe, eye_id);

    s.hero(foe).attack(eye).until_hit();
    assert!(
        s.try_unit_view(eye).is_some(),
        "Eye survives first hero hit"
    );
    s.hero(foe).attack(eye).until_hit();
    s.wait_for_unit_gone(eye, secs(1.0));
    assert!(
        !s.view_of(hero).planted_trees.is_empty(),
        "host tree remains"
    );
}

#[test]
fn overgrowth_suppresses_invisibility_and_pierces_immunity_gained_before_or_after() {
    for immune_at_cast in [false, true] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TREANT)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::OVERGROWTH, 3)
                    .scepter()
                    .item(ItemId::BOOTS),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(350, 0))
                    .item("item_invis_sword"),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(15.0));
        if immune_at_cast {
            s.activate_bkb(foe);
        }
        let strength = s.view(hero).attributes.strength;
        s.hero(hero)
            .cast(AbilityId::OVERGROWTH)
            .until_effect(foe, EffectId::OVERGROWTH);
        if !immune_at_cast {
            s.hero(foe).spell_immune(secs(3.0));
        }
        s.hero(foe).use_item("item_invis_sword").until_cast();
        s.advance(secs(0.4));

        assert!(s.view(foe).is_debuff_immune());
        assert!(
            s.entity_of(hero, foe).is_some(),
            "Overgrowth reveals invisible foe"
        );
        assert!(s.view(foe).is_rooted() && s.view(foe).is_disarmed());

        // Scepter Overgrowth doubles Treant's strength, sets 345 MS (with Boots), and phases Treant!
        let bloom = s.view(hero);
        assert_eq!(bloom.attributes.strength, strength * Fixed::from_int(2));
        assert_eq!(bloom.move_speed, Fixed::from_int(345));
        assert!(bloom.is_phased());
    }
}

#[test]
fn grasp_recast_uses_its_own_damage_while_the_first_vines_are_still_active() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::NATURES_GRASP, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    let aim = s.view(foe).pos;

    s.hero(hero)
        .cast_on(AbilityId::NATURES_GRASP, aim)
        .until_cast();
    s.advance(secs(0.85));
    s.hero(hero).learn(AbilityId::NATURES_GRASP, 3);
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::NATURES_GRASP, aim)
        .until_cast();
    s.advance(secs(1.5));

    let dmg = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::NATURES_GRASP))
        .amounts();
    assert!(
        dmg.contains(&13),
        "first cast keeps its L1 damage (13): {dmg:?}"
    );
    assert!(
        dmg.contains(&30),
        "second cast uses its L4 damage (30): {dmg:?}"
    );
}

#[test]
fn an_autocast_leech_seed_spends_soul_ring_mana_first() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TREANT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::LEECH_SEED, 4)
                .item("item_soul_ring"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(110, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    // Lower Treant's mana to 50 so Soul Ring adds +170 temporary mana, then cast Leech Seed (costs < 170).
    s.hero(hero).set_pools(100, 10);
    let mana_base = s.view(hero).mana;
    let cost = s
        .view(hero)
        .ability(AbilityId::LEECH_SEED)
        .mana_cost
        .unwrap();

    s.hero(hero).use_item("item_soul_ring").until_cast();
    assert!(
        (mana_base + 170..=mana_base + 173).contains(&s.view(hero).mana),
        "Soul Ring adds +170 temporary mana (got {} vs base {mana_base})",
        s.view(hero).mana
    );

    s.hero(hero).toggle_auto(AbilityId::LEECH_SEED);
    s.hero(hero)
        .attack(foe)
        .until_effect(foe, EffectId::LEECH_SEED);
    s.hero(hero).stop();
    // Wait for Soul Ring to expire (10s): because Leech Seed spent Soul Ring's temp mana first,
    // Treant retains his original `mana_base` (+ passive regen) rather than losing `cost` from base mana!
    s.advance(secs(10.5));
    assert!(
        s.view(hero).mana >= mana_base,
        "Autocast Leech Seed must spend Soul Ring temporary mana before base mana (mana={}, base={mana_base}, cost={cost})",
        s.view(hero).mana
    );
}

#[test]
fn treant_eyes_in_the_forest_awards_50_gold_bounty_when_destroyed() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [treant, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TREANT).at(ARENA).shard(),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(200))
                .item("item_gem")
                .item("item_moon_shard"),
        ])
        .build();
    let tree_pos = *s
        .map_trees()
        .iter()
        .min_by_key(|pos| pos.distance_squared(ARENA))
        .expect("tree near arena");
    s.hero(treant).at(tree_pos + Vec2::from_ints(120, 0)).stop();
    s.hero(axe).at(tree_pos + Vec2::from_ints(120, 120)).stop();
    s.advance(ms(100));
    s.hero(treant)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree_pos)
        .until_cast();
    s.advance(ms(150));
    let eye_id = s
        .view_of(axe)
        .units()
        .find(|u| {
            u.team == Team::Radiant
                && matches!(
                    u.kind,
                    UnitKind::Ward | UnitKind::WardCombat | UnitKind::Summon
                )
        })
        .expect("Dire sees Eye with Gem")
        .id;
    let gold0 = s.player(axe).gold.unwrap();
    s.hero(axe).attack(eye_id);
    s.wait_until(secs(6.0), "Axe destroys Eyes in the Forest", |s| {
        s.view_of(axe).unit(eye_id).is_none()
    });
    assert_eq!(
        s.player(axe).gold.unwrap() - gold0,
        50,
        "destroying Eyes in the Forest pays exact 50 gold"
    );
}
