//! Internal Ability Draft and kit-gate oracle unit tests for Kez (`KEPT_INTERNAL`).
//! All behavioral Kez tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/kez.rs`.

use dotaoss_core::heroes::kez::{KATANA, SAI};
use dotaoss_proto::{AbilityId as Ab, AbilitySlot, EffectId as Ef, HeroId, Order, Target, Team};

use super::support::{HeroTestFixture, push_attack_hit};
use crate::game::{Entity, World, wire_id};

const ULTIMATE: u8 = 5;

fn kez(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::KEZ, enemy_offset);
    fx.set_level_and_skills(fx.hero, 18, []);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    for held in &mut book.slots {
        if KATANA.contains(&held.id) || SAI.contains(&held.id) {
            held.level = dotaoss_core::ability_def(held.id).unwrap().max_level;
        }
    }
    fx.world.refresh_stats();
    fx
}

fn hud(world: &World, hero: Entity) -> Vec<Ab> {
    let view = world.view(Team::Radiant);
    let unit = view.unit(wire_id(hero)).unwrap();
    unit.abilities.iter().map(|slot| slot.id).collect()
}

fn press(fx: &mut HeroTestFixture, hud: u8, target: Target) {
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot::new(hud).expect("slot fits"),
            target,
        },
    );
}

fn cooldown(world: &World, hero: Entity, id: Ab) -> u32 {
    let book = world.abilities.get(hero).unwrap();
    book.slots
        .iter()
        .find(|held| held.id == id)
        .unwrap()
        .cooldown
}

fn on_foe(fx: &HeroTestFixture) -> Target {
    Target::Unit(wire_id(fx.foe))
}

#[test]
fn a_drafted_echo_slash_works_without_a_discipline() {
    let mut fx = HeroTestFixture::drafted(
        [Ab::ECHO_SLASH, Ab::HEX, Ab::MANA_DRAIN],
        Ab::FINGER_OF_DEATH,
    );
    let shown = hud(&fx.world, fx.hero);
    assert!(shown.contains(&Ab::ECHO_SLASH));
    assert!(
        shown.contains(&Ab::FALCON_RUSH),
        "build-6997 Ability Draft exposes Kez's paired Sai action without Switch Discipline"
    );
    assert!(!shown.contains(&Ab::SWITCH_DISCIPLINE));
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|h| h.id == Ab::ECHO_SLASH)
        .for_each(|h| h.level = 1);
    let slot = fx.draft_slot(Ab::ECHO_SLASH);
    fx.draft_order(Order::Cast {
        slot: AbilitySlot::new(slot).expect("slot fits"),
        target: Target::None,
    });
    fx.step(10);
    // Rank 1's 21 s, set when the 0.2 s cast point ends, 4 ticks before the last step.
    assert_eq!(cooldown(&fx.world, fx.hero, Ab::ECHO_SLASH), 21 * 30 - 4);
}

#[test]
fn every_running_kez_spell_ticks_under_the_kit_gate_oracle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut fx = kez(300);
        press(&mut fx, 0, Target::None);
        fx.step(5);
        let target = on_foe(&fx);
        press(&mut fx, 1, target);
        fx.step(20);
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
        press(&mut fx, ULTIMATE, Target::None);
        fx.step(300);
        assert!(fx.world.kez.is_idle());
        fx.world.assert_carrier_index();
    });
}

#[test]
fn a_drafted_kazurai_katana_runs_no_hidden_shodo_sai() {
    let kit = [Ab::KAZURAI_KATANA, Ab::HEX, Ab::MANA_DRAIN];
    let mut fx = HeroTestFixture::drafted(kit, Ab::FINGER_OF_DEATH);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|h| h.id == Ab::KAZURAI_KATANA)
        .for_each(|h| h.level = 4);
    book.sync_linked_levels();
    assert_eq!(
        fx.world.carried_level(fx.hero, Ab::SHODO_SAI),
        4,
        "the counterpart rides along"
    );
    fx.world.transform.get_mut(fx.foe).unwrap().pos =
        fx.mid + dotaoss_proto::Vec2::from_ints(150, 0);
    for _ in 0..10 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 50);
    }
    assert!(!fx.has_effect(fx.foe, Ef::SHODO_SAI_MARK), "no hidden mark");
    assert!(
        fx.has_effect(fx.foe, Ef::KAZURAI_BLEED),
        "the drafted Katana still bleeds"
    );
}
