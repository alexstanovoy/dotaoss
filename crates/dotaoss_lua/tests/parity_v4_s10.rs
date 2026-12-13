//! Dota 7.42a Workshop bot API contract parity RED E2E tests (part 10/15).

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_lua::{Limits, ModuleBank, ScriptKind};
use dotaoss_proto::{Cheat, Order, SlotId, Team, Vec2};

/// S10-21: An invalidated Workshop unit handle (enemy entered fog -> `IsNull() == true`,
/// backed by `INVALID_UNIT`) must be treated as a null handle by `Action_AttackUnit`
/// (`names_no_unit`), NOT pass `INVALID_UNIT` to `request_action(Replace)` and clobber
/// the bot's active `Action_MoveToLocation`.
#[test]
fn retired_workshop_unit_handle_does_not_clobber_active_bot_action() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let arena = Vec2::from_ints(8000, 5000);
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: arena },
        })],
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: arena + Vec2::from_ints(300, 0),
            },
        })],
    );

    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");
    let source = r#"
        local cached_enemy = nil
        function Think()
            local bot = GetBot()
            if cached_enemy == nil then
                local enemies = bot:GetNearbyHeroes(1600, true, BOT_MODE_NONE)
                assert(#enemies >= 1, 'enemy hero must be visible on tick 1')
                cached_enemy = enemies[1]
            else
                assert(cached_enemy:IsNull(), 'cached enemy must be invalidated after entering fog')
                bot:Action_MoveToLocation(Vector(0, 0, 0))
                assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_MOVE_TO, 'bot must have BOT_ACTION_TYPE_MOVE_TO queued before calling Action_AttackUnit on null handle')
                bot:Action_AttackUnit(cached_enemy, false)
                assert(
                    bot:GetCurrentActionType() == BOT_ACTION_TYPE_MOVE_TO,
                    'S10-21: Action_AttackUnit on retired Workshop handle (IsNull==true) must no-op like nil and preserve BOT_ACTION_TYPE_MOVE_TO, got action_type=' .. tostring(bot:GetCurrentActionType())
                )
            end
        end
    "#;
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "retired_unit_handle",
        source.as_bytes(),
    )
    .expect("script");

    // Tick 1: cache visible enemy handle and issue MoveToLocation.
    let turn1 = lua.think(&sessions[0]).expect("tick 1 think");
    support::assert_ran_clean(&turn1);
    let move_orders = turn1.bots[0].orders.clone();
    support::step_issued(&mut local, &mut sessions, 0, &move_orders);

    // Move enemy far into fog so `cached_enemy` retires to `INVALID_UNIT`.
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: Vec2::from_ints(14000, 14000),
            },
        })],
    );
    support::advance_sessions(&mut local, &mut sessions, 2);

    // Tick 2: calling `Action_AttackUnit(cached_enemy, false)` must be a no-op, not replace the MoveTo action.
    let turn2 = lua.think(&sessions[0]).expect("tick 2 think");
    support::assert_ran_clean(&turn2);
}
