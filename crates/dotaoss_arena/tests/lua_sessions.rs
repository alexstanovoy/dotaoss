//! A locally seated team and an independently serialized stream must agree.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::{AckPolicy, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_gym::{Game, GymError, LocalMessage, Match, MatchSpec, Player, Start};
use dotaoss_lua::{BotSeat, Limits, LuaTeam, ScriptKind, TeamTurn};
use dotaoss_proto::{
    HeroId, ItemSlot, LEN_PREFIX, MapId, Order, Pick, ServerMsg, SlotId, Target, Team,
    decode_payload, encode_frame_to_vec,
};
use std::sync::Arc;

fn fold(session: &mut BotSession, stream: impl IntoIterator<Item = ServerMsg>) {
    for message in stream {
        session.ingest(message, &mut ()).unwrap();
    }
}

fn host(team: Team, seats: &[BotSession]) -> LuaTeam {
    let bots: Vec<_> = seats
        .iter()
        .map(|session| BotSeat {
            slot: session.slot().unwrap(),
            hero: session.own_player().unwrap().hero,
        })
        .collect();
    let mut lua = LuaTeam::new(
        team,
        &bots,
        Limits::DEFAULT,
        dotaoss_lua::Keys {
            hash: [17, 19],
            random: 1,
        },
    )
    .unwrap();
    for bot in bots {
        lua.add_script(
            bot.slot,
            ScriptKind::Takeover,
            "=local_tick",
            b"
                function Think()
                    local bot = GetBot()
                    if bot:GetHealth() > 0 then bot:Action_ClearActions(true) end
                end
            ",
        )
        .unwrap();
    }
    lua
}

fn sessions(opening: Vec<Vec<ServerMsg>>) -> Vec<BotSession> {
    let ServerMsg::MatchStart { info } = &opening[0][0] else {
        panic!("match start")
    };
    let statics = MatchStatic::new(info).unwrap();
    opening
        .into_iter()
        .enumerate()
        .map(|(index, stream)| {
            let mut session = BotSession::seat(
                statics.clone(),
                SlotId::new(index as u8).expect("slot"),
                None,
                SessionOptions {
                    ack: AckPolicy::Never,
                    ..SessionOptions::default()
                },
            )
            .unwrap();
            fold(&mut session, stream.into_iter().skip(1).map(over_wire));
            session
        })
        .collect()
}

fn over_wire(msg: ServerMsg) -> ServerMsg {
    let bytes = encode_frame_to_vec(&msg).unwrap();
    decode_payload(&bytes[LEN_PREFIX..]).unwrap()
}

fn assert_turns(local: TeamTurn, wire: TeamTurn) {
    assert_eq!(local.failure_count(), 0, "{:?}", local.failures);
    assert_eq!(wire.failure_count(), 0, "{:?}", wire.failures);
    assert_eq!(local.hook_activity, wire.hook_activity);
    assert_eq!(local.bots.len(), wire.bots.len());
    for (local, wire) in local.bots.into_iter().zip(wire.bots) {
        assert_eq!(
            (local.slot, local.orders, local.chat),
            (wire.slot, wire.orders, wire.chat)
        );
    }
}

#[test]
fn local_lua_hosts_match_wire_teams_and_release_old_views() {
    let heroes = [
        HeroId::PUDGE,
        HeroId::AXE,
        HeroId::LINA,
        HeroId::SVEN,
        HeroId::MIRANA,
        HeroId::SHADOW_FIEND,
        HeroId::URSA,
        HeroId::JUGGERNAUT,
        HeroId::ANTIMAGE,
        HeroId::DROW_RANGER,
    ];
    let teams = [Team::Radiant, Team::Dire];
    let picks = heroes
        .into_iter()
        .enumerate()
        .map(|(seat, hero)| Pick {
            slot: SlotId::new(seat as u8).expect("slot"),
            team: teams[seat / 5],
            hero,
        })
        .collect();
    let spec = MatchSpec::new(MapId(0), picks, 7, 60);
    let mut game = Match::<Player>::start(&spec, Start::Fresh).unwrap();
    let (mut reference, opening) = Game::<Player>::new(&spec).unwrap();
    let mut wire = sessions(opening);
    let mut local_lua =
        teams.map(|team| host(team, &wire[5 * (team == Team::Dire) as usize..][..5]));
    let mut wire_lua =
        teams.map(|team| host(team, &wire[5 * (team == Team::Dire) as usize..][..5]));
    let mut history = Vec::new();
    for step in 0..8 {
        let order = (step == 0).then(|| {
            let order = IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            });
            let mut seat = wire[1].seated().unwrap();
            let seen = seat.latest();
            let mut issued = None;
            seat.issue_unchecked(order.clone(), seen, |outgoing| {
                issued = Some(outgoing.clone());
                Ok::<_, core::convert::Infallible>(())
            })
            .unwrap();
            let issued = issued.unwrap();
            assert_eq!(game.issue(SlotId::of::<1>(), order).unwrap(), issued.seq);
            issued
        });
        let mut orders = [&[][..]; 10];
        orders[1] = order.as_slice();
        game.advance(1).unwrap();
        reference
            .advance::<GymError>(&orders, &[], 1, |streams| {
                for (wire, stream) in wire.iter_mut().zip(streams.iter()) {
                    fold(
                        wire,
                        stream
                            .iter()
                            .cloned()
                            .map(LocalMessage::into_wire)
                            .map(over_wire),
                    );
                }
                Ok(())
            })
            .unwrap();
        for side in 0..2 {
            let range = side * 5..(side + 1) * 5;
            let first = game
                .session(SlotId::new(range.start as u8).expect("slot"))
                .unwrap();
            let view = first.current_arc().unwrap();
            let weak = Arc::downgrade(view);
            assert_eq!(view.view.viewer, Some(teams[side]));
            let turn = local_lua[side].think(first).unwrap();
            assert_turns(turn, wire_lua[side].think(&wire[range.start]).unwrap());
            for index in range {
                let session = game
                    .session(SlotId::new(index as u8).expect("slot"))
                    .unwrap();
                assert_eq!(session, &wire[index]);
                assert!(Arc::ptr_eq(view, session.current_arc().unwrap()));
                assert!(Arc::ptr_eq(
                    first.team_memory().unwrap(),
                    session.team_memory().unwrap()
                ));
            }
            // 5 per-seat ClientSession::current references + 1 shared TeamMemory::record reference.
            assert_eq!(weak.strong_count(), 6);
            history.push((step, weak));
        }
        assert_eq!(
            game.session(SlotId::of::<0>()).unwrap().item_use_refusals(),
            [const { None }; 2]
        );
        assert!(game.session(SlotId::of::<1>()).unwrap().item_use_refusals()[0].is_some());
        assert_eq!(
            game.session(SlotId::of::<5>()).unwrap().item_use_refusals(),
            [const { None }; 2]
        );
        assert!(history.iter().all(|(at, view)| {
            let expected = if *at == step {
                6
            } else if *at + 1 == step {
                5
            } else {
                0
            };
            view.strong_count() == expected
        }));
    }
}
