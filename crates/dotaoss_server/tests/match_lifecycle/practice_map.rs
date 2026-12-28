//! The full Dota map, as a Practice game is played on it: waves on all three lanes, from both
//! sides, and the neutral camps stocked, with one player alone on it.

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use dotaoss_bot_sdk::{BotSession, PlayError, play_seat as play};
use dotaoss_client_sdk::{ClientSession, IssuedOrder, Link, Observer, Transport};
use dotaoss_proto::{Cheat, HeroId, MapId, Order, UnitKind, Vec2};
use dotaoss_server::game_loop::{ServerOpts, run};
use dotaoss_server::spectators::Spectators;

fn opts() -> ServerOpts {
    ServerOpts {
        players: 1,
        map: MapId(0),
        rules: dotaoss_proto::RulePreset::Default,
        cheats: true,
        immortal_heroes: true,
        empty_after: Some(Duration::ZERO),
        ..crate::common::server_opts()
    }
}

/// Disconnects the practice player as soon as the watcher has asserted what it came for,
/// so the test does not simulate the rest of a full-map match waiting for the ancient to fall.
struct StopWhen(Arc<AtomicBool>);

impl Observer for StopWhen {
    type Error = ();
    const MODIFIES_VIEW: bool = false;

    fn after_snapshot(&mut self, _session: &ClientSession) -> Result<(), Self::Error> {
        if self.0.load(Ordering::Relaxed) {
            Err(())
        } else {
            Ok(())
        }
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
/// given, stopping cleanly once `done` is raised.
fn spawn_player(
    address: String,
    hero: HeroId,
    walk_to: Option<Vec2>,
    done: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let (mut link, seated) =
            crate::common::join_seat(&address, "practice", hero, None).expect("a practice seat");
        let mut decisions = 0u32;
        let mut stop = StopWhen(done);
        assert!(matches!(
            play(&mut link, seated, &mut stop, move |_: &BotSession| {
                decisions += 1;
                let issued = match (decisions, walk_to) {
                    (1, _) => IssuedOrder::cheat(Cheat::StartGame),
                    (2, Some(pos)) => IssuedOrder::hero(Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(pos),
                    }),
                    _ => return Vec::new(),
                };
                vec![issued]
            }),
            Err(PlayError::Observer(()))
        ));
    })
}

/// Connects a spectator and waits for `Welcome` so it observes tick 1 before any player starts the match.
fn connect_watcher(address: &str) -> Link {
    let mut watcher = Link::connect(address, crate::common::IO_GUARD).expect("a connection");
    watcher
        .send(&dotaoss_proto::ClientMsg::hello(
            dotaoss_proto::Role::Spectator,
            "looker",
            None,
        ))
        .expect("hello");
    loop {
        if let dotaoss_proto::ServerMsg::Welcome { slot, .. } = watcher
            .recv()
            .expect("watcher greet")
            .expect("watcher open")
        {
            assert_eq!(slot, None);
            return watcher;
        }
    }
}

#[test]
fn a_practice_match_has_waves_on_all_three_lanes_and_stocked_camps() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut options = opts();
    // The whole map to look at it with, fog or not.
    options.spectators = Spectators::Open;
    let server = thread::spawn(move || run(listener, options));
    let map = dotaoss_core::map_of(MapId(0));

    let mut watcher = connect_watcher(&address);
    let done = Arc::new(AtomicBool::new(false));
    let player = spawn_player(
        address.clone(),
        HeroId::SHADOW_FIEND,
        None,
        Arc::clone(&done),
    );
    let mut lanes = [0usize; 3];
    let mut neutrals = 0usize;
    while let Ok(Some(msg)) = watcher.recv() {
        let dotaoss_proto::ServerMsg::Spectate(rec) = msg else {
            continue;
        };
        let view = &rec.view;
        // Half a minute after the horn the first wave still stands near its spawn on every
        // lane, from both sides; a minute and a half in, the camps are stocked.
        let game = view.tick.index().saturating_sub(
            dotaoss_core::default_rules(dotaoss_core::map_of(MapId(0)))
                .pregame_ticks
                .count(),
        );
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
    done.store(true, Ordering::Relaxed);
    drop(watcher);
    player.join().expect("player thread");
    server
        .join()
        .expect("server thread")
        .expect("server exited cleanly");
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
    let start =
        dotaoss_core::hero_start_pos(dotaoss_core::map_of(MapId(0)), dotaoss_proto::Team::Radiant);
    // East across the plaza, away from the cliffs west and north of the start.
    let goal = start + Vec2::from_ints(400, -100);
    let mut watcher = connect_watcher(&address);
    let done = Arc::new(AtomicBool::new(false));
    let player = spawn_player(
        address.clone(),
        HeroId::PUDGE,
        Some(goal),
        Arc::clone(&done),
    );
    let mut seated = None;
    let mut first = None;
    let mut moved = 0;
    while let Ok(Some(msg)) = watcher.recv() {
        let dotaoss_proto::ServerMsg::Spectate(rec) = msg else {
            continue;
        };
        let view = &rec.view;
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
    done.store(true, Ordering::Relaxed);
    drop(watcher);
    player.join().expect("player thread");
    server
        .join()
        .expect("server thread")
        .expect("server exited cleanly");
    assert_eq!(seated, Some(HeroId::PUDGE), "the scoreboard names Pudge");
    assert!(moved > 300 * 300, "Pudge walked: {moved}");
}
