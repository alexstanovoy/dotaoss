//! Non-oracle-replayable legacy tests for Templar Assassin (`npc_dota_hero_templar_assassin`).
//!
//! Retained intact for `dotaoss_testkit` VScript-exporter gaps:
//! - `psionic_trap_learn_order_spends_one_point_for_parent_and_link`: uses raw `Order::Learn`
//!   + `.view()` skill-point rejection assertion.
//! - `trap_cursor_cast_and_self_detonation_target_the_selected_traps`: `ToggleAuto` emits
//!   `CAST_TOGGLE_AUTO` instead of `CAST_TOGGLE_ALT`, and self-detonation uses raw `Order::Cast`
//!   on a summon's ability slot 0.
//! - `psionic_trap_does_not_block_camps_and_has_fragile_pips`: uses neutral camp spawn boxes
//!   + `vision_radius` check + Gem True Sight on hidden ward.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{AbilitySlot, ItemId, Order, Target};

fn me() -> Seat {
    Seat::rad(Hero::TEMPLAR_ASSASSIN)
}

#[test]
fn psionic_trap_learn_order_spends_one_point_for_parent_and_link() {
    let (mut s, [hero, _foe]) = arena_facing([me().level(6), pudge_at(400)]);
    for _ in 0..3 {
        s.hero(hero).learn_ability_order(Ab::REFRACTION);
    }
    for _ in 0..2 {
        s.hero(hero).learn_ability_order(Ab::MELD);
    }
    s.hero(hero).learn_ability_order(Ab::PSIONIC_TRAP);
    assert_eq!(s.view(hero).ability_level(Ab::PSIONIC_TRAP), Some(1));
    assert_eq!(s.view(hero).ability_level(Ab::PSIONIC_TRAP_SPRING), Some(1));
    let slot = s
        .view(hero)
        .abilities
        .iter()
        .position(|a| a.id == Ab::PSI_BLADES)
        .unwrap();
    assert!(
        !s.hero(hero)
            .try_order(Order::Learn {
                slot: AbilitySlot::new(slot as u8).expect("slot")
            })
            .is_accepted()
    );
    assert_eq!(s.view(hero).ability_level(Ab::PSI_BLADES), Some(0));
}

#[test]
fn trap_cursor_cast_and_self_detonation_target_the_selected_traps() {
    let (mut s, [hero, _foe]) =
        arena_facing([me().level(6).learn(Ab::PSIONIC_TRAP, 1), pudge_at(900)]);
    let far = arena_east(500);
    s.hero(hero)
        .cast_on(Ab::PSIONIC_TRAP, ARENA_WEST)
        .until_cast();
    let near = s.wait_summons(hero, Ab::PSIONIC_TRAP, 1)[0];
    s.hero(hero)
        .refresh()
        .cast_on(Ab::PSIONIC_TRAP, far)
        .until_cast();
    let far_trap = s
        .wait_summons(hero, Ab::PSIONIC_TRAP, 2)
        .into_iter()
        .find(|&u| u != near)
        .unwrap();

    s.hero(hero)
        .toggle_auto(Ab::PSIONIC_TRAP_SPRING)
        .cast_on(Ab::PSIONIC_TRAP_SPRING, far)
        .until_cast();
    assert!(s.try_unit_view(far_trap).is_none() && s.try_unit_view(near).is_some());

    s.unit(near).order(Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::None,
    });
    s.wait_gone(near);
}

#[test]
fn psionic_trap_does_not_block_camps_and_has_fragile_pips() {
    let camp = &dotaoss_core::map_of(DOTA_ID).camps[0];
    let at = camp.pos;
    let caster_at = camp.spawn_box.min - Vec2::from_ints(160, 0);
    let (mut s, [hero, foe]) = TestServer::arena([
        me().at(caster_at).level(6).learn(Ab::PSIONIC_TRAP, 1),
        Seat::dire(Hero::SVEN).at(east(caster_at, -120)),
    ])
    .at_game_time(59)
    .build();
    s.disarm_all(&[hero, foe], 10.s());

    s.hero(hero).cast_on(Ab::PSIONIC_TRAP, at).until_cast();
    let trap = s.wait_summons(hero, Ab::PSIONIC_TRAP, 1)[0];
    assert_eq!(
        s.unit_view(trap).vision_radius(),
        Some(Fixed::from_int(250))
    );

    s.spawn_neutrals();
    assert!(
        s.view_of(hero)
            .units()
            .any(|u| u.kind == UnitKind::CreepNeutral && u.pos.within(at, Fixed::from_int(500)))
    );

    s.hero(foe)
        .clear_modifiers(foe)
        .item(ItemId::GEM_OF_TRUE_SIGHT)
        .at(east(at, 80));
    s.advance(100.ms());
    s.hero(foe).attack(trap).until_hit();
    s.wait_gone(trap);
}
