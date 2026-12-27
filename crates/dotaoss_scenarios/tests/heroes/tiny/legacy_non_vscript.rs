//! Non-VScript legacy coverage for Tiny (structures, runes, ModifierSpec, exact_attack_speed).

use dotaoss_core::exact_attack_speed;
use dotaoss_proto::{ModifierSpec, RuneKind};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::TINY)
}

#[test]
fn tiny_tree_grab_damages_enemy_buildings_and_consumes_charges() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([me().level(7).learn(Ab::TINY_TREE_GRAB, 4), pudge_at(3000)])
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
        .expect("Dire tier-1 tower");
    let tower = s.unit_handle(hero, tower_id);
    let stand = east(tower_pos, -180);
    s.hero(hero).at(stand);

    // Ordinary hit on tower.
    let hp0 = s.unit_view(tower).hp;
    s.hero(hero).attack(tower).until_hit().stop();
    let ordinary = hp0 - s.unit_view(tower).hp;
    assert!(ordinary > 0);

    // Plant tree, grab it, hit tower -> deals >= 1.5x ordinary damage and drops charges 8 -> 7.
    let tree_spot = east(stand, -120);
    s.plant_tree(hero, tree_spot);
    s.hero(hero)
        .at(stand)
        .cast_on(Ab::TINY_TREE_GRAB, tree_spot)
        .until_effect(hero, Ef::TINY_TREE_GRAB);
    let hp1 = s.unit_view(tower).hp;
    s.hero(hero).attack(tower).until_hit().stop();
    let with_tree = hp1 - s.unit_view(tower).hp;
    assert!(
        with_tree >= ordinary * 3 / 2,
        "{with_tree} vs 1.5 * {ordinary}"
    );
    assert_eq!(s.view(hero).effect_stacks(Ef::TINY_TREE_GRAB), Some(7));
}

#[test]
fn tiny_grow_scales_total_attack_speed_with_fractional_precision() {
    let (mut s, [hero, _foe]) = duel(me().level(19).items(["item_moon_shard"; 2]), pudge_at(1200));
    let before = 85 + 2 * 140;
    assert_eq!(s.view(hero).attack_speed, Fixed::from_int(before));
    assert_eq!(
        exact_attack_speed(s.view(hero).as_view()),
        Fixed::from_int(before)
    );

    s.hero(hero).learn(Ab::TINY_GROW, 3);
    assert_eq!(s.view(hero).ability_level(Ab::TINY_GROW), Some(3));
    assert_eq!(
        exact_attack_speed(s.view(hero).as_view()),
        Fixed::from_int(before).mul_ratio(65, 100)
    );
    assert_eq!(s.view(hero).attack_speed.to_int(), before * 65 / 100);
}

#[test]
fn avalanche_resists_status_once() {
    let (mut s, [hero, foe]) = duel(me().learn(Ab::TINY_AVALANCHE, 1), pudge_at(350));
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, foe_pos)
        .until_effect(foe, Ef::TINY_AVALANCHE_STUN);
    let base_dur = s
        .view(foe)
        .effect_duration(Ef::TINY_AVALANCHE_STUN)
        .unwrap();

    // With 50% Status Resistance, Avalanche stun pulse duration is unchanged.
    s.wait_for_effect_end(foe, Ef::TINY_AVALANCHE_STUN, 3.s());
    s.hero(hero).refresh();
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let foe_pos2 = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::TINY_AVALANCHE, foe_pos2)
        .until_effect(foe, Ef::TINY_AVALANCHE_STUN);
    assert_eq!(
        s.view(foe)
            .effect_duration(Ef::TINY_AVALANCHE_STUN)
            .unwrap(),
        base_dur
    );
}

#[test]
fn tiny_tree_throw_applies_witch_blade_poison_beyond_melee_range() {
    let (mut s, [tiny, axe, hood]) = arena_of([
        me().learn(Ab::TINY_TREE_GRAB, 1).item(Item::WITCH_BLADE),
        axe_at(1200).passive(),
        Seat::rad(Hero::HOODWINK)
            .east(120)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1)
            .passive(),
    ]);
    let tree = arena_offset(10, 150);
    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, tree)
        .until_cast();
    s.wait_until(1.2.s(), "Acorn tree planted", |s| {
        s.view_of(tiny).planted_trees.iter().any(|t| t.pos == tree)
    });
    s.hero(tiny)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(tiny, Ef::TINY_TREE_GRAB);
    s.hero(axe).at(arena_east(550)).stop();
    let hp0 = s.view(axe).hp;
    s.hero(tiny)
        .cast_on(Ab::TINY_TOSS_TREE, axe)
        .until_damage_on(axe);
    assert!(s.view(axe).hp < hp0);
    s.expect_effect(axe, Ef::WITCH_BLADE_SLOW);
}

#[test]
fn tiny_avalanche_stun_ignores_status_resistance() {
    let (mut s, [tiny, axe]) = duel(me().learn(Ab::TINY_AVALANCHE, 1), axe_at(250));
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    let pos = s.view(axe).pos;
    s.hero(tiny).cast_on(Ab::TINY_AVALANCHE, pos);
    s.wait_status(axe, Sf::STUNNED);
    s.assert_stays(1.s(), "zero unstunned gaps during Avalanche", |s| {
        s.view(axe).has_status(Sf::STUNNED)
    });
}

#[test]
#[allow(clippy::float_arithmetic)]
fn tiny_insurmountable_slow_resistance_reduces_enemy_attack_speed_slows() {
    let (mut s, [tiny, phoenix]) = duel(
        me().level(30)
            .item("item_sange_and_yasha")
            .items(["item_hyperstone"; 2]),
        dire(Hero::PHOENIX, 400).learn(Ab::FIRE_SPIRITS, 4),
    );
    let str_val = f64::from(s.view(tiny).attributes.strength.raw) / f64::from(Fixed::ONE.raw);
    let insurm_sr = (str_val * 0.0015).clamp(0.0, 1.0);
    let total_sr = 1.0 - (1.0 - insurm_sr) * (1.0 - 0.30);
    let expected_lost = (140.0 * (1.0 - total_sr)).ceil() as i32;
    let as0 = s.view(tiny).attack_speed;

    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    s.wait_until(0.5.s(), "Launch Fire Spirit ready", |s| {
        s.view(phoenix)
            .try_ability(Ab::LAUNCH_FIRE_SPIRIT)
            .is_some()
    });
    let pos = s.view(tiny).pos;
    s.hero(phoenix)
        .cast_on(Ab::LAUNCH_FIRE_SPIRIT, pos)
        .until_effect(tiny, Ef::FIRE_SPIRIT_BURN);
    let as_lost = as0.to_int() - s.view(tiny).attack_speed.to_int();
    assert_eq!(as_lost, expected_lost);
}

#[test]
fn tiny_toss_can_land_an_allied_hero_at_a_visible_bounty_rune() {
    let (mut s, [tiny, axe, _]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            Seat::rad(Hero::TINY).at(ARENA_WEST).learn(Ab::TINY_TOSS, 1),
            Seat::rad(Hero::AXE).at(arena_offset(0, 90)),
            Seat::dire(Hero::SVEN).at(arena_east(900)),
        ])
        .build();
    s.spawn_rune(RuneKind::Bounty, ARENA_WEST);
    let rune_pos = s.full_view().rune_of_kind(RuneKind::Bounty).unwrap().pos;
    s.hero(tiny).at(rune_pos - Vec2::from_ints(430, 0));
    let tiny_pos = s.view(tiny).pos;
    s.hero(axe).at(tiny_pos + Vec2::from_ints(0, 90));
    let rune = *s.view_of(tiny).rune_of_kind(RuneKind::Bounty).unwrap();

    s.hero(tiny)
        .cast_on(Ab::TINY_TOSS, rune.id)
        .until_cast_within(1.5.s());
    s.wait_until(2.5.s(), "Toss lands Axe at bounty rune", |s| {
        s.view(axe).pos.within(rune.pos, Fixed::from_int(100))
    });
    assert!(s.view_of(tiny).runes.iter().any(|r| r.id == rune.id));
}
