//! Dota bot bindings exercised with ordinary local-match client streams.

mod support;

use bota_client_core::IssuedOrder;
use bota_lua::{Limits, ModuleBank, ScriptKind};
use bota_proto::{
    Audience, Body, Cheat, HeroId, Line, Order, Ping, PingAt, PingKind, SlotId, Speaker, Team, Vec2,
};

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn a_received_teammate_ping_is_returned_on_that_players_lua_handle() {
    let (mut local, opening) = support::opening(&[Team::Radiant, Team::Radiant, Team::Dire]);
    let mut sessions = support::sessions(opening, &[HeroId::SHADOW_FIEND; 3]);
    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Spot(Vec2::from_ints(8320, 8320)),
        }),
    };
    let step = local
        .step_with_lines(&[&[], &[], &[]], &[&[], std::slice::from_ref(&ping), &[]])
        .expect("ping tick");
    for (session, stream) in sessions.iter_mut().zip(step.streams) {
        support::fold(session, stream);
    }
    let heard = sessions[0]
        .recent_team_lines()
        .last()
        .expect("teammate ping on wire");
    assert_eq!(heard.from, Speaker::Seat(SlotId(1)));
    assert_eq!(heard.line, ping);
    assert_eq!(
        sessions[2].recent_team_lines().count(),
        0,
        "Dire must never receive the Radiant ping"
    );

    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "teammate_ping",
        br#"
        function Think()
            local ally = GetTeamMember(2)
            assert(ally and ally ~= GetBot(), 'second Radiant player must resolve')
            local p = ally:GetMostRecentPing()
            assert(p and p.normal_ping and p.time >= 0 and p.location.x == -896 and p.location.y == -896,
                'expected the received regular ping, got time=' .. tostring(p and p.time) ..
                ', normal_ping=' .. tostring(p and p.normal_ping) .. ', location=' .. tostring(p and p.location))
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think on the ping tick");
    support::assert_ran_clean(&turn);
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn dota_time_follows_the_match_clock_after_a_clock_advance() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::SetGameTime { seconds: 720 },
        })],
    );
    let session = &sessions[0];
    let view = session.current().expect("shifted game view");
    let horn = session.statics().metadata().rules.pregame_ticks;
    assert_eq!(
        (view.game_tick() - horn) / 30,
        720,
        "received match clock has advanced to 12:00"
    );

    // Rule (`WorldView::game_tick` doc): the clock shows the game tick less the pregame horn.
    let shown = f64::from(view.game_tick() - horn) / 30.0;
    let source = format!(
        r#"
        function Think()
            assert(GetGameState() == GAME_STATE_GAME_IN_PROGRESS,
                'the shifted match is in progress')
            local actual = DotaTime()
            assert(math.abs(actual - {shown:?}) < 1e-9,
                'expected DotaTime to read {shown:?} from the match clock, got ' .. tostring(actual))
        end
        "#
    );
    let mut lua = support::sf_team();
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "shifted_dota_clock",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(session).expect("think after clock advance");
    support::assert_ran_clean(&turn);
}
