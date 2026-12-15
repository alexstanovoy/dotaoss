//! Internal engine-invariant unit tests for buyback world-hash sensitivity, modifier-cap
//! safety, waiting-queue detachment, and generational `PrdBank` slot reuse.
//! All behavioral buyback E2E tests live in `dotaoss_scenarios::contracts_economy`.

use dotaoss_core::{DEMO_ID, rules_for};
use dotaoss_proto::{
    Cheat, EffectId, Fixed, Order, OutgoingOrder, RulePreset, SlotId, Target, Vec2,
};

use crate::game::OrderDelay;
use crate::local::LocalMatch;

use super::support::{config_on, fiend_against_fiend};

fn demo_local() -> LocalMatch {
    let mut cfg = config_on(DEMO_ID);
    cfg.rules = rules_for(DEMO_ID, RulePreset::Default);
    cfg.picks = fiend_against_fiend();
    cfg.cheats = true;
    LocalMatch::new(&cfg, &[OrderDelay::NONE, OrderDelay::NONE])
        .expect("demo match")
        .0
}

fn step_radiant(local: &mut LocalMatch, seq: u32, order: Order) {
    let outgoing = OutgoingOrder {
        seq,
        unit: None,
        seen: dotaoss_proto::Tick::new(local.tick()),
        queue: false,
        order,
    };
    local.step(&[&[outgoing], &[]]).expect("step");
}

#[test]
fn a_touched_buyback_and_nothing_else_moves_the_world_fingerprint() {
    let mut touched = demo_local();
    let mut plain = demo_local();
    for _ in 0..5 {
        touched.step(&[&[], &[]]).expect("step");
        plain.step(&[&[], &[]]).expect("step");
    }
    assert_eq!(touched.world().hash(), plain.world().hash());
    step_radiant(
        &mut touched,
        1,
        Order::Cheat {
            cheat: Cheat::ResetBuyback,
        },
    );
    step_radiant(
        &mut plain,
        1,
        Order::Cheat {
            cheat: Cheat::Gold { amount: 0 },
        },
    );
    assert_eq!(touched.world().seats[0].gold, plain.world().seats[0].gold);
    assert_ne!(
        touched.world().hash(),
        plain.world().hash(),
        "the buyback's cooldown is part of the state"
    );
}

#[test]
fn movement_steal_at_max_modifiers_does_not_panic() {
    let mut local = demo_local();
    let world = local.world_mut();
    let hero = world.seats[0].unit.expect("hero");
    for i in 0..dotaoss_core::rules::MAX_MODIFIERS_PER_UNIT {
        world.put_modifier(
            hero,
            crate::game::Modifier::new(
                dotaoss_core::ModifierKind::BonusArmor {
                    armor: Fixed::from_int(1),
                    effect: EffectId(1 + i as u16),
                },
                None,
                None,
                None,
            ),
        );
    }
    let crozier = dotaoss_core::item_by_key("item_crellas_crozier").expect("crellas crozier");
    let stack = crate::game::ItemStack::bought(crozier, SlotId(0), 0).expect("stack");
    world.inventory.get_mut(hero).expect("bag").slots[0] = Some(stack);
    world.fill_pools(hero);
    world.settle();
    step_radiant(
        &mut local,
        1,
        Order::Use {
            slot: dotaoss_proto::ItemSlot(0),
            target: Target::None,
        },
    );
    local.world_mut().step();
}

#[test]
fn detach_body_clears_waiting_orders_and_prd_is_generational() {
    let mut local = demo_local();
    let world = local.world_mut();
    let hero = world.seats[0].unit.expect("hero");
    let mut waiting = crate::game::OrderQueue::default();
    waiting.push(crate::game::Queued {
        seq: 99,
        giver: None,
        layout_epoch: 0,
        order: Order::Move {
            target: Target::Pos(Vec2::from_ints(5000, 5000)),
        },
    });
    world.waiting.insert(hero, waiting);
    world.bury(vec![(hero, None)], &mut Vec::new());
    assert!(
        world.waiting.get(hero).is_none(),
        "detach_body must clear waiting orders on death"
    );
    let a = world.spawn();
    world.prd.insert(
        a,
        crate::game::PrdBank {
            evasion: Some(crate::game::PseudoRandom::new(world.rng.for_unit(
                crate::game::Purpose::Evasion,
                crate::game::wire_id(a),
                1,
            ))),
            ..Default::default()
        },
    );
    world.despawn(a);
    let b = world.spawn();
    assert_eq!(a.index(), b.index(), "slot reused");
    assert!(
        world.prd.get(b).is_none(),
        "reused slot inherits no PRD state"
    );
}
