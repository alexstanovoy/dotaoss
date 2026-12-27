use crate::support;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{Order, SlotId, Team};

fn team(slots: &[u8], limits: Limits) -> LuaTeam {
    support::sf_slots_team(Team::Radiant, slots, limits)
}

#[test]
fn lua_shadow_fiend_plays_a_complete_match_through_real_orders() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(&[0], Limits::DEFAULT);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "bot_nevermore",
        include_bytes!("../scripts/duel.lua"),
    )
    .expect("script");
    let mut sent = 0;
    let mut winner = None;
    for _ in 0..dotaoss_core::SOLO_MID_TICK_CAP {
        let turn = lua.think(&sessions[0]).expect("tick");
        support::assert_ran_clean(&turn);
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
            .collect();
        sent += orders.len();
        let middle = dotaoss_proto::Vec2::from_ints(9216, 9216);
        let opponent = crate::support::issue(
            &mut sessions[1],
            IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(middle),
            }),
        );
        let streams = local.step(&[&orders, &[opponent]]).expect("real step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            winner = support::fold(session, stream).or(winner);
        }
        if winner.is_some() {
            break;
        }
    }
    assert!(sent > 0, "the Lua seat issued ordinary orders");
    assert!(winner.is_some(), "the match reached MatchOver");
}

#[test]
fn script_failure_keeps_its_issued_orders_and_scopes_are_isolated() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
    let mut lua = team(&[0, 2], Limits::DEFAULT);
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "first", b"own = 11 function Think() assert(own == 11) GetBot():Action_MoveToLocation(Vector(1,2,0)) error('failed think') end").expect("script");
    lua.add_script(SlotId::of::<2>(), ScriptKind::Takeover, "second", b"own = 22 function Think() assert(own == 22) GetBot():Action_MoveToLocation(Vector(3,4,0)) end").expect("script");
    let turn = lua.think(&sessions[0]).expect("tick");
    assert_eq!(
        turn.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9217, 9218))
        })]
    );
    assert_eq!(turn.bots[1].orders.len(), 1);
    assert_eq!(turn.failures.len(), 1);
    assert!(turn.failures[0].error.to_string().contains("failed think"));
}

#[test]
fn fuel_exhaustion_keeps_valid_prefix_orders_and_does_not_stall_other_seats() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
    let mut lua = team(
        &[0, 2],
        Limits::DEFAULT
            .with_fuel_per_call(500)
            .with_fuel_per_tick(10_000),
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "spin",
        b"function Think() GetBot():Action_MoveToLocation(Vector(1,2,0)) while true do end end",
    )
    .expect("script");
    lua.add_script(
        SlotId::of::<2>(),
        ScriptKind::Takeover,
        "other",
        b"function Think() GetBot():Action_MoveToLocation(Vector(3,4,0)) end",
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("tick");
    assert_eq!(
        turn.bots[0].orders,
        vec![IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(9217, 9218))
        })]
    );
    assert_eq!(turn.bots[1].orders.len(), 1);
    assert_eq!(turn.failures[0].fuel_exhaustions, 1);
}
