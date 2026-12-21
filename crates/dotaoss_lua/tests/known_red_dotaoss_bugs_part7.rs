//! Workshop Bot API coverage for returning a courier during a secret-shop errand.

mod support;

use dotaoss_lua::{ScriptKind, TeamTurn};
use dotaoss_proto::{HeroId, SlotId, Team, UnitKind};

/// One Think of `COURIER_ACTION_RETURN` after `COURIER_ACTION_SECRET_SHOP`, with the courier on the
/// road to the secret shop (`at_shop == false`) or standing at it.
fn courier_return_during_secret_shop_errand(at_shop: bool) -> TeamTurn {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    let place = if at_shop {
        "at the secret shop"
    } else {
        "on the way to the secret shop"
    };
    let source = format!(
        r#"
        local frames = 0
        function Think()
            frames = frames + 1
            local courier = GetCourier(0)
            assert(courier ~= nil, "courier must exist")
            if frames == 1 then
                assert(GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_SECRET_SHOP))
                return
            end
            local state = GetCourierState(courier)
            assert(
                state == COURIER_STATE_GOING_TO_SECRET_SHOP or state == COURIER_STATE_AT_SECRET_SHOP,
                "setup: the errand must be under way, got state " .. tostring(state)
            )
            local ok = GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_RETURN)
            assert(ok == true, "COURIER_ACTION_RETURN {place} must succeed, got " .. tostring(ok))
        end
        "#
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "wsb_courier_return_errand",
        source.as_bytes(),
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("errand ordered"));
    support::advance(&mut sessions[0], |view| {
        if at_shop {
            let shop = dotaoss_core::map_of(dotaoss_core::DOTA_ID).secret_shops[0].pos;
            let courier = view
                .units
                .iter_mut()
                .find(|unit| unit.team == Team::Radiant && unit.kind == UnitKind::Courier)
                .expect("own courier");
            courier.pos = shop;
        }
    });
    lua.think(&sessions[0]).expect("return ordered")
}

/// Dota 7.42a wrongly refuses RETURN in every state. The courier must accept it
/// both on the way to the secret shop and after arriving.
#[test]
fn dotaoss_bug_courier_return_is_refused_during_a_secret_shop_errand() {
    let home =
        dotaoss_core::fountain_pos(dotaoss_core::map_of(dotaoss_core::DOTA_ID), Team::Radiant);
    for at_shop in [false, true] {
        let turn = courier_return_during_secret_shop_errand(at_shop);
        support::assert_ran_clean(&turn);
        let [order] = turn.bots[0].orders.as_slice() else {
            panic!("expected one return order (at_shop = {at_shop})");
        };
        assert!(order.unit_selector().is_some());
        assert_eq!(
            order.unit_order().cloned().expect("unit order"),
            dotaoss_proto::Order::Move {
                target: dotaoss_proto::NavTarget::Pos(home),
            },
            "COURIER_ACTION_RETURN must emit a courier move-to-fountain order (at_shop = {at_shop})"
        );
    }
}
