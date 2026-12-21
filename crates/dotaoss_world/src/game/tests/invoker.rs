//! Internal Ability Draft, kit-gate oracle, and shared respawn helper for Invoker (`KEPT_INTERNAL`).
//! All behavioral Invoker tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/invoker.rs`.

use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{AbilityId as Ab, AbilitySlot, EffectId as Ef, HeroId, Order, Target, Team};

use super::support::{HeroTestFixture, stats_of};
use crate::game::{Entity, World, wire_id};

const QUAS: u8 = 0;
const WEX: u8 = 1;
const EXORT: u8 = 2;
const FRONT: u8 = 3;
const INVOKE: u8 = 5;
const INVOKE_ENTRY: usize = 3;

fn invoker(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::INVOKER, enemy_offset);
    fx.set_level_and_skills(fx.hero, 25, [7, 7, 7]);
    let disarm = dotaoss_core::ModifierKind::Disarmed;
    fx.world
        .apply_ability_mod(fx.hero, disarm, None, Ab::INVOKE, None);
    fx.world.refresh_stats();
    fx
}

fn press(fx: &mut HeroTestFixture, hud: u8, target: Target) {
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot::new(hud).expect("slot fits"),
            target,
        },
    );
    fx.step(1);
}

fn refill(fx: &mut HeroTestFixture) {
    let max = stats_of(&fx.world, fx.hero).max_mana;
    fx.world.mana.get_mut(fx.hero).unwrap().mana = max;
}

fn invoke(fx: &mut HeroTestFixture, orbs: [u8; 3]) {
    for orb in orbs {
        press(fx, orb, Target::None);
    }
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[INVOKE_ENTRY].cooldown = 0;
    press(fx, INVOKE, Target::None);
}

fn hud(world: &World, hero: Entity) -> Vec<Ab> {
    let view = world.view(Team::Radiant);
    let unit = view.unit(wire_id(hero)).unwrap();
    unit.abilities.iter().map(|slot| slot.id).collect()
}

fn at_foe(fx: &HeroTestFixture) -> Target {
    Target::Pos(fx.pos(fx.foe))
}

#[test]
fn a_drafted_invoke_works_with_the_orbs_its_drafter_holds() {
    let mut fx = HeroTestFixture::drafted(
        [Ab::QUAS, Ab::BERSERKERS_CALL, Ab::BATTLE_HUNGER],
        Ab::INVOKE,
    );
    let shown = hud(&fx.world, fx.hero);
    assert_eq!(shown[3..6], [Ab::EMPTY, Ab::EMPTY, Ab::INVOKE]);
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
    let quas = fx.draft_slot(Ab::QUAS);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|held| held.id == Ab::QUAS)
        .for_each(|held| held.level = 4);
    fx.world.level.insert(fx.hero, crate::game::Level(10));
    for _ in 0..3 {
        fx.draft_order(Order::Cast {
            slot: AbilitySlot::new(quas).expect("slot fits"),
            target: Target::None,
        });
        fx.step(1);
    }
    fx.draft_order(Order::Cast {
        slot: AbilitySlot::new(INVOKE).expect("slot fits"),
        target: Target::None,
    });
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[3], Ab::COLD_SNAP);
    let foe = wire_id(fx.foe);
    fx.draft_order(Order::Cast {
        slot: AbilitySlot::new(FRONT).expect("slot fits"),
        target: Target::Unit(foe),
    });
    fx.step(5);
    assert!(fx.has_effect(fx.foe, Ef::COLD_SNAP));
}

#[test]
fn every_running_spell_ticks_under_the_kit_gate_oracle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut fx = invoker(500);
        for orbs in [[QUAS, QUAS, QUAS], [WEX, WEX, WEX], [QUAS, WEX, EXORT]] {
            invoke(&mut fx, orbs);
            refill(&mut fx);
            let target = if orbs[0] == QUAS && orbs[1] == QUAS {
                Target::Unit(wire_id(fx.foe))
            } else {
                at_foe(&fx)
            };
            press(&mut fx, FRONT, target);
            fx.step(5);
        }
        fx.step(200);
        assert!(fx.world.invoker.is_idle());
        fx.world.assert_carrier_index();
    });
}
