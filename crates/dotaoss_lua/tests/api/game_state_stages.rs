use crate::support;
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{Keys, Limits, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, Order, ServerMsg, SlotId, Team};
#[test]
fn the_same_vm_observes_pregame_playing_and_postgame_at_the_final_tick() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    );
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "stages",
        b"local n=0; function Think() n=n+1; assert(GetGameState()==({4,5,6})[n]) end",
    )
    .unwrap();
    assert!(lua.think(&sessions[0]).unwrap().failures.is_empty());
    let command = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::StartGame,
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[command], &[]]).unwrap())
    {
        support::fold(session, stream);
    }
    assert!(lua.think(&sessions[0]).unwrap().failures.is_empty());
    local.world_mut().winner = Some(Team::Radiant);
    for (session, stream) in sessions.iter_mut().zip(local.restate()) {
        for message in stream {
            if matches!(message, ServerMsg::MatchOver { .. }) {
                session.ingest(message, &mut ()).unwrap();
            }
        }
    }
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert!(
        lua.think(&sessions[0]).is_err(),
        "a completed phase is only observed once at the same tick"
    );
}
