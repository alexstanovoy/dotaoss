//! Dota 7.42a Lua bot runtime parity RED E2E tests (`pv4-s03`).
//!
//! Covers:
//! - Workshop-layout courier `ActionQueue_AttackUnit` bypassing the courier
//!   attack restriction enforced by `Action_AttackUnit` (`S03-35`).

mod support;

use bota_lua::{Limits, ModuleBank, ScriptKind};
use bota_proto::{Cheat, HeroId, Order, SlotId, Team, Vec2};

/// S03-35: In Workshop bot layout, couriers cannot attack units: `Action_AttackUnit` raises an
/// error on a courier handle, so `ActionQueue_AttackUnit` must reject courier attack requests as
/// well instead of queuing an attack action on the courier.
#[test]
fn workshop_courier_cannot_queue_attack_unit() {
    let (mut local, mut sessions) = support::local_for_heroes_with_cheats(&[
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::AXE),
    ]);

    // Teleport Dire hero right beside Radiant's fountain/courier so the courier can see an enemy.
    let courier_pos = sessions[0]
        .current()
        .expect("radiant snapshot")
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == bota_proto::UnitKind::Courier)
        .expect("radiant courier present")
        .pos;
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[bota_client_core::IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: courier_pos + Vec2::from_ints(150, 0),
            },
        })],
    );

    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");

    let script = r#"
        function Think()
            local courier = GetCourier(0)
            assert(courier ~= nil, 'courier handle must exist')
            local enemies = GetUnitList(UNIT_LIST_ENEMY_HEROES)
            assert(#enemies >= 1, 'enemy hero must be visible near courier')
            local enemy = enemies[1]

            local ok_direct = pcall(function()
                courier:Action_AttackUnit(enemy, false)
            end)
            assert(not ok_direct, 'Action_AttackUnit on Workshop courier must be rejected')

            local ok_queue = pcall(function()
                courier:ActionQueue_AttackUnit(enemy, false)
            end)
            assert(
                not ok_queue,
                'ActionQueue_AttackUnit on Workshop courier must be rejected just like Action_AttackUnit'
            )
        end
    "#;
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "workshop_courier_queue_attack",
        script.as_bytes(),
    )
    .expect("load script");

    let turn = lua.think(&sessions[0]).expect("run Think");
    support::assert_ran_clean(&turn);
}
