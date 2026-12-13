//! Dota 7.42a bot scripting parity and fog/ordering contract RED E2E tests for `dotaoss_lua`.

#![allow(clippy::too_many_lines)]

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_core::{DOTA_ID, item_by_key, map_of};
use dotaoss_lua::{Limits, ModuleBank, ScriptKind};
use dotaoss_proto::{Cheat, Order, RuneKind, SlotId, Team, Vec2};

fn workshop_team(source: &str, name: &str) -> dotaoss_lua::LuaTeam {
    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");
    lua.add_script(SlotId(0), ScriptKind::Takeover, name, source.as_bytes())
        .expect("script registered");
    lua
}

#[test]
fn workshop_retires_enemy_ability_and_item_handles_when_enemy_enters_fog() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let dire_spawn = sessions[1]
        .current()
        .expect("initial Dire snapshot")
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == dotaoss_proto::UnitKind::Hero)
        .expect("Dire hero")
        .pos;
    let mid = support::OPEN_MID;
    let phase = item_by_key("item_phase_boots").expect("Phase Boots ID");
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: mid },
        })],
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport {
                    at: mid + Vec2::from_ints(300, 0),
                },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Item { item: phase },
            }),
        ],
    );

    let script = r#"
        local saved_enemy, saved_ab, saved_item
        local phase = 0
        function Think()
            phase = phase + 1
            if phase == 1 then
                local enemies = GetBot():GetNearbyHeroes(1200, true, BOT_MODE_NONE)
                assert(#enemies == 1, "fixture: expected 1 visible enemy, got " .. tostring(#enemies))
                saved_enemy = enemies[1]
                saved_ab = saved_enemy:GetAbilityInSlot(0)
                saved_item = saved_enemy:GetItemInSlot(0)
                assert(saved_ab and not saved_ab:IsNull(), "fixture: visible enemy ability handle")
                assert(saved_item and not saved_item:IsNull(), "fixture: visible enemy item handle")
            else
                assert(saved_enemy:IsNull(), "fixture: enemy unit handle retired in fog")
                assert(saved_ab:IsNull(),
                    "enemy ability handle must retire (IsNull == true) when its owner enters fog")
                assert(saved_item:IsNull(),
                    "enemy item handle must retire (IsNull == true) when its owner enters fog")
            end
        end
    "#;
    let mut lua = workshop_team(script, "fog_handle_retirement");

    let turn1 = lua.think(&sessions[0]).expect("tick 1 think");
    support::assert_ran_clean(&turn1);

    // Move Dire hero back to Dire spawn (out of Radiant sight).
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: dire_spawn },
        })],
    );
    support::step_issued(&mut local, &mut sessions, 0, &[]);

    let turn2 = lua.think(&sessions[0]).expect("tick 2 think");
    support::assert_ran_clean(&turn2);
}

#[test]
fn action_queue_pickup_rune_emits_after_move_and_preserves_order_sequence() {
    let (mut local, mut sessions) =
        support::local_with_cheats(&[Team::Radiant, Team::Dire], DOTA_ID);
    let spot = map_of(DOTA_ID).rune_spots[0].at;
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport {
                    at: spot + Vec2::from_ints(150, 0),
                },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::SpawnRune {
                    kind: RuneKind::Haste,
                    at: spot,
                },
            }),
        ],
    );
    support::step_issued(&mut local, &mut sessions, 0, &[]);

    let script = r#"
        function Think()
            local bot = GetBot()
            local here = bot:GetLocation()
            bot:Action_MoveToLocation(Vector(here.x + 120, here.y, here.z))
            bot:ActionQueue_PickUpRune(RUNE_POWERUP_1)
        end
    "#;
    let mut lua = workshop_team(script, "queue_pickup_rune_ordering");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);

    let orders = &turn.bots[0].orders;
    assert_eq!(
        orders.len(),
        2,
        "fixture: expected 2 emitted orders (Move then queued Take), got {orders:?}"
    );
    assert!(
        matches!(orders[0].order, Order::Move { .. }) && !orders[0].queue,
        "first emitted order must be unqueued Move, got {orders:?}"
    );
    assert!(
        matches!(orders[1].order, Order::Take { .. }) && orders[1].queue,
        "second emitted order must be queued Take (not emitted before Move), got {orders:?}"
    );
}

#[test]
fn workshop_courier_cannot_bypass_attack_restriction_via_action_queue_attack_unit() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let mid = support::OPEN_MID;
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: mid },
        })],
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: mid + Vec2::from_ints(250, 0),
            },
        })],
    );

    let script = r#"
        function Think()
            local courier = GetCourier(0)
            local enemies = GetBot():GetNearbyHeroes(1200, true, BOT_MODE_NONE)
            assert(courier and #enemies == 1, "fixture: courier and visible enemy")
            local ok_direct = pcall(function() courier:Action_AttackUnit(enemies[1], true) end)
            assert(not ok_direct, "fixture: Workshop rejects courier Action_AttackUnit")
            local ok_queued = pcall(function() courier:ActionQueue_AttackUnit(enemies[1], true) end)
            assert(not ok_queued,
                "Workshop must also reject courier ActionQueue_AttackUnit")
        end
    "#;
    let mut lua = workshop_team(script, "courier_queue_attack_restriction");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}
