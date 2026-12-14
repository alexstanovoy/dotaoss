#![allow(dead_code)]

use std::net::TcpListener;
use std::path::Path;
use std::thread;
use std::time::Duration;

use dotaoss_client::{Link, Seated};
use dotaoss_core::{Catalogue, map_of, rules_for};
use dotaoss_proto::{
    FrameReader, HeroId, MapId, Pick, ReplayRecord, RulePreset, SeatKey, SlotId, Team, TickMode,
};
use dotaoss_replay::reader::UnpackedReplay;
use dotaoss_server::game::MatchConfig;
use dotaoss_server::game_loop::{DEFAULT_SPECTATORS_PER_SEAT, ServerOpts, run};
use dotaoss_server::lobby::{ReservedSeat, VersionSource};
use dotaoss_server::net::DEFAULT_MESSAGES_PER_SEC;
use dotaoss_server::spectators::Spectators;

/// A hang guard for an integration test that is waiting for I/O or a protocol reply.
pub const IO_GUARD: Duration = Duration::from_secs(300);

pub fn join_seat(
    address: &str,
    name: &str,
    hero: HeroId,
    key: Option<SeatKey>,
) -> std::io::Result<(Link, Seated)> {
    Link::join_with_timeout(address, name, hero, key, IO_GUARD)
}

/// Canonical default [`ServerOpts`] for integration tests: 2-player lockstep on Map2,
/// deterministic seed, no idle timeout, and a short empty-server shutdown window.
pub fn server_opts() -> ServerOpts {
    ServerOpts {
        pick_time: Duration::from_secs(dotaoss_core::rules::PICK_SECS),
        pick_penalty_time: Duration::from_secs(dotaoss_core::rules::PICK_PENALTY_SECS),
        tactical_time: Duration::ZERO,
        same_heroes: true,
        chat: dotaoss_server::chat::ChatOpts::DEFAULT,
        mode: TickMode::Lockstep,
        tick_rate: 30,
        players: 2,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(5),
        match_id: None,
        reserved: Vec::new(),
        referee_key: None,
        start_after: None,
        max_connections: None,
        map: dotaoss_core::DOTA_ID,
        rules: RulePreset::SoloMid,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        objectives: None,
        runes: None,
        dummy_seat: false,
        seated_start: false,
        ack_timeout_ticks: 150,
        idle_timeout: None,
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: DEFAULT_SPECTATORS_PER_SEAT,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: false,
        empty_after: Some(Duration::from_secs(1)),
    }
}

/// Canonical default [`MatchConfig`] for local in-process integration tests.
pub fn match_config(map_id: MapId, teams: &[Team]) -> MatchConfig {
    match_config_preset(map_id, RulePreset::Default, teams)
}

/// Canonical [`MatchConfig`] for local in-process integration tests with a rule preset.
pub fn match_config_preset(map_id: MapId, preset: RulePreset, teams: &[Team]) -> MatchConfig {
    let map = map_of(map_id);
    MatchConfig {
        match_id: 1,
        master_key: [3; 32],
        stream: 1,
        picks: teams
            .iter()
            .enumerate()
            .map(|(slot, &team)| Pick {
                slot: SlotId(slot as u8),
                team,
                hero: HeroId::SHADOW_FIEND,
            })
            .collect(),
        map: map.id,
        rules: rules_for(map.id, preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: true,
        immortal_heroes: true,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    }
}

/// Canonical solo-mid [`MatchConfig`] on the Dota map for local integration tests.
pub fn solo_mid_config(teams: &[Team]) -> MatchConfig {
    match_config_preset(dotaoss_core::DOTA_ID, RulePreset::SoloMid, teams)
}

/// Starts `dotaoss_server::game_loop::run` on an ephemeral loopback port and returns
/// its bound address and join handle.
pub fn serve(opts: ServerOpts) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let server = thread::spawn(move || {
        if let Err(err) = run(listener, opts) {
            eprintln!("test server stopped with error: {err}");
        }
    });
    (address, server)
}

/// Starts `dotaoss_server::game_loop::run` on an ephemeral loopback port and returns
/// its bound address and raw `MatchEnd` join handle.
pub fn serve_result(
    opts: ServerOpts,
) -> (
    String,
    thread::JoinHandle<std::io::Result<dotaoss_server::game_loop::MatchEnd>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    (address, thread::spawn(move || run(listener, opts)))
}

/// Reads all framed [`ReplayRecord`]s from a finished replay file.
pub fn replay_records(path: &Path) -> Vec<ReplayRecord> {
    let file = std::fs::File::open(path).expect("the replay exists");
    let mut unpacked = UnpackedReplay::new(file);
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    let mut out = Vec::new();
    loop {
        while let Some(record) = reader.next_message::<ReplayRecord>().expect("a record") {
            if join.admits(&record) {
                out.push(record);
            }
        }
        let limit = chunk.len().min(reader.remaining_room());
        let read = std::io::Read::read(&mut unpacked, &mut chunk[..limit])
            .expect("the replay is finished");
        if read == 0 {
            break;
        }
        reader.push(&chunk[..read]).expect("push");
    }
    out
}

/// Builds a reserved seat for tests that configure matchmaking-style lobbies.
pub fn reserved_seat(key: u8, name: &str, team: Team) -> ReservedSeat {
    ReservedSeat {
        version: VersionSource::Client,
        key: SeatKey([key; 32]),
        name: name.to_owned(),
        team,
        kind: None,
    }
}

/// Turns a unit to face a spot at once: a test of how long an ability or an item takes means its
/// own time, not also the turn from the spawn's heading (`turning.rs` pins the turns).
pub fn face_toward(
    world: &mut dotaoss_server::game::World,
    unit: dotaoss_server::game::Entity,
    toward: dotaoss_proto::Vec2,
) {
    let body = world
        .transform
        .get_mut(unit)
        .expect("the unit to turn stands");
    body.facing = dotaoss_core::facing_towards(body.pos, toward);
}

/// [`face_toward`] for the hero of a seat.
pub fn face_hero(
    game: &mut dotaoss_server::local::LocalMatch,
    seat: usize,
    toward: dotaoss_proto::Vec2,
) {
    let hero = game.hero_of(seat).expect("the seat has a hero");
    face_toward(game.world_mut(), hero, toward);
}

/// [`face_hero`] towards the hero of another seat.
pub fn face_hero_toward_hero(
    game: &mut dotaoss_server::local::LocalMatch,
    seat: usize,
    other: usize,
) {
    let other = game.hero_of(other).expect("the other seat has a hero");
    let toward = game
        .world()
        .transform
        .get(other)
        .expect("the other hero stands")
        .pos;
    face_hero(game, seat, toward);
}
