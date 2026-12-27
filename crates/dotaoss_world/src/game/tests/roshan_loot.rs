//! Roshan's loot through real match, attack, inventory and death paths.
use super::support::*;
use crate::game::World;
use dotaoss_proto::{DamageKind, ItemId, MapId, ObjectiveKind, ObjectiveSet};

fn match_with_roshan() -> World {
    let mut cfg = config_on(MapId(0));
    cfg.rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan);
    cfg.rules.runes = dotaoss_proto::RuneSet::NONE;
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.creeps_halted = true;
    world
}

fn kill(world: &mut World) {
    let boss = world.lairs[0].unit.expect("boss");
    world.push_hit(world.seats[0].unit, boss, 100_000, DamageKind::Pure, None);
    world.step();
}
fn loot(world: &World, item: ItemId) -> crate::game::Entity {
    world
        .entities
        .iter()
        .find(|entity| {
            world
                .loot
                .get(*entity)
                .is_some_and(|held| held.0.id == item)
        })
        .expect("drop")
}
fn take_aegis(world: &mut World) -> (crate::game::Entity, usize) {
    use dotaoss_proto::{Order, Vec2};
    let dropped = loot(world, ItemId::AEGIS);
    let hero = world.seats[0].unit.expect("hero");
    world.transform.get_mut(hero).expect("hero").pos =
        world.pos(dropped).expect("loot") + Vec2::from_ints(50, 0);
    world.settle();
    seat_order(
        world,
        Order::Take {
            target: dotaoss_proto::TakeTarget(crate::game::wire_id(dropped)),
        },
    );
    run(world, 2);
    let at = world
        .inventory
        .get(hero)
        .expect("bag")
        .slots
        .iter()
        .position(|slot| slot.is_some_and(|held| held.id == ItemId::AEGIS))
        .expect("picked up");
    (hero, at)
}

#[test]
fn expiry_on_the_lethal_tick_precedes_reincarnation_and_counts_an_ordinary_death() {
    use dotaoss_proto::EventKind;
    let mut world = match_with_roshan();
    kill(&mut world);
    let (hero, slot) = take_aegis(&mut world);
    world.inventory.get_mut(hero).expect("bag").slots[slot]
        .as_mut()
        .expect("aegis")
        .life = 1;
    world.push_hit(None, hero, 100_000, DamageKind::Pure, None);
    let events = world.step();
    assert_eq!(world.seats[0].deaths, 1);
    assert!(world.seats[0].reincarnating_at.is_none());
    assert!(
        events.iter().any(
            |e| matches!(e.kind(),EventKind::Died {unit,..} if unit==crate::game::wire_id(hero))
        )
    );
}

#[test]
fn physical_inventory_copied_sale_marks_never_pay_gold_including_on_the_illusion_expiry_tick() {
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::{SlotId, Vec2};
    for expires_now in [false, true] {
        let cfg = config_on(dotaoss_proto::MapId(0));
        let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
        let hero = world.seats[0].unit.expect("stood up");
        hand_item(&mut world, hero, ItemId::BOOTS, 1);
        world.transform.get_mut(hero).expect("hero").pos = Vec2::from_ints(8000, 9600);
        world.settle();
        assert!(world.sell_item(SlotId::of::<0>(), hero, 0));
        assert!(slot_of(&world, hero, 0).expect("Boots").for_sale);
        world.make_rune_illusions(hero);
        let copy = world
            .entities
            .iter()
            .find(|e| world.illusion.get(*e).is_some())
            .expect("copy");
        world.transform.get_mut(copy).expect("copy").pos = world.map.fountains[0];
        if expires_now {
            for modifier in world.modifiers.get_mut(copy).expect("modifiers").iter_mut() {
                if modifier.kind == ModifierKind::Illusion {
                    modifier.ticks_left = crate::game::OptTicks::some(1);
                }
            }
        }
        world.settle();
        let gold = world.seats[0].gold;
        world.step();
        assert_eq!(
            world.seats[0].gold, gold,
            "copied sale mark, expiry={expires_now}"
        );
        world.transform.get_mut(hero).expect("hero").pos = world.map.fountains[0];
        world.step();
        assert!(
            world.seats[0].gold > gold,
            "the original marked item really sells"
        );
        assert!(
            !world
                .inventory
                .get(hero)
                .expect("real bag")
                .held()
                .any(|s| s.id == ItemId::BOOTS)
        );
    }
}
