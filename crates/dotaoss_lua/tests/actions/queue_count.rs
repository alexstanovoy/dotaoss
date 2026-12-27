use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{Keys, Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, Order, SlotId, Team, Vec2};
fn reader(expected: usize) -> LuaTeam {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    );
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"queue_count",format!("function Think() assert(GetBot():NumQueuedActions()=={expected}); assert(not pcall(GetBot().NumQueuedActions,{{}})); end").as_bytes()).unwrap();
    lua
}
#[test]
fn a_fresh_script_controller_does_not_adopt_an_external_server_shift_queue() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    assert!(reader(0).think(&sessions[0]).unwrap().failures.is_empty());
    let position = sessions[0].own_hero().unwrap().pos;
    let first = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(position + Vec2::from_ints(1000, 0)),
        }),
    );
    let intent = IssuedOrder::hero(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(position + Vec2::from_ints(0, 1000)),
    })
    .queued();
    let second = crate::support::issue(&mut sessions[0], intent);
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[first, second], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert_eq!(sessions[0].own_hero().unwrap().queue().len(), 1);
    let turn = reader(0).think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    let stop = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[stop], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert_eq!(sessions[0].own_hero().unwrap().queue().len(), 0);
    assert!(reader(0).think(&sessions[0]).unwrap().failures.is_empty());
}
