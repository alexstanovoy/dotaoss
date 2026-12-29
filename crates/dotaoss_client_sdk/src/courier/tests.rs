use super::*;
use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
use crate::{MatchStatic, SessionOptions};
use dotaoss_proto::{AbilityId, AbilityView, Aim, OwnAbilityView, SlotId, UnitKind, UnitView};

fn ability(id: AbilityId, level: u8) -> AbilityView {
    AbilityView {
        id,
        level: Some(level),
        max_level: 1,
        aim: Aim::Own,
        passive: false,
        on: false,
        own: Some(OwnAbilityView {
            range: Some(0),
            enabled: true,
            ..OwnAbilityView::default()
        }),
    }
}

fn session_with_courier(statics: &std::sync::Arc<MatchStatic>, courier: UnitView) -> ClientSession {
    let mut session = ClientSession::seat(
        statics.clone(),
        SlotId::of::<0>(),
        None,
        SessionOptions::default(),
    )
    .unwrap();
    let hero = unit_row(1, UnitKind::Hero, 600);
    session
        .ingest_tick(side_record(view_at(1, vec![hero, courier])), &mut ())
        .unwrap();
    session
}

#[test]
fn cast_commands_resolve_a_reordered_live_courier_book() {
    let mut courier = unit_row(2, UnitKind::Courier, 100);
    courier.abilities = [
        AbilityId::SHIELD,
        AbilityId::DELIVER,
        AbilityId::BURST,
        AbilityId::RETURN_ITEMS,
        AbilityId::TAKE_STASH,
    ]
    .map(|id| ability(id, 1))
    .into();
    let id = courier.id;
    let mut info = test_match_info();
    info.map = dotaoss_core::DEMO_ID;
    let statics = MatchStatic::new(&info).unwrap();
    let session = session_with_courier(&statics, courier);
    for (command, slot) in [
        (CourierCommand::Deliver, 1),
        (CourierCommand::Retrieve, 4),
        (CourierCommand::ReturnToBase, 3),
        (CourierCommand::SpeedBurst, 2),
        (CourierCommand::Shield, 0),
        (CourierCommand::TransferItems, 1),
    ] {
        assert_eq!(
            command.order(&session),
            Some(IssuedOrder::courier(
                id,
                Order::Cast {
                    slot: AbilitySlot::new(slot).expect("courier slot fits"),
                    target: Target::None
                },
            ))
        );
    }
    assert_eq!(CourierCommand::GoToSecretShop.order(&session), None);
}

#[test]
fn return_to_base_command_uses_live_courier_return_stash_button() {
    let mut courier = unit_row(2, UnitKind::Courier, 100);
    courier.abilities = dotaoss_core::COURIER_ABILITIES
        .map(|id| ability(id, 1))
        .into();
    let id = courier.id;
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let session = session_with_courier(&statics, courier);
    let expected_slot = dotaoss_core::COURIER_ABILITIES
        .iter()
        .position(|&ab| ab == AbilityId::COURIER_RETURN_STASH)
        .expect("COURIER_RETURN_STASH is on the courier HUD") as u8;
    assert_eq!(
        CourierCommand::ReturnToBase.order(&session),
        Some(IssuedOrder::courier(
            id,
            Order::Cast {
                slot: AbilitySlot::new(expected_slot).expect("courier slot fits"),
                target: Target::None,
            },
        ))
    );
}

#[test]
fn secret_shop_command_moves_to_the_announced_shop_nearest_home() {
    let mut info = test_match_info();
    info.map = dotaoss_core::DOTA_ID;
    let statics = MatchStatic::new(&info).unwrap();
    let expected = statics
        .secret_shops()
        .iter()
        .min_by_key(|shop| shop.pos.distance_squared(statics.fountains()[0]))
        .expect("full map has secret shops")
        .pos;
    let courier = unit_row(2, UnitKind::Courier, 100);
    let id = courier.id;
    let session = session_with_courier(&statics, courier);
    assert_eq!(
        CourierCommand::GoToSecretShop.order(&session),
        Some(IssuedOrder::courier(
            id,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(expected)
            },
        ))
    );
}

#[test]
fn unavailable_courier_abilities_yield_no_order() {
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let mut courier = unit_row(2, UnitKind::Courier, 100);
    courier.abilities = vec![ability(AbilityId::SHIELD, 0)];
    let session = session_with_courier(&statics, courier);
    assert_eq!(CourierCommand::Shield.order(&session), None);
    assert_eq!(CourierCommand::SpeedBurst.order(&session), None);
    let spectator = ClientSession::spectator(statics, SessionOptions::default());
    assert_eq!(CourierCommand::Shield.order(&spectator), None);
}

#[test]
fn courier_commands_ignore_unknown_ability_ids() {
    let mut courier = unit_row(2, UnitKind::Courier, 100);
    courier.abilities = vec![ability(AbilityId(9999), 1), ability(AbilityId(9998), 1)];
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let session = session_with_courier(&statics, courier);
    assert_eq!(CourierCommand::Deliver.order(&session), None);
    assert_eq!(CourierCommand::SpeedBurst.order(&session), None);
}

/// An errand sends a courier somewhere else for good. A burst and a shield let it fly on.
#[test]
fn a_courier_called_away_can_be_sent_to_the_same_place_again() {
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let abilities = [
        (AbilityId::RETURN_ITEMS, false),
        (AbilityId::TAKE_STASH, false),
        (AbilityId::DELIVER, false),
        (AbilityId::COURIER_GO_TO_SECRET_SHOP, false),
        (AbilityId::COURIER_RETURN_STASH, false),
        (AbilityId::COURIER_TAKE_STASH_AND_TRANSFER, false),
        (AbilityId::COURIER_TRANSFER_TO_OTHER, false),
        (AbilityId::BURST, true),
        (AbilityId::SHIELD, true),
        (AbilityId::COURIER_AUTODELIVER, true),
    ];
    let roles = abilities.map(|(id, _)| dotaoss_core::courier_ability_role(id));
    let all = (0..=u16::MAX).map(|id| dotaoss_core::courier_ability_role(AbilityId(id)));
    for role in all.flatten() {
        assert!(roles.contains(&Some(role)), "{role:?} is not asked about");
    }
    for (id, flies_on) in abilities {
        let mut courier = unit_row(2, UnitKind::Courier, 100);
        courier.abilities = vec![ability(id, 1)];
        let body = courier.id;
        let mut session = session_with_courier(&statics, courier);
        let flight = IssuedOrder::courier(
            body,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(2000, 2000)),
            },
        );
        let hero = session.own_hero().expect("a hero").id;
        let aimed = dotaoss_core::ability_def(id).is_some_and(|def| def.aim == Aim::Unit);
        let cast = IssuedOrder::courier(
            body,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: if aimed {
                    Target::Unit(hero)
                } else {
                    Target::None
                },
            },
        );
        for order in [flight.clone(), cast] {
            let mut seat = session.seated().unwrap();
            let seen = seat.latest();
            seat.issue(order, seen, |_| Ok::<_, ()>(())).unwrap();
        }
        assert_eq!(session.ledger().repeats(flight), flies_on, "{id:?}");
    }
}
