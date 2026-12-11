//! Workshop Bot API divergences from the owner's ruling on `COURIER_ACTION_RETURN`.
//! Lives beside `wsb_dota_bug_courier_return_works_cleanly` in `crates/bota_lua/tests/api/dota_bugs.rs`
//! (that file's `use` lines are enough); verified RED on bota main dcc5f08a.
//!
//! Dota 7.42a (build 6997) answers `COURIER_ACTION_RETURN` with `false` in every courier state, a Valve
//! bug the owner ruled not to repeat (11.12). The passing sibling covers the courier at its base.

mod support;

use bota_lua::{ScriptKind, TeamTurn};
use bota_proto::{HeroId, SlotId, Team, UnitKind};

/// One Think of `COURIER_ACTION_RETURN` after `COURIER_ACTION_SECRET_SHOP`, with the courier on the
/// road to the secret shop (`at_shop == false`) or standing at it.
fn courier_return_during_secret_shop_errand(at_shop: bool) -> TeamTurn {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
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
        SlotId(0),
        ScriptKind::Takeover,
        "wsb_courier_return_errand",
        source.as_bytes(),
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("errand ordered"));
    support::advance(&mut sessions[0], |view| {
        if at_shop {
            let shop = bota_core::map_of(bota_core::DOTA_ID).secret_shops[0].pos;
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

/// Dota 7.42a refuses `COURIER_ACTION_RETURN` everywhere, a Valve bug the owner ruled not to
/// repeat, so the courier must come home from the secret-shop errand too. bota keeps a refusal for
/// a courier bound for or standing at the secret shop (`GOING_TO_SECRET_SHOP` / `AT_SECRET_SHOP`)
/// in `crates/bota_lua/src/api/couriers.rs:238` and pins it in `dota_conformance.rs`
/// (`a_courier_at_the_secret_shop_refuses_a_return_and_stays`), which the fix must retire.
#[test]
#[ignore = "pv3 RED: W05 private"]
fn bota_bug_courier_return_is_refused_during_a_secret_shop_errand() {
    for at_shop in [false, true] {
        let turn = courier_return_during_secret_shop_errand(at_shop);
        support::assert_ran_clean(&turn);
        assert!(
            !turn.bots[0].orders.is_empty(),
            "COURIER_ACTION_RETURN must emit a courier move-to-fountain order (at_shop = {at_shop})"
        );
    }
}
