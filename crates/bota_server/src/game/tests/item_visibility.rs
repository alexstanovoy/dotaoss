//! The owner knows a point it aimed at, even when its sight does not reach it.

use bota_proto::{EventKind, ItemId, ItemSlot, Order, Target, Team, Vec2};

use crate::game::World;

use super::support::*;

#[test]
fn a_nonmoving_point_use_tells_its_owner_the_destination_in_fog() {
    for side in [Team::Radiant, Team::Dire] {
        let mut world = World::new();
        let from = Vec2::from_ints(1000, 1000);
        let at = Vec2::from_ints(1900, 1000);
        let hero = seat_hero(&mut world, 0, side, from);
        hand_item(&mut world, hero, ItemId::BLOOD_GRENADE, 1);
        world.settle();
        assert!(
            !world.can_see_point(side, at),
            "the aim is beyond night vision"
        );
        let mut events = advance_validated(
            &mut world,
            None,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Pos(at),
            },
        );
        for _ in 0..90 {
            if events.iter().any(|event| {
                matches!(
                    event.kind(),
                    EventKind::ItemUsed {
                        item: ItemId::BLOOD_GRENADE,
                        ..
                    }
                )
            }) {
                break;
            }
            events.extend(world.step());
        }
        assert_eq!(
            world.pos(hero),
            Some(from),
            "throwing does not move the caster"
        );
        assert!(!world.can_see_point(side, at));
        let told = crate::game_loop::visible_events(&events, Some(side));
        let destination = told
            .iter()
            .find_map(|event| match event {
                EventKind::ItemUsed {
                    item: ItemId::BLOOD_GRENADE,
                    at,
                    ..
                } => Some(*at),
                _ => None,
            })
            .expect("one's own use was told");
        assert_eq!(destination, Some(at), "the owner knows its own aimed point");
    }
}

#[test]
fn invisible_hero_using_item_on_enemy_lit_ground_does_not_leak_item_used() {
    let mut world = World::new();
    let hidden_pos = Vec2::from_ints(1300, 1000);
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let invisible = seat_hero(&mut world, 1, Team::Dire, hidden_pos);
    hand_item(&mut world, invisible, ItemId::BLOOD_GRENADE, 1);
    world.put_modifier(
        invisible,
        crate::game::Modifier::new(
            bota_core::ModifierKind::RuneInvisibility,
            None,
            None,
            Some(600),
        ),
    );
    for held in &mut world.modifiers.get_mut(invisible).expect("mods").0 {
        if held.kind == bota_core::ModifierKind::RuneInvisibility {
            held.ticks_left = Some(600 - bota_core::INVISIBILITY_FADE_TICKS);
        }
    }
    world.settle();
    assert!(world.can_see_point(Team::Radiant, hidden_pos));
    assert!(!world.sees_now(Team::Radiant, invisible));

    let order = Order::Use {
        slot: ItemSlot(0),
        target: Target::Pos(Vec2::from_ints(1500, 1000)),
    };
    assert_eq!(
        world.validate_order(bota_proto::SlotId(1), None, &order),
        Ok(())
    );
    let mut events = world.advance_trusted(&[crate::game::Command {
        slot: bota_proto::SlotId(1),
        unit: None,
        queue: false,
        seq: 0,
        order,
    }]);
    let is_grenade = |e: &EventKind| {
        matches!(
            e,
            EventKind::ItemUsed {
                item: ItemId::BLOOD_GRENADE,
                ..
            }
        )
    };
    for _ in 0..30 {
        if events.iter().any(|e| is_grenade(&e.kind())) {
            break;
        }
        events.extend(world.step());
    }
    let dire_told = crate::game_loop::visible_events(&events, Some(Team::Dire));
    assert!(
        dire_told.iter().any(is_grenade),
        "owner side receives ItemUsed"
    );
    let radiant_told = crate::game_loop::visible_events(&events, Some(Team::Radiant));
    assert!(
        !radiant_told
            .iter()
            .any(|e| matches!(e, EventKind::ItemUsed { .. })),
        "enemy without unit sight must never receive ItemUsed: {radiant_told:?}"
    );
}
