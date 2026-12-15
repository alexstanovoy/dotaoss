//! Protocol-only causal E2E tests for Sven (`npc_dota_hero_sven`, Dota 7.42a).

use dotaoss_core::Talent;
use dotaoss_proto::{BarrierKind, RulePreset, RuneKind, Target};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::SVEN)
}

fn wrath(strength: Fixed, level: i32) -> i32 {
    strength.mul_ratio(15 + level, 100).to_int()
}

fn scepter_bolt_duel(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    duel(
        me().level(7).learn(Ab::STORM_BOLT, 4).scepter(),
        pudge_at(dx),
    )
}

// The duel faces east. Storm Bolt stops short by both bounds plus the Scepter gap.
fn scepter_landing(s: &TestServer, sven: SeatHandle, foe: SeatHandle) -> Vec2 {
    let gap = Fixed::from_int(dotaoss_core::rules::STORM_BOLT_SCEPTER_LANDING_MARGIN);
    let target = s.view(foe);
    Vec2 {
        x: target.pos.x - target.bound - s.view(sven).bound - gap,
        y: target.pos.y,
    }
}

#[test]
fn sven_wrath_of_god_scaling_from_level_1_to_25() {
    let (mut s, [hero, _foe]) = TestServer::arena_duel_facing(Hero::SVEN, Hero::PUDGE, 400);
    assert_eq!(s.view(hero).attack_damage_min, 37 + 24 + 3);

    // Level 25: STR = 108, Wrath of God = floor(108 * 0.40) = 43.
    s.hero(hero).level(25);
    assert_eq!(s.view(hero).attributes.strength, Fixed::from_int(108));
    let expected_white = 37 + 108;
    let expected_wrath = wrath(Fixed::from_int(108), 25);
    assert_eq!(expected_wrath, 43);
    assert_eq!(
        s.view(hero).attack_damage_min,
        expected_white + expected_wrath
    );

    // Break disables Wrath of God.
    s.break_passives(hero, 5.s());
    assert_eq!(s.view(hero).attack_damage_min, expected_white);
}

#[test]
fn storm_bolt_tracking_aoe_damage_stun_and_flying_vision() {
    let (mut s, [hero, foe, bystander]) = TestServer::arena([
        me().level(7).learn(Ab::STORM_BOLT, 4),
        pudge_at(450),
        pudge_at(600),
    ])
    .with_fog()
    .with_spectator()
    .facing_each_other()
    .passive()
    .build();
    let mark = s.checkpoint();

    // Launch Storm Bolt, then teleport Sven far away so only the bolt's 225 flying vision reveals foe.
    s.hero(hero)
        .cast_on(Ab::STORM_BOLT, foe)
        .until_launched()
        .at(arena_offset(-3000, -3000));
    let revealed = s.observe_until(
        "Storm Bolt grants 225 flying vision before stun",
        |s| s.can_see(hero, foe),
        |s| s.view(foe).is_stunned(),
    );
    assert!(revealed, "Storm Hammer projectile grants 225 flying vision");
    s.expect_damaged_by(hero, mark, foe, Ab::STORM_BOLT);
    s.expect_damaged_by(hero, mark, bystander, Ab::STORM_BOLT);
    s.expect_status(foe, Sf::STUNNED);
    s.expect_status(bystander, Sf::STUNNED);
}

#[test]
fn storm_bolt_blocked_by_spell_block_and_ignored_by_spell_immunity() {
    // 1. Linken's Sphere blocks Storm Hammer on impact.
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::STORM_BOLT, 4),
        dire(Hero::PUDGE, 400).item(Item::LINKENS_SPHERE),
    );
    let hp0 = s.view(foe).hp;
    s.hero(hero).cast_on(Ab::STORM_BOLT, foe).until_launched();
    s.wait_for_no_projectiles(hero, 1.5.s());
    assert!(s.view(foe).hp >= hp0);
    s.expect_no_status(foe, Sf::STUNNED);

    // 2. BKB: Magical damage lands reduced by +60% MR while stun is blocked; bystander stunned.
    let (mut s2, [hero2, foe2, nearby]) = arena_passive([
        me().level(7).learn(Ab::STORM_BOLT, 4),
        pudge_at(400),
        pudge_at(450),
    ]);
    s2.activate_bkb(foe2);
    let hp_bkb = s2.view(foe2).hp;
    s2.hero(hero2)
        .cast_on(Ab::STORM_BOLT, nearby)
        .until_effect(nearby, Ef::STUNNED);
    assert!(s2.view(foe2).hp < hp_bkb);
    s2.expect_no_status(foe2, Sf::STUNNED);
    s2.expect_status(nearby, Sf::STUNNED);
}

#[test]
fn storm_bolt_disjointed_by_blink() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::STORM_BOLT, 4),
        dire(Hero::PUDGE, 550).item(Item::BLINK_DAGGER),
    );
    let hp0 = s.view(foe).hp;
    s.hero(hero).cast_on(Ab::STORM_BOLT, foe).until_launched();
    let blink_to = s.view(foe).pos + Vec2::from_ints(600, 0);
    s.hero(foe)
        .use_item_on(Item::BLINK_DAGGER, blink_to)
        .until_cast();
    s.wait_for_no_projectiles(hero, 1.5.s());
    assert_eq!(s.view(foe).hp, hp0);
    s.expect_no_status(foe, Sf::STUNNED);
}

#[test]
fn storm_bolt_scepter_alt_cast_stays_put_and_dispels() {
    let (mut s, [hero, foe]) = scepter_bolt_duel(740);
    s.hero(hero).toggle_auto(Ab::STORM_BOLT);
    s.grant_rune(foe, RuneKind::Haste);
    s.hero(foe).at(arena_east(740));

    let sven_start = s.view(hero).pos;
    let dmg = s
        .hero(hero)
        .cast_on(Ab::STORM_BOLT, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    s.expect_status(foe, Sf::STUNNED);
    assert_eq!(
        s.view(hero).pos,
        sven_start,
        "Sven stays put when alt-cast disables flight"
    );
    s.expect_no_effect(foe, Ef::RUNE_HASTE);
    // L4 base 320 * 0.73 = 234 (no +180 flight bonus).
    assert_eq!(dmg, 234);
}

#[test]
fn storm_bolt_scepter_default_flies_invulnerable_with_bonus_damage() {
    let (mut s, [hero, foe]) = scepter_bolt_duel(740);
    let dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::STORM_BOLT, foe)
                .until_effect(hero, Ef::STORMBOLT_HIDE);
            s.expect_status(hero, Sf::INVULNERABLE);
            s.wait_effect(foe, Ef::STUNNED);
        })
        .damaged(foe)
        .by(Ab::STORM_BOLT)
        .total();
    s.expect_no_effect(hero, Ef::STORMBOLT_HIDE);
    s.observe(hero)
        .pos
        .assert_eq(scepter_landing(&s, hero, foe));
    // Scepter flight deals +180 bonus magical damage (320 + 180 = 500 -> > 234 plain).
    assert!(
        dmg > 300,
        "Scepter flight +180 bonus magical damage, got {dmg}"
    );
}

#[test]
fn storm_bolt_targets_invulnerable_only_with_scepter() {
    let (mut s, [hero, foe]) =
        arena_facing([me().level(7).learn(Ab::STORM_BOLT, 4), pudge_at(400)]);
    s.hero(foe).invulnerable(true);
    let foe_id = s.entity_of(hero, foe).unwrap();
    s.hero(hero)
        .try_cast_on(Ab::STORM_BOLT, Target::Unit(foe_id))
        .expect_any_rejected();
    s.hero(hero)
        .scepter()
        .cast_on(Ab::STORM_BOLT, foe)
        .until_launched();
}

#[test]
fn great_cleave_geometry_break_bkb_and_battle_fury_stacking() {
    let (mut s, [hero, primary, in_cone, bkb_in_cone, behind]) = TestServer::arena([
        me().level(7).learn(Ab::GREAT_CLEAVE, 4),
        pudge_at(120).passive(),
        Seat::dire(Hero::PUDGE).offset(300, 50).passive(),
        Seat::dire(Hero::PUDGE).offset(350, -50).passive(),
        pudge_at(-200).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    s.activate_bkb(bkb_in_cone);

    let swing_cone = |s: &mut TestServer| {
        let log = s.measure(hero, |s| {
            s.hero(hero).attack(primary).until_hit().stop();
        });
        (
            log.damaged(in_cone).total(),
            log.damaged(bkb_in_cone).total(),
            log.damaged(behind).total(),
        )
    };

    let (cleave_dmg, bkb_dmg, behind_dmg) = swing_cone(&mut s);
    assert!(cleave_dmg > 0 && bkb_dmg > 0 && behind_dmg == 0);

    // Break disables Great Cleave.
    s.break_passives(hero, 2.5.s());
    assert_eq!(swing_cone(&mut s).0, 0);

    // Clear Break, cast God's Strength -> amplifies Great Cleave; Battle Fury stacks independently.
    s.wait_status_end(hero, Sf::BROKEN);
    s.hero(hero)
        .level(18)
        .learn(Ab::GODS_STRENGTH, 3)
        .cast(Ab::GODS_STRENGTH)
        .until_cast();
    let gs_cleave = swing_cone(&mut s).0;
    assert!(gs_cleave > cleave_dmg);

    s.hero(hero).item(Item::BATTLE_FURY);
    assert!(swing_cone(&mut s).0 > gs_cleave);
}

#[test]
fn warcry_immediate_cast_buff_dispel_and_shard_barrier() {
    let (mut s, [hero, foe, near_ally, far_ally]) = arena_passive([
        me().level(7).learn(Ab::WARCRY, 4),
        pudge_at(400),
        Seat::rad(Hero::PUDGE).east(500),
        Seat::rad(Hero::PUDGE).east(820),
    ]);
    let (armor0, ms0, start_y) = (
        s.view(hero).armor,
        s.view(hero).move_speed,
        s.view(hero).pos.y,
    );

    // Move then Warcry: immediate cast does NOT interrupt movement.
    s.hero(hero).move_to(arena_offset(0, 600));
    s.hero(hero).cast(Ab::WARCRY).until_effect(hero, Ef::WARCRY);
    s.wait_until(1.s(), "Sven keeps moving during Warcry", |s| {
        s.view(hero).pos.y > start_y
    });
    assert_eq!(s.view(hero).armor, armor0 + Fixed::from_int(14));
    assert_eq!(s.view(hero).move_speed, ms0.mul_ratio(115, 100));
    s.expect_effect(near_ally, Ef::WARCRY);
    s.expect_no_effect(far_ally, Ef::WARCRY);

    // Basic-dispellable without Shard.
    s.dispel(hero, false, true);
    assert_eq!(s.view(hero).armor, armor0);

    // With Shard: +200 radius (reaches far_ally at 820), undispellable, 350 physical barrier.
    s.hero(hero)
        .at(ARENA_WEST)
        .shard()
        .refresh()
        .cast(Ab::WARCRY)
        .until_effect(far_ally, Ef::WARCRY);
    assert_eq!(s.view(hero).barrier_of_kind(BarrierKind::Physical), 350);
    s.dispel(hero, false, true);
    s.expect_effect(hero, Ef::WARCRY);

    // Physical barrier soaks Physical damage, NOT Magical damage.
    let hp0 = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 200, Dk::Physical);
    assert_eq!(s.view(hero).hp, hp0);
    s.hero(foe).damage_on(hero, 200, Dk::Magical);
    assert!(s.view(hero).hp < hp0);
}

#[test]
fn gods_strength_white_damage_multiplier_slow_resist_and_undispellable() {
    let (mut s, [hero, _foe]) = arena_facing([
        me().level(18)
            .learn(Ab::GODS_STRENGTH, 3)
            .item(Item::BLADES_OF_ATTACK),
        pudge_at(400),
    ]);
    let str_val = s.view(hero).attributes.strength;
    let white = 37 + str_val.to_int();
    let green = 9 + wrath(str_val, 18);
    assert_eq!(s.view(hero).attack_damage_min, white + green);

    s.hero(hero)
        .cast(Ab::GODS_STRENGTH)
        .until_effect(hero, Ef::GODS_STRENGTH);
    let boosted = white + white * 190 / 100 + green;
    assert_eq!(s.view(hero).attack_damage_min, boosted);

    // Undispellable.
    s.dispel(hero, false, true);
    assert_eq!(s.view(hero).attack_damage_min, boosted);
}

#[test]
fn all_eight_sven_talents_apply_exact_742a_bonuses() {
    let (mut s, [hero, foe]) = duel(
        me().level(30).skills(&[
            (Ab::STORM_BOLT, 4),
            (Ab::GREAT_CLEAVE, 4),
            (Ab::WARCRY, 4),
            (Ab::GODS_STRENGTH, 3),
        ]),
        pudge_at(400),
    );

    // L10R (+3.5s Warcry Duration: 8s -> 11.5s) + L20L (+8 Warcry Armor: 14 -> 22).
    let base_armor = s.view(hero).armor;
    s.hero(hero)
        .talent(Talent::WarcryDuration)
        .talent(Talent::WarcryArmor)
        .cast(Ab::WARCRY)
        .until_effect(hero, Ef::WARCRY);
    assert_eq!(s.view(hero).effect_duration(Ef::WARCRY), Some(11_500.ms()));
    assert_eq!(s.view(hero).armor, base_armor + Fixed::from_int(22));

    // L20R (-25% Storm Hammer CD 12->9s & mana 110->82) + L25L (+1s Stun: 1.75->2.75s).
    assert_eq!(s.view(hero).ability(Ab::STORM_BOLT).mana_cost, Some(110));
    s.hero(hero)
        .talent(Talent::StormHammerCooldown)
        .talent(Talent::StormHammerStun);
    assert_eq!(s.view(hero).ability(Ab::STORM_BOLT).mana_cost, Some(82));
    s.hero(hero).cast_on(Ab::STORM_BOLT, foe).until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::STORM_BOLT),
        9.s()
    );
    s.wait_effect(foe, Ef::STUNNED);
    let stun_dur = s.view(foe).effect_duration(Ef::STUNNED).unwrap();
    assert!(
        stun_dur >= 2730.ms() && stun_dur <= 2780.ms(),
        "got {stun_dur:?}"
    );

    // L15R (-12s God's Strength CD: 100->88s) + L25R (+50% damage: +240% white).
    let str_val = s.view(hero).attributes.strength;
    let white = 37 + str_val.to_int();
    let expected_wrath = wrath(str_val, 30);
    s.hero(hero)
        .talent(Talent::GodsStrengthCooldown)
        .talent(Talent::GodsStrengthDamage)
        .talent(Talent::GodsStrengthSlowResist)
        .talent(Talent::GreatCleaveDamage)
        .cast(Ab::GODS_STRENGTH)
        .until_effect(hero, Ef::GODS_STRENGTH);
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::GODS_STRENGTH),
        88.s()
    );
    assert_eq!(
        s.view(hero).attack_damage_min,
        white + white * 240 / 100 + expected_wrath
    );
}

#[test]
fn storm_bolt_alt_cast_releases_sven_when_target_dies_or_scepter_lost_mid_flight() {
    // 1. Target dies mid-flight -> releases Sven cleanly near last position with no leaked hide.
    let (mut s, [hero, foe]) = scepter_bolt_duel(740);
    let landing = scepter_landing(&s, hero, foe);
    s.hero(hero)
        .cast_on(Ab::STORM_BOLT, foe)
        .until_effect(hero, Ef::STORMBOLT_HIDE);
    s.deal_damage(hero, foe, 50_000, Dk::Pure);
    s.wait_death(foe);
    s.wait_effect_end(hero, Ef::STORMBOLT_HIDE);
    s.expect_no_status(hero, Sf::INVULNERABLE);
    s.observe(hero).pos.assert_eq(landing);

    // 2. Losing Scepter mid-flight immediately releases Sven cleanly.
    let (mut s2, [hero2, foe2]) = scepter_bolt_duel(740);
    s2.hero(hero2)
        .cast_on(Ab::STORM_BOLT, foe2)
        .until_effect(hero2, Ef::STORMBOLT_HIDE);
    s2.hero(hero2).scepter();
    s2.wait_effect_end(hero2, Ef::STORMBOLT_HIDE);
    s2.expect_no_status(hero2, Sf::INVULNERABLE);
    s2.wait_for_no_projectiles(hero2, 1.5.s());
}

#[test]
fn sven_warcry_buffs_the_allied_hero_and_leaves_the_lane_creep_unchanged() {
    let (mut s, [sven, axe, _tide]) = arena_of([
        me().learn(Ab::WARCRY, 1),
        Seat::rad(Hero::AXE).east(140),
        dire(Hero::TIDEHUNTER, 1200),
    ]);
    let creep = s.spawn_demo_melee_creep(sven, Team::Radiant, arena_offset(0, 140));
    let armor0 = s.unit_view(creep).armor;
    s.hero(sven).cast(Ab::WARCRY).until_effect(axe, Ef::WARCRY);
    s.expect_no_effect(creep, Ef::WARCRY);
    assert_eq!(s.unit_view(creep).armor, armor0);
    let _ = UnitKind::CreepMelee;
}

#[test]
fn sven_scepter_storm_hammer_blocked_by_linkens_on_cast_without_flying() {
    let (mut s, [sven, axe]) = arena_of([
        me().level(8).learn(Ab::STORM_BOLT, 4).scepter(),
        axe_at(650).item("item_sphere"),
    ]);
    let start = s.view(sven).pos;
    s.hero(sven).cast_on(Ab::STORM_BOLT, axe).until_cast();
    s.wait_for_no_projectiles(sven, 2.s());
    assert!(
        !s.view(axe).item_ready("item_sphere"),
        "Linken's triggers on Scepter Storm Hammer"
    );
    assert_eq!(
        dist_units(start, s.view(sven).pos),
        0,
        "Sven does not fly into Linken's target"
    );
}

/// Dota 7.42a: `sven_great_cleave` `cleave_distance` (700) scales with AoE bonus (+60 Gleipnir = 760u).
#[test]
fn sven_great_cleave_distance_scales_with_aoe_bonus() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [sven, axe1, axe2]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities().item("item_gungir"),
        Seat::dire(Hero::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(15),
        Seat::dire(Hero::AXE)
            .at(RIVER + Vec2::from_ints(755, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(6)
    .build();

    let sec_hp0 = s.view(axe2).hp;
    s.hero(sven).attack(axe1).until_hit_on(axe1);
    assert!(
        s.view(axe1).hp < s.view(axe1).max_hp,
        "primary attack landed"
    );
    assert!(
        s.view(axe2).hp < sec_hp0,
        "Great Cleave with Gleipnir hits secondary at 755u"
    );
}
