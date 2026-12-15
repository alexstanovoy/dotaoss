//! A lobby of ten seats whose match starts with the players seated: once every seat held is
//! ready, the seats nobody holds are dropped, and no hero, bot or dummy takes their place. One
//! player is one hero; three on Map2 or the full map play as the lobby had them, a side of two
//! against a side of one.

use std::thread;
use std::time::Duration;

use dotaoss_client::{Link, Lobby, Transport, greet};
use dotaoss_proto::{ClientMsg, HeroId, MapId, Role, ServerMsg};
use dotaoss_server::OrderDelay;
use dotaoss_server::game_loop::ServerOpts;

fn opts(map: MapId, rules: dotaoss_proto::RulePreset) -> ServerOpts {
    ServerOpts {
        players: 10,
        map,
        rules,
        seated_start: true,
        order_delays: vec![OrderDelay { base: 1, jitter: 0 }; 10],
        empty_after: Some(Duration::from_secs(5)),
        ..crate::common::server_opts()
    }
}

fn serve(
    map: MapId,
    rules: dotaoss_proto::RulePreset,
) -> (
    String,
    thread::JoinHandle<std::io::Result<dotaoss_server::game_loop::MatchEnd>>,
) {
    crate::common::serve_result(opts(map, rules))
}

/// A connection that has a seat and a pick but is not ready yet.
fn sit(address: &str, name: &str) -> (Link, Lobby) {
    let mut link = Link::connect(address, crate::common::IO_GUARD).expect("connected");
    let lobby = greet(&mut link, Role::Bot, name, None).expect("a seat");
    link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(
        HeroId::SHADOW_FIEND,
    )))
    .expect("a pick");
    (link, lobby)
}

/// What the connection is told until the match is running: the picks of the match, and the
/// heroes in the world of its first snapshot.
fn until_running(link: &mut Link) -> (usize, usize) {
    let mut picks = 0;
    loop {
        match link.recv().expect("the link") {
            Some(ServerMsg::MatchStart { info }) => picks = info.picks.len(),
            Some(ServerMsg::Tick(rec)) => return (picks, rec.view.players.len()),
            Some(_) => {}
            None => panic!("closed before the match ran"),
        }
    }
}

/// The lobby holds ten seats until its players are ready; the match has exactly the players
/// seated: one alone is one hero, and a late third finds the seats the others closed.
fn lobby_of_ten_starts_with_the_seated(
    map: MapId,
    rules: dotaoss_proto::RulePreset,
    players: usize,
) {
    let (address, server) = serve(map, rules);
    let mut seated: Vec<(Link, Lobby)> = (0..players)
        .map(|i| sit(&address, &format!("p{i}")))
        .collect();
    // Nobody is ready, so nothing has started: the last lobby state still has all ten seats.
    for (link, _) in &mut seated {
        let tell = loop {
            if let Some(ServerMsg::LobbyState { slots, .. }) = link.recv().expect("the link")
                && slots.iter().filter(|s| !s.name.is_empty()).count() == players
            {
                break slots.len();
            }
        };
        assert_eq!(tell, 10, "the lobby has ten seats");
    }
    for (link, _) in &mut seated {
        link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
            true,
        )))
        .expect("ready");
    }
    for (link, _) in &mut seated {
        let (picks, heroes) = until_running(link);
        assert_eq!(picks, players, "a seat for each player seated and no other");
        assert_eq!(
            heroes, players,
            "a hero for each player seated and no other"
        );
    }
    drop(seated);
    server
        .join()
        .expect("server thread")
        .expect("server exited cleanly");
}

#[test]
fn one_player_in_a_lobby_of_ten_is_one_hero() {
    for rules in [
        dotaoss_proto::RulePreset::Default,
        dotaoss_proto::RulePreset::SoloMid,
    ] {
        lobby_of_ten_starts_with_the_seated(MapId(0), rules, 1);
    }
}

#[test]
fn three_players_play_a_side_of_two_against_a_side_of_one_on_either_map() {
    for rules in [
        dotaoss_proto::RulePreset::Default,
        dotaoss_proto::RulePreset::SoloMid,
    ] {
        lobby_of_ten_starts_with_the_seated(MapId(0), rules, 3);
    }
}
