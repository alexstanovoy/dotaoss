#![allow(
    clippy::float_arithmetic,
    reason = "the 30 Hz tick clock a ping is stamped on, as seconds"
)]
//! `GetMostRecentPing` on a player's handle: the latest ping that player made, as this seat heard it.

use crate::support;
use dotaoss_bot_sdk::BotSession;
use dotaoss_lua::{Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{
    Audience, Body, EntityId, Heard, HeroId, Line, OutgoingOrder, Ping, PingAt, PingKind,
    ServerMsg, SlotId, Speaker, Team, Vec2,
};
use dotaoss_world::local::LocalMatch;

/// Two Radiant seats beside the one that thinks, and a Dire seat. A ping spot is snapped down to the server's 128-unit
/// ping grid (`dotaoss_world::chat`), so the spots below lie on it; Lua coordinates are the map's less 9216.
const SEATS: [Team; 4] = [Team::Radiant, Team::Radiant, Team::Radiant, Team::Dire];
const EMPTY_PING: &str = "p.time == -1 and p.player_id == -1 and not p.normal_ping \
     and p.location.x == 0 and p.location.y == 0 and p.location.z == 0";

fn ping(kind: PingKind, at: PingAt) -> Line {
    Line {
        to: Audience::Team,
        body: Body::Ping(Ping { kind, at }),
    }
}

/// `speaker` says `line` on the next tick; returns the tick it was watching when it spoke, which stamps the line.
fn say(local: &mut LocalMatch, sessions: &mut [BotSession], speaker: usize, line: Line) -> u32 {
    let spoken = sessions[speaker]
        .current()
        .expect("speaker's view")
        .tick
        .index();
    let mut lines: Vec<&[Line]> = vec![&[]; sessions.len()];
    lines[speaker] = std::slice::from_ref(&line);
    let orders: Vec<&[OutgoingOrder]> = vec![&[]; sessions.len()];
    let step = local.step_with_lines(&orders, &lines).expect("line tick");
    for (session, stream) in sessions.iter_mut().zip(step.streams) {
        support::fold(session, stream);
    }
    spoken
}

fn seconds(tick: u32) -> f64 {
    f64::from(tick) / 30.0
}

/// Runs `think` of `source` as `seat` of `team` over `session`, with the Workshop bindings.
fn think(team: LuaTeam, seat: SlotId, session: &BotSession, source: &str) {
    let mut lua = team;
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");
    lua.add_script(seat, ScriptKind::Takeover, "pings", source.as_bytes())
        .expect("script");
    support::assert_ran_clean(&lua.think(session).expect("think"));
}

fn radiant_think(session: &BotSession, source: &str) {
    think(support::sf_team(), SlotId::of::<0>(), session, source);
}

#[test]
fn a_danger_ping_is_returned_with_normal_ping_false() {
    let (mut local, mut sessions) = support::local(&SEATS);
    let spoken = say(
        &mut local,
        &mut sessions,
        1,
        ping(PingKind::Danger, PingAt::Spot(Vec2::from_ints(8064, 8192))),
    );
    radiant_think(
        &sessions[0],
        &format!(
            "function Think() local p = GetTeamMember(2):GetMostRecentPing() \
             assert(p.normal_ping == false and p.player_id == 1 and p.location.x == -1152 \
               and p.location.y == -1024 and math.abs(p.time - {:?}) < 1e-9, \
               'danger ping read back as normal=' .. tostring(p.normal_ping) .. ' time=' .. p.time) end",
            seconds(spoken)
        ),
    );
}

#[test]
fn each_player_handle_returns_that_players_latest_ping_and_a_silent_player_the_empty_one() {
    let (mut local, mut sessions) = support::local(&SEATS);
    let first = say(
        &mut local,
        &mut sessions,
        1,
        ping(PingKind::Regular, PingAt::Spot(Vec2::from_ints(8192, 8192))),
    );
    support::advance_sessions(&mut local, &mut sessions, 3);
    let third = say(
        &mut local,
        &mut sessions,
        2,
        ping(PingKind::Danger, PingAt::Spot(Vec2::from_ints(8448, 8576))),
    );
    support::advance_sessions(&mut local, &mut sessions, 3);
    let latest = say(
        &mut local,
        &mut sessions,
        1,
        ping(PingKind::Danger, PingAt::Spot(Vec2::from_ints(8704, 8832))),
    );
    assert!(
        first < third && third < latest,
        "the pings were said in turn"
    );
    radiant_think(
        &sessions[0],
        &format!(
            "function Think() \
             local second, third, own = GetTeamMember(2):GetMostRecentPing(), \
               GetTeamMember(3):GetMostRecentPing(), GetBot():GetMostRecentPing() \
             assert(second.player_id == 1 and not second.normal_ping and second.location.x == -512 \
               and second.location.y == -384 and math.abs(second.time - {latest:?}) < 1e-9, \
               'player 1 must read its second ping, time=' .. second.time .. ' x=' .. second.location.x) \
             assert(third.player_id == 2 and not third.normal_ping and third.location.x == -768 \
               and third.location.y == -640 and math.abs(third.time - {third:?}) < 1e-9, \
               'player 2 must read its own ping, time=' .. third.time) \
             local p = own assert({EMPTY_PING}, 'a player that never pinged reads the empty ping') end",
            latest = seconds(latest),
            third = seconds(third),
        ),
    );
}

#[test]
fn a_ping_at_a_unit_is_located_where_that_unit_stands() {
    let (mut local, mut sessions) = support::local(&SEATS);
    let target = sessions[0]
        .current()
        .expect("view")
        .players
        .iter()
        .find(|player| player.slot == SlotId::of::<2>())
        .and_then(|player| player.unit)
        .expect("a teammate's hero");
    say(
        &mut local,
        &mut sessions,
        1,
        ping(PingKind::Regular, PingAt::Unit(target)),
    );
    radiant_think(
        &sessions[0],
        "function Think() local p = GetTeamMember(2):GetMostRecentPing() \
         local at = GetTeamMember(3):GetLocation() \
         assert(p.player_id == 1 and p.normal_ping and p.location.x == at.x and p.location.y == at.y, \
           'a unit ping reads the unit position, got ' .. tostring(p.location) .. ' vs ' .. tostring(at)) end",
    );
}

#[test]
fn a_ping_the_enemy_side_never_heard_is_never_on_any_of_its_handles() {
    let (mut local, mut sessions) = support::local(&SEATS);
    say(
        &mut local,
        &mut sessions,
        1,
        ping(PingKind::Regular, PingAt::Spot(Vec2::from_ints(8320, 8320))),
    );
    assert_eq!(
        sessions[3].recent_team_lines().count(),
        0,
        "the Dire seat never hears a Radiant ping"
    );
    think(
        support::default_team(Team::Dire, SlotId::of::<3>(), HeroId::SHADOW_FIEND),
        SlotId::of::<3>(),
        &sessions[3],
        &format!(
            "function Think() for i = 1, 5 do local unit = GetTeamMember(i) if unit then \
               local p = unit:GetMostRecentPing() assert({EMPTY_PING}, 'enemy ping leaked on member ' .. i) end end \
             local p = GetBot():GetMostRecentPing() assert({EMPTY_PING}, 'enemy ping leaked on own handle') end",
        ),
    );
}

#[test]
fn a_latest_ping_at_an_untracked_unit_reads_the_empty_ping_not_an_older_one() {
    let (mut local, mut sessions) = support::local(&SEATS);
    say(
        &mut local,
        &mut sessions,
        1,
        ping(PingKind::Regular, PingAt::Spot(Vec2::from_ints(8192, 8192))),
    );
    let now = sessions[0].current().expect("view").tick;
    let unnamed = EntityId::new(99_999, 1);
    sessions[0]
        .ingest(
            ServerMsg::Heard(Heard {
                tick: Some(now),
                from: Speaker::Seat(SlotId::of::<1>()),
                line: ping(PingKind::Regular, PingAt::Unit(unnamed)),
            }),
            &mut (),
        )
        .expect("a line naming a unit the view may not hold is still heard");
    radiant_think(
        &sessions[0],
        &format!(
            "function Think() local p = GetTeamMember(2):GetMostRecentPing() \
             assert({EMPTY_PING}, 'a ping with no place must not fall back to the one before it') end"
        ),
    );
}
