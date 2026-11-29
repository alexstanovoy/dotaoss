//! The full Dota map, as a Practice game is played on it: waves on all three lanes, from both
//! sides, and the neutral camps stocked, with one player alone on it.

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use bota_client_core::{ClientSession, IssuedOrder, Link, Transport};
use bota_proto::{Cheat, HeroId, MapId, Order, Target, UnitKind, Vec2};
use bota_server::game_loop::{DEFAULT_IDLE_TIMEOUT, ServerOpts, run};
use bota_server::spectators::Spectators;

fn opts() -> ServerOpts {
    ServerOpts {
        players: 1,
        map: MapId(0),
        rules: bota_proto::RulePreset::Default,
        cheats: true,
        immortal_heroes: true,
        idle_timeout: Some(DEFAULT_IDLE_TIMEOUT),
        empty_after: Some(Duration::from_secs(5)),
        ..crate::common::server_opts()
    }
}

/// The distance of two points, squared, in whole units.
fn near(a: Vec2, b: Vec2) -> i64 {
    let (dx, dy) = (
        i64::from((a.x - b.x).to_int()),
        i64::from((a.y - b.y).to_int()),
    );
    dx * dx + dy * dy
}

/// The one player of a practice match: picks `hero`, skips the horn and walks to `walk_to` when
/// given.
fn spawn_player(address: String, hero: HeroId, walk_to: Option<Vec2>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut decisions = 0u32;
        let _ = Link::play(&address, "practice", hero, move |_: &ClientSession| {
            decisions += 1;
            let order = match (decisions, walk_to) {
                (1, _) => Order::Cheat {
                    cheat: Cheat::StartGame,
                },
                (2, Some(pos)) => Order::Move {
                    target: Target::Pos(pos),
                },
                _ => return Vec::new(),
            };
            vec![IssuedOrder::hero(order)]
        });
    })
}

#[test]
fn a_practice_match_has_waves_on_all_three_lanes_and_stocked_camps() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut options = opts();
    // The whole map to look at it with, fog or not.
    options.spectators = Spectators::Open;
    let server = thread::spawn(move || run(listener, options));
    let map = bota_core::map_of(MapId(0));

    let player = spawn_player(address.clone(), HeroId::SHADOW_FIEND, None);

    let mut watcher = Link::connect(&address, Duration::from_secs(30)).expect("a connection");
    watcher
        .send(&bota_proto::ClientMsg::hello(
            bota_proto::Role::Spectator,
            "looker",
            None,
            bota_core::WIRE_FINGERPRINT,
        ))
        .expect("hello");
    let mut lanes = [0usize; 3];
    let mut neutrals = 0usize;
    while let Ok(Some(msg)) = watcher.recv() {
        let bota_proto::ServerMsg::Snapshot { view } = msg else {
            continue;
        };
        // Half a minute after the horn the first wave still stands near its spawn on every
        // lane, from both sides; a minute and a half in, the camps are stocked.
        let game = view
            .tick
            .saturating_sub(bota_core::default_rules(bota_core::map_of(MapId(0))).pregame_ticks);
        if game >= 25 * 30 && lanes == [0; 3] {
            for unit in &view.units {
                if matches!(
                    unit.kind,
                    UnitKind::CreepMelee
                        | UnitKind::CreepFlagbearer
                        | UnitKind::CreepRanged
                        | UnitKind::CreepSiege
                ) {
                    for (lane, count) in lanes.iter_mut().enumerate() {
                        if map
                            .creep_spawns
                            .iter()
                            .any(|team| near(unit.pos, team[lane]) < 2500 * 2500)
                        {
                            *count += 1;
                        }
                    }
                }
            }
        }
        if game >= 90 * 30 {
            neutrals = view
                .units
                .iter()
                .filter(|unit| unit.kind == UnitKind::CreepNeutral)
                .count();
            break;
        }
    }
    drop(watcher);
    let _ = (player.join(), server.join());
    assert!(
        lanes.iter().all(|count| *count > 0),
        "waves on top, mid and bottom: {lanes:?}"
    );
    assert!(neutrals > 0, "the camps are stocked");
}

/// Practice offers every hero: Pudge, picked there, is the hero that stands on the map and
/// obeys a move order, the scoreboard naming him.
#[test]
fn pudge_can_be_picked_and_walks_in_a_practice_match() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut options = opts();
    options.spectators = Spectators::Open;
    let server = thread::spawn(move || run(listener, options));
    let start = bota_core::hero_start_pos(bota_core::map_of(MapId(0)), bota_proto::Team::Radiant);
    // East across the plaza, away from the cliffs west and north of the start.
    let goal = start + Vec2::from_ints(400, -100);
    let player = spawn_player(address.clone(), HeroId::PUDGE, Some(goal));

    let mut watcher = Link::connect(&address, Duration::from_secs(30)).expect("a connection");
    watcher
        .send(&bota_proto::ClientMsg::hello(
            bota_proto::Role::Spectator,
            "looker",
            None,
            bota_core::WIRE_FINGERPRINT,
        ))
        .expect("hello");
    let mut seated = None;
    let mut first = None;
    let mut moved = 0;
    while let Ok(Some(msg)) = watcher.recv() {
        let bota_proto::ServerMsg::Snapshot { view } = msg else {
            continue;
        };
        seated = seated.or(view.players.first().map(|p| p.hero));
        let Some(pudge) = view.units.iter().find(|u| u.hero == Some(HeroId::PUDGE)) else {
            continue;
        };
        let start = *first.get_or_insert(pudge.pos);
        moved = near(start, pudge.pos);
        if moved > 300 * 300 {
            break;
        }
    }
    drop(watcher);
    let _ = (player.join(), server.join());
    assert_eq!(seated, Some(HeroId::PUDGE), "the scoreboard names Pudge");
    assert!(moved > 300 * 300, "Pudge walked: {moved}");
}
