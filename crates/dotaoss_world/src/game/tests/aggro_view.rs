//! What a side is told of whom units fight, read back off the wire.

use dotaoss_core::MELEE_CREEP;
use dotaoss_proto::{ServerMsg, Team, Vec2, encode_frame_to_vec};

use crate::game::{World, wire_id};

use super::support::*;

#[test]
fn phase_observations_ignore_hidden_target_properties_for_every_stage() {
    use crate::game::{Action, ActionPhase, ActionState};
    use dotaoss_proto::{AbilityId, HeroId, ItemSlot, Target};
    const EYE: dotaoss_core::UnitDef = dotaoss_core::UnitDef {
        damage: 0,
        acquisition: 0,
        move_speed: 0,
        day_vision: 200,
        night_vision: 200,
        ..MELEE_CREEP
    };
    let mut world = World::new(&crate::KITS);
    let actor = seated_hero(&mut world, Vec2::from_ints(1000, 1000), HeroId::PUDGE);
    let target = world.spawn_unit(&MELEE_CREEP, Team::Neutral, Vec2::from_ints(1500, 1000));
    world.spawn_unit(&EYE, Team::Dire, Vec2::from_ints(1000, 1150));
    world.settle();
    let slot = crate::game::BookSlot::new(
        world
            .abilities
            .get(actor)
            .expect("book")
            .slots
            .iter()
            .position(|slot| slot.id == AbilityId::DISMEMBER)
            .expect("slot") as u8,
    );
    let at = Target::Unit(wire_id(target));
    for phase in [
        ActionPhase::Before { progress: 1000 },
        ActionPhase::During { progress: 1000 },
        ActionPhase::After { progress: 1000 },
    ] {
        for state in [
            ActionState::Ready,
            ActionState::Attack { target, phase },
            ActionState::CastAbility {
                slot,
                target: at,
                phase,
            },
        ] {
            world.action.insert(
                actor,
                Action {
                    state,
                    attack_cooldown: 0,
                    orb: None,
                },
            );
            assert!(world.shows(Team::Dire, actor));
            assert!(!world.shows(Team::Dire, target));
            let own = world.view(Team::Radiant);
            let watcher = world.view(Team::Dire);
            assert!(
                own.unit(wire_id(target)).is_some(),
                "caster side sees target"
            );
            assert!(
                watcher.unit(wire_id(target)).is_none(),
                "watcher does not see target"
            );
            assert_eq!(
                own.unit(wire_id(actor))
                    .expect("actor")
                    .action
                    .map(|a| (a.phase, a.phase_zero)),
                watcher
                    .unit(wire_id(actor))
                    .expect("actor")
                    .action
                    .map(|a| (a.phase, a.phase_zero)),
                "phase progress must not depend on whether the observer sees the target"
            );
            let dire_view = world.view(Team::Dire);
            let before =
                encode_frame_to_vec(&ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                    dire_view.tick,
                    Team::Dire,
                    dire_view,
                    Vec::new(),
                    Vec::new(),
                ))))
                .expect("frame");
            for change in 0..3 {
                let mut changed = world.clone();
                match change {
                    0 => {
                        changed
                            .stats
                            .get_mut(target)
                            .expect("stats")
                            .status_resist_bp = 5000
                    }
                    1 => {
                        changed.kind.insert(target, dotaoss_proto::UnitKind::Hero);
                        changed.hero.insert(target, HeroId::SHADOW_FIEND);
                    }
                    _ => {
                        changed.transform.get_mut(target).expect("position").pos =
                            Vec2::from_ints(1750, 1000);
                    }
                }
                assert!(!changed.shows(Team::Dire, target));
                let changed_view = changed.view(Team::Dire);
                assert_eq!(
                    before,
                    encode_frame_to_vec(&ServerMsg::Tick(Box::new(
                        dotaoss_proto::SideRecord::new(
                            changed_view.tick,
                            Team::Dire,
                            changed_view,
                            Vec::new(),
                            Vec::new(),
                        ),
                    )))
                    .expect("frame"),
                    "hidden property {change}, state {state:?}"
                );
            }
        }
    }
    {
        let bag = world.inventory.get_mut(actor).expect("inventory");
        bag.slots[0] = Some(fresh_stack(dotaoss_proto::ItemId::HEALING_SALVE, 1));
        bag.slots[1] = Some(fresh_stack(dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL, 1));
    }
    // Choosing a different item may not enter animation progress; channelled items name
    // themselves on enemy views while cast-point and backswing keep the item withheld.
    for phase in [
        ActionPhase::Before { progress: 1000 },
        ActionPhase::During { progress: 1000 },
        ActionPhase::After { progress: 1000 },
    ] {
        let mut observed = None;
        for (slot, item_id) in [
            (ItemSlot::of::<0>(), dotaoss_proto::ItemId::HEALING_SALVE),
            (
                ItemSlot::of::<1>(),
                dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
            ),
        ] {
            world.action.insert(
                actor,
                Action {
                    state: ActionState::UseItem {
                        slot,
                        target: at,
                        phase,
                    },
                    attack_cooldown: 0,
                    orb: None,
                },
            );
            let view = world.view(Team::Dire);
            let now = view.unit(wire_id(actor)).expect("actor").action;
            if matches!(phase, ActionPhase::During { .. }) {
                assert_eq!(
                    now.and_then(|a| a.inflictor),
                    Some(dotaoss_proto::Inflictor::Item(item_id)),
                    "enemy channel in sight must name the channelled item"
                );
            } else {
                assert_eq!(
                    now.and_then(|a| a.inflictor),
                    None,
                    "enemy cast-point and backswing must withhold the item inflictor"
                );
            }
            if let Some(previous) = observed {
                let timing = |a: Option<dotaoss_proto::UnitActionView>| {
                    a.map(|a| (a.began, a.phase, a.phase_zero))
                };
                assert_eq!(
                    timing(previous),
                    timing(now),
                    "item choice must not enter animation progress"
                );
            } else {
                observed = Some(now);
            }
        }
    }
}

#[test]
fn sixty_idle_visible_units_pay_only_the_absent_phase_tag() {
    let mut world = World::new(&crate::KITS);
    for n in 0..60 {
        world.spawn_unit(
            &MELEE_CREEP,
            Team::Radiant,
            Vec2::from_ints(1000 + n * 40, 1000),
        );
    }
    world.settle();
    let view = world.view(Team::Radiant);
    assert_eq!(view.units.len(), 60);
    let actual: usize = view
        .units
        .iter()
        .map(|unit| encode_frame_to_vec(unit).expect("unit").len())
        .sum();
    let legacy: usize = view
        .units
        .iter()
        .map(|unit| {
            let mut unit = unit.clone();
            unit.action = None;
            encode_frame_to_vec(&unit).expect("unit").len() - 1
        })
        .sum();
    assert_eq!(
        actual - legacy,
        60,
        "one byte per real idle unit, not a populated idle record"
    );
}
