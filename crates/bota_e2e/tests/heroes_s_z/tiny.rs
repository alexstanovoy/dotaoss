//! Protocol-only causal E2E tests for Tiny (`npc_dota_hero_tiny`, Dota 7.42a).

use bota_core::exact_attack_speed;
use bota_proto::{
    AbilityId, Attribute, EffectId, Fixed, HeroId, Inflictor, ModifierSpec, StatusFlags,
    TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn tiny_l1_stats_and_innate_insurmountable_match_742_vpk_and_replay() {
    let (mut s, [hero, _foe]) = TestServer::arena_duel_facing(HeroId::TINY, HeroId::PUDGE, 400);
    let st = s.view(hero);
    assert_eq!(st.primary, Some(Attribute::Strength));
    assert_eq!(st.attributes.strength, Fixed::from_int(30));
    assert_eq!(st.attributes.agility, Fixed::ZERO);
    assert_eq!(st.attributes.intelligence, Fixed::from_int(19));
    assert_eq!(st.max_hp, 800);
    assert_eq!(st.max_mana, 303);
    assert_eq!(st.attack_damage_min, 61);
    assert_eq!(st.attack_damage_max, 67);
    assert_eq!(st.move_speed, Fixed::from_int(275));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.ability_level(AbilityId::TINY_INSURMOUNTABLE), Some(1));
    // 30 STR -> 3% status resist.
    assert_fixed_near(
        st.status_resist,
        Fixed::from_ratio(3, 100),
        bota_proto::Fixed { raw: 8 },
        "Insurmountable 3% status resist",
    );

    // Break suppresses Insurmountable status resistance.
    s.apply_silver_edge_break(hero);
    assert_eq!(s.view(hero).status_resist, Fixed::ZERO);
}

#[test]
fn tiny_insurmountable_reduces_percentage_movement_slows_until_broken() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY).at(ARENA_WEST),
            SeatSpec::dire(HeroId::TIDEHUNTER)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(7)
                .learn(AbilityId::GUSH, 4),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    // Gush L4 applies a 40% slow; Insurmountable (4.5% slow resist) leaves 275 * (1 - 0.382) = 169.95.
    s.hero(foe)
        .cast_on(AbilityId::GUSH, hero)
        .until_effect(hero, EffectId::TIDEHUNTER_GUSH);
    assert_fixed_near(
        s.view(hero).move_speed,
        Fixed::from_ratio(275 * 618, 1000),
        bota_proto::Fixed { raw: 8 },
        "Insurmountable reduces 40% slow by 4.5%",
    );

    // Under Break, full 40% slow applies (275 * 0.6 = 165).
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    s.hero(foe).refresh();
    s.hero(foe)
        .cast_on(AbilityId::GUSH, hero)
        .until_effect(hero, EffectId::TIDEHUNTER_GUSH);
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(165));
}

#[test]
fn tiny_tree_throw_follows_tree_grab_and_spends_no_skill_points() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINY).at(ARENA_WEST).level(7),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    for level in 0..4u8 {
        assert_eq!(
            s.view(hero).ability_level(AbilityId::TINY_TREE_GRAB),
            Some(level)
        );
        s.hero(hero).learn_ability_order(AbilityId::TINY_TREE_GRAB);
    }
    assert_eq!(
        s.view(hero).ability_level(AbilityId::TINY_TREE_GRAB),
        Some(4)
    );
    // Grabbing a tree swaps the slot to Tree Throw at rank 4 without spending extra points.
    s.hero(hero)
        .item("item_branches")
        .use_item_on("item_branches", ARENA_WEST + Vec2::from_ints(120, 0))
        .until_cast();
    s.hero(hero)
        .cast_on(
            AbilityId::TINY_TREE_GRAB,
            ARENA_WEST + Vec2::from_ints(120, 0),
        )
        .until_effect(hero, EffectId::TINY_TREE_GRAB);
    assert_eq!(
        s.view(hero).ability_level(AbilityId::TINY_TOSS_TREE),
        Some(4)
    );
}

#[test]
fn tiny_tree_grab_damages_enemy_buildings_and_consumes_charges() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .level(7)
                .learn(AbilityId::TINY_TREE_GRAB, 4)
                .item("item_branches"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    let tower_view = s
        .view_of(hero)
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::Tower
                && u.team == Team::Dire
                && (u.statuses.bits & StatusFlags::INVULNERABLE) == 0
        })
        .expect("Dire tier-1 tower")
        .clone();
    let tower = s.unit_handle(hero, tower_view.id);
    let stand = tower_view.pos + Vec2::from_ints(-180, 0);
    s.hero(hero).at(stand);

    // Ordinary hit on tower.
    let hp0 = s.unit_view(tower).hp;
    s.hero(hero).attack(tower).until_hit();
    s.hero(hero).stop();
    let ordinary = hp0 - s.unit_view(tower).hp;
    assert!(ordinary > 0);

    // Plant tree, grab it, hit tower -> deals >= 1.5x ordinary damage and drops charges 8 -> 7!
    let tree_spot = stand + Vec2::from_ints(-120, 0);
    s.hero(hero)
        .use_item_on("item_branches", tree_spot)
        .until_cast();
    s.hero(hero)
        .cast_on(AbilityId::TINY_TREE_GRAB, tree_spot)
        .until_effect(hero, EffectId::TINY_TREE_GRAB);
    let hp1 = s.unit_view(tower).hp;
    s.hero(hero).attack(tower).until_hit();
    s.hero(hero).stop();
    let with_tree = hp1 - s.unit_view(tower).hp;
    assert!(
        with_tree >= ordinary * 3 / 2,
        "Tree Grab must deal heavy bonus building damage ({with_tree} >= 1.5 * {ordinary})"
    );
    assert_eq!(
        s.view(hero).effect_stacks(EffectId::TINY_TREE_GRAB),
        Some(7)
    );
}

#[test]
fn tiny_avalanche_deals_multi_wave_damage_stuns_and_respects_742_bkb() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TINY_AVALANCHE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let foe_pos = s.view(foe).pos;
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::TINY_AVALANCHE, foe_pos)
        .until_cast();
    s.advance(secs(2.0));
    let normal_hits: Vec<i32> = s
        .events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::TINY_AVALANCHE))
        .amounts();
    assert_eq!(normal_hits, [53; 5]);

    // 7.42 BKB: Magical damage reduced by +60% MR (22 * 5), debuff attaches dormant.
    s.hero(hero).refresh();
    s.hero(foe).refresh();
    s.activate_bkb(foe);
    let m1 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::TINY_AVALANCHE, foe_pos)
        .until_effect(foe, EffectId::TINY_AVALANCHE_STUN);
    assert!(!s.view(foe).is_stunned());
    s.advance(secs(2.0));
    let bkb_hits: Vec<i32> = s
        .events_for(hero)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::TINY_AVALANCHE))
        .amounts();
    assert_eq!(bkb_hits, [22; 5]);
}

#[test]
fn tiny_avalanche_deals_the_same_pulse_damage_to_tossed_and_grounded_enemies() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(2)
                .learn(AbilityId::TINY_AVALANCHE, 1)
                .learn(AbilityId::TINY_TOSS, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let grounded = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(250, 0));

    s.hero(hero)
        .cast_on(AbilityId::TINY_TOSS, grounded)
        .until_effect(foe, EffectId::TINY_TOSS);
    assert!(!s.unit_view(grounded).has_effect(EffectId::TINY_TOSS));

    // Cast L1 Avalanche at center: tossed foe takes NO extra bonus multiplier (same 18 raw -> 14 after 27% MR).
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::TINY_AVALANCHE, ARENA_WEST)
        .until_cast();
    s.advance(ms(250));
    let foe_first = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::TINY_AVALANCHE))
        .amounts();
    assert_eq!(
        foe_first,
        [14],
        "L1 Avalanche 18 raw * 0.73 = 14 (no Toss multiplier in 7.42)"
    );
}

#[test]
fn tiny_toss_grabs_nearest_unit_and_l20l_allows_ground_target() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::TINY_AVALANCHE, 4)
                .learn(AbilityId::TINY_TOSS, 4)
                .learn(AbilityId::TINY_GROW, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    let target_creep =
        s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(400, 0));

    // Without L20L talent, ground-targeted Toss is refused.
    let rej = s.hero(hero).try_cast_on(
        AbilityId::TINY_TOSS,
        Target::Pos(ARENA_WEST + Vec2::from_ints(400, 0)),
    );
    assert!(!rej.is_accepted());

    // Unit-targeted Toss grabs nearby foe and throws to target_creep; Avalanche + Toss + Grow deals >= 500.
    let hp_before = s.view(foe).hp;
    let dest = s.unit_view(target_creep).pos;
    s.hero(hero)
        .cast_on(AbilityId::TINY_TOSS, target_creep)
        .until_effect(foe, EffectId::TINY_TOSS);
    s.hero(hero)
        .cast_on(AbilityId::TINY_AVALANCHE, dest)
        .until_cast();
    s.wait_for_effect_end(foe, EffectId::TINY_TOSS, secs(2.0));
    s.advance(secs(1.0));
    let dealt = hp_before - s.view(foe).hp;
    assert!(dealt >= 500, "Toss + Grow + Avalanche dealt {dealt}");

    // L20L talent enables ground-targeted Toss!
    s.hero(hero).talent(TalentSlot(4)).refresh();
    let grab_creep = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(80, 0));
    let point = ARENA_WEST + Vec2::from_ints(500, 0);
    s.hero(hero)
        .cast_on(AbilityId::TINY_TOSS, point)
        .until_cast();
    s.wait_for_unit_effect(grab_creep, EffectId::TINY_TOSS, secs(1.0));
}

#[test]
fn tiny_toss_skips_an_immune_enemy_and_grabs_an_immune_ally() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .learn(AbilityId::TINY_TOSS, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(175, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(10.0));
    let target = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(400, 0));
    s.activate_bkb(foe);
    s.activate_bkb(ally);

    s.hero(hero)
        .cast_on(AbilityId::TINY_TOSS, target)
        .until_effect(ally, EffectId::TINY_TOSS);
    assert!(
        !s.view(foe).has_effect(EffectId::TINY_TOSS),
        "Toss skips debuff-immune enemy even when closer"
    );
    s.hero(hero).reset_hero();
    assert!(!s.view(ally).has_effect(EffectId::TINY_TOSS));
}

#[test]
fn tiny_tree_grab_tree_throw_shard_and_scepter_tree_volley_work() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::TINY_AVALANCHE, 1)
                .learn(AbilityId::TINY_TOSS, 1)
                .learn(AbilityId::TINY_TREE_GRAB, 4)
                .learn(AbilityId::TINY_GROW, 3)
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    let tree_spot = ARENA_WEST + Vec2::from_ints(0, 120);
    s.hero(hero)
        .item("item_branches")
        .use_item_on("item_branches", tree_spot)
        .until_cast();
    let dmg_before = s.view(hero).attack_damage_min;

    s.hero(hero)
        .cast_on(AbilityId::TINY_TREE_GRAB, tree_spot)
        .until_effect(hero, EffectId::TINY_TREE_GRAB);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(300));
    assert_eq!(s.view(hero).attack_damage_min, dmg_before + 40);

    // Tree Throw consumes Tree Grab, damages enemy, and applies Shard slow.
    let foe_pos = s.view(foe).pos;
    let foe_hp = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::TINY_TOSS_TREE, foe_pos)
        .until_effect(foe, EffectId::TINY_GROW_LAND_SLOW);
    assert!(!s.view(hero).has_effect(EffectId::TINY_TREE_GRAB));
    assert!(s.view(foe).hp < foe_hp);

    // Scepter Tree Volley throws nearby planted trees toward foe and applies Shard slow.
    s.wait_for_effect_end(foe, EffectId::TINY_GROW_LAND_SLOW, secs(4.0));
    let base = s.view(hero).pos;
    for (dx, dy) in [(0, 140), (150, 100)] {
        s.hero(hero).item("item_branches");
        s.hero(hero)
            .use_item_on("item_branches", base + Vec2::from_ints(dx, dy))
            .until_cast();
    }
    let hp_before_volley = s.view(foe).hp;
    s.hero(hero)
        .cast_on(AbilityId::TINY_TREE_CHANNEL, foe_pos)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_before_volley);
    assert!(s.view(foe).has_effect(EffectId::TINY_GROW_LAND_SLOW));

    s.hero(hero).reset_hero();
}

#[test]
fn tiny_grow_scales_total_attack_speed_with_fractional_precision() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(19)
                .item("item_moon_shard")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    let before = Fixed::from_int(85 + 2 * 140);
    assert_eq!(exact_attack_speed(s.view(hero).as_view()), before);
    s.hero(hero).learn(AbilityId::TINY_GROW, 3);
    assert_eq!(
        exact_attack_speed(s.view(hero).as_view()),
        before.mul_ratio(65, 100)
    );
}

#[test]
fn tiny_grow_stats_and_break_interaction() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY).at(ARENA_WEST).level(18),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let base_armor = s.view(hero).armor;
    let base_ms = s.view(hero).move_speed;

    s.hero(hero).learn(AbilityId::TINY_GROW, 3);
    assert_eq!(s.view(hero).armor, base_armor + Fixed::from_int(15));
    assert_eq!(s.view(hero).move_speed, base_ms + Fixed::from_int(30));

    s.apply_silver_edge_break(hero);
    assert_eq!(
        s.view(hero).armor,
        base_armor,
        "Break suppresses Grow armor"
    );
}

#[test]
fn avalanche_resists_status_once() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .learn(AbilityId::TINY_AVALANCHE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    // Measure base Avalanche stun duration without status resist.
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::TINY_AVALANCHE, foe_pos)
        .until_effect(foe, EffectId::TINY_AVALANCHE_STUN);
    let base_dur = s
        .view(foe)
        .effect_duration(EffectId::TINY_AVALANCHE_STUN)
        .expect("base Avalanche stun duration");

    // With 50% Status Resistance, Avalanche stun pulse duration is unchanged (ignores status resist).
    s.wait_for_effect_end(foe, EffectId::TINY_AVALANCHE_STUN, secs(3.0));
    s.hero(hero).refresh();
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    let foe_pos2 = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::TINY_AVALANCHE, foe_pos2)
        .until_effect(foe, EffectId::TINY_AVALANCHE_STUN);
    let sr_dur = s
        .view(foe)
        .effect_duration(EffectId::TINY_AVALANCHE_STUN)
        .expect("SR Avalanche stun duration");
    assert_eq!(
        sr_dur, base_dur,
        "Avalanche stun ignores 50% Status Resistance"
    );
}

#[test]
fn talented_tiny_orders_toss_at_a_ground_point() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::TINY_TOSS, 4)
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(140, 0)),
        ])
        .build();
    s.hero(foe).hold();
    let point = ARENA_WEST + Vec2::from_ints(480, 0);
    s.hero(hero)
        .cast_on(AbilityId::TINY_TOSS, point)
        .until_effect(foe, EffectId::TINY_TOSS);
    let t_start = s.game_time();
    s.wait_for_effect_end(foe, EffectId::TINY_TOSS, secs(2.0));
    let air = s.game_time() - t_start;
    assert!(
        air >= secs(1.0) && air <= secs(1.25),
        "Toss airtime ~1.1s, got {air:?}"
    );
    assert!(s.view(foe).pos.within(point, Fixed::from_int(32)));
}

#[test]
fn tiny_tree_throw_applies_witch_blade_poison_beyond_melee_range() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Tiny Tree Throw applies Witch Blade poison to target beyond melee range.
    let (mut st, [tiny, axet, hood]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA)
                .learn(Ab::TINY_TREE_GRAB, 1)
                .item(ItemId::WITCH_BLADE),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(arena_east(120))
                .learn(Ab::HOODWINK_ACORN_SHOT, 1),
        ])
        .build();
    for seat in [axet, hood] {
        st.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
    }
    let tree = ARENA + Vec2::from_ints(10, 150);
    st.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, tree)
        .until_cast();
    st.wait_until(secs(1.2), "Acorn tree planted", |s| {
        s.view_of(tiny).planted_trees.contains(&tree)
    });
    st.hero(tiny)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(tiny, Ef::TINY_TREE_GRAB);
    st.hero(axet).at(arena_east(550)).stop();
    let m_toss = st.checkpoint();
    let hp0 = st.view(axet).hp;
    st.hero(tiny).cast_on(Ab::TINY_TOSS_TREE, axet).until_cast();
    st.wait_until(secs(1.5), "Tree Throw hits Axe", |s| {
        s.events_for(tiny)
            .since(m_toss)
            .damaged(axet)
            .by(Inflictor::Ability(Ab::TINY_TOSS_TREE))
            .any()
    });
    assert!(st.view(axet).hp < hp0, "Tree Throw damages Axe");
    assert!(
        st.view(axet).has_effect(Ef::WITCH_BLADE_SLOW),
        "Tree Throw applies ready Witch Blade poison"
    );
}

#[test]
fn tiny_avalanche_stun_ignores_status_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ModifierSpec;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [tiny, axe]) = TestServer::arena_duel_at(HeroId::TINY, HeroId::AXE, 250);
    s.hero(tiny).learn(AbilityId::TINY_AVALANCHE, 1);
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    let __v1 = s.view(axe).pos;
    s.hero(tiny).cast_on(AbilityId::TINY_AVALANCHE, __v1);
    s.wait_until(secs(1.0), "Avalanche stuns Axe", |s| {
        s.view(axe).has_status(StatusFlags::STUNNED)
    });
    s.assert_stays(secs(1.0), "zero unstunned gaps during Avalanche", |s| {
        s.view(axe).has_status(StatusFlags::STUNNED)
    });
}

#[test]
fn tiny_shard_toss_bonus_damage_excludes_tossed_unit() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [tiny, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::TINY_TOSS, 1)
                .learn(AbilityId::TINY_GROW, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 100)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 500)),
        ])
        .build();
    let toss = Inflictor::Ability(AbilityId::TINY_TOSS);
    let mark = s.checkpoint();
    s.hero(tiny).cast_on(AbilityId::TINY_TOSS, sven);
    s.wait_until(secs(2.7), "Toss lands on Sven", |s| {
        s.events_for(tiny).since(mark).damaged(sven).by(toss).any()
    });
    let tossed_dmg = s
        .events_for(tiny)
        .since(mark)
        .damaged(axe)
        .by(toss)
        .amounts()[0];
    let landed_dmg = s
        .events_for(tiny)
        .since(mark)
        .damaged(sven)
        .by(toss)
        .amounts()[0];
    assert!(
        tossed_dmg < landed_dmg
            && (tossed_dmg * 118 / 100..=(tossed_dmg * 122 + 99) / 100).contains(&landed_dmg),
        "tossed={tossed_dmg}, landed={landed_dmg}"
    );
}

#[test]
fn tiny_tree_grab_cooldown_starts_when_tree_is_thrown() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [tiny, _axe]) = TestServer::arena_duel_at(HeroId::TINY, HeroId::AXE, 3000);
    s.hero(tiny).learn(AbilityId::TINY_TREE_GRAB, 1);
    let tree_spot = east(ARENA_WEST, 100);
    s.plant_tree(tiny, tree_spot);
    s.hero(tiny)
        .cast_on(AbilityId::TINY_TREE_GRAB, tree_spot)
        .until_effect(tiny, EffectId::TINY_TREE_GRAB);
    s.advance(secs(16.0));
    assert!(s.view(tiny).has_effect(EffectId::TINY_TREE_GRAB));
    assert_eq!(
        s.view(tiny)
            .ability_cooldown_remaining(AbilityId::TINY_TREE_GRAB),
        secs(0.0)
    );
    s.hero(tiny)
        .cast_on(AbilityId::TINY_TOSS_TREE, east(ARENA_WEST, 400));
    s.wait_for_effect_end(tiny, EffectId::TINY_TREE_GRAB, secs(1.0));
    assert!(
        s.view(tiny)
            .ability_cooldown_remaining(AbilityId::TINY_TREE_GRAB)
            >= secs(15.5)
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn tiny_insurmountable_slow_resistance_reduces_enemy_attack_speed_slows() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [tiny, phoenix]) = TestServer::arena_duel_at(HeroId::TINY, HeroId::PHOENIX, 400);
    s.hero(tiny)
        .level(30)
        .item("item_sange_and_yasha")
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.hero(phoenix).learn(AbilityId::FIRE_SPIRITS, 4);
    s.advance(ms(70));
    let str_val = f64::from(s.view(tiny).attributes.strength.raw) / f64::from(Fixed::ONE.raw);
    let insurm_sr = (str_val * 0.0015).clamp(0.0, 1.0);
    let total_sr = 1.0 - (1.0 - insurm_sr) * (1.0 - 0.30);
    let expected_lost = (140.0 * (1.0 - total_sr)).round() as i32;
    let as_before = s.view(tiny).attack_speed;

    s.hero(phoenix).cast(AbilityId::FIRE_SPIRITS);
    s.advance(ms(70));
    let __v1 = s.view(tiny).pos;
    s.hero(phoenix)
        .cast_on(AbilityId::LAUNCH_FIRE_SPIRIT, __v1)
        .until_effect(tiny, EffectId::FIRE_SPIRIT_BURN);
    let as_lost = as_before - s.view(tiny).attack_speed;
    assert!(
        (as_lost - expected_lost).abs() <= 2,
        "lost={as_lost}, exp={expected_lost}"
    );
}

/// H3-197 (M8): `tiny_grow` applies a 0.65 multiplier to attack speed.
#[test]
fn tiny_grow_reduces_attack_speed_by_percentage_not_flat_35() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [tiny, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TINY)
            .at(RIVER)
            .level(19)
            .items(["item_moon_shard"; 2]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(7),
    ])
    .preset(RulePreset::SoloMid)
    .seed(28)
    .build();

    // Tiny has 85 base attack speed and zero natural Agility. Two Moon Shards add 280.
    let attack_speed = 85 + 2 * 140;
    assert_eq!(s.view(tiny).attack_speed, attack_speed);
    // Learn just Grow to keep Attribute Bonus from changing the Agility input.
    s.hero(tiny).learn(AbilityId::TINY_GROW, 3);
    assert_eq!(s.view(tiny).ability_level(AbilityId::TINY_GROW), Some(3));
    assert_eq!(
        s.view(tiny).attack_speed,
        attack_speed * 65 / 100,
        "the view truncates the exact 237.25 attack speed"
    );
}
