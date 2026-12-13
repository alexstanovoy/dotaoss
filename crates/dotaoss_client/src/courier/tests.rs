use super::*;
use crate::session::tests::{test_match_info, test_shop_zone, unit_row, view_at};
use crate::{MatchStatic, SessionOptions};
use dotaoss_proto::{AbilityView, Aim, SlotId, UnitKind, UnitView};

fn ability(id: AbilityId, level: u8) -> AbilityView {
    AbilityView {
        alternate_action: None,
        enabled: None,
        visible: true,
        id,
        level: Some(level),
        max_level: 1,
        cooldown_left: 0,
        mana_cost: Some(0),
        range: Some(0),
        aim: Aim::Own,
        passive: false,
        on: false,
        learnable: None,
        charges: 0,
        charge_restore_left: 0,
        courier_role: dotaoss_core::ability_def(id).and_then(|def| def.courier_role),
    }
}

fn session_with_courier(statics: &std::sync::Arc<MatchStatic>, courier: UnitView) -> ClientSession {
    let mut session =
        ClientSession::seat(statics.clone(), SlotId(0), None, SessionOptions::default()).unwrap();
    let hero = unit_row(1, UnitKind::Hero, 600);
    session
        .ingest_snapshot(view_at(1, vec![hero, courier]), &mut ())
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
    let statics = MatchStatic::new(&test_match_info()).unwrap();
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
                    slot: AbilitySlot(slot),
                    target: Target::None
                },
            ))
        );
    }
    assert_eq!(CourierCommand::GoToSecretShop.order(&session), None);
}

#[test]
fn secret_shop_command_moves_to_the_announced_shop_nearest_home() {
    let mut info = test_match_info();
    let near = test_shop_zone(2000, 2000);
    let far = test_shop_zone(6000, 6000);
    info.fountains[0] = near.pos;
    info.secret_shops = vec![far, near.clone()];
    let statics = MatchStatic::new(&info).unwrap();
    let courier = unit_row(2, UnitKind::Courier, 100);
    let id = courier.id;
    let session = session_with_courier(&statics, courier);
    assert_eq!(
        CourierCommand::GoToSecretShop.order(&session),
        Some(IssuedOrder::courier(
            id,
            Order::Move {
                target: Target::Pos(near.pos)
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
fn courier_commands_resolve_slots_by_courier_role_without_matching_ability_id() {
    let mut courier = unit_row(2, UnitKind::Courier, 100);
    let mut deliver = ability(AbilityId(9999), 1);
    deliver.courier_role = Some(CourierAbilityRole::Deliver);
    let mut burst = ability(AbilityId(9998), 1);
    burst.courier_role = Some(CourierAbilityRole::SpeedBurst);
    courier.abilities = vec![deliver, burst];
    let id = courier.id;
    let statics = MatchStatic::new(&test_match_info()).unwrap();
    let session = session_with_courier(&statics, courier);
    assert_eq!(
        CourierCommand::Deliver.order(&session),
        Some(IssuedOrder::courier(
            id,
            Order::Cast {
                slot: AbilitySlot(0),
                target: Target::None,
            },
        ))
    );
    assert_eq!(
        CourierCommand::SpeedBurst.order(&session),
        Some(IssuedOrder::courier(
            id,
            Order::Cast {
                slot: AbilitySlot(1),
                target: Target::None,
            },
        ))
    );
}
