//! One player alone: the other side has no seat, so no hero, and the match runs on as the map's
//! own rules have it. A lone player on Map2 wins by felling the enemy's first tower, and on the
//! full map by felling its Ancient; the empty side never counts as defeated, nor its seat as
//! one that never came. Cheats make it quick (a level 30 hero that cannot die, in a match
//! with the clock's start skipped).

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use std::path::{Path, PathBuf};

use dotaoss_client::{IssuedOrder, Link, Transport};
use dotaoss_proto::{
    Cheat, FrameReader, HeroId, ItemId, MapId, Order, ReplayRecord, ServerMsg, Target, Team,
    UnitKind, Vec2,
};
use dotaoss_replay::meta::{MetaRecord, Who, decode, stat};
use dotaoss_replay::reader::UnpackedReplay;
use dotaoss_server::game_loop::{ServerOpts, run};
use dotaoss_server::spectators::Spectators;

fn opts(
    map: MapId,
    rules: dotaoss_proto::RulePreset,
    files: Option<(PathBuf, PathBuf)>,
) -> ServerOpts {
    let scripted = files.is_some();
    let (replay, meta) = files.map_or((None, None), |(replay, meta)| (Some(replay), Some(meta)));
    ServerOpts {
        players: 1,
        replay,
        meta,
        map,
        rules,
        cheats: true,
        immortal_heroes: !scripted,
        empty_after: Some(Duration::from_secs(5)),
        ..crate::common::server_opts()
    }
}

/// A lone player's match to its end: levels, the game started, then an attack-move on the enemy
/// fountain, until the map ends it.
fn alone_on(map: MapId, rules: dotaoss_proto::RulePreset) -> (dotaoss_client::Outcome, u32) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let server = thread::spawn(move || run(listener, opts(map, rules, None)));
    let target = dotaoss_core::fountain_pos(dotaoss_core::map_of(map), Team::Dire);
    let mut decisions = 0u32;
    let (mut link, seated) =
        crate::common::join_seat(&address, "alone", HeroId::SHADOW_FIEND, None).expect("a seat");
    let outcome = dotaoss_client::play(&mut link, seated, &mut (), |session| {
        decisions += 1;
        let hero = |order| IssuedOrder::hero(order);
        match decisions {
            1 => vec![hero(Order::Cheat {
                cheat: Cheat::Levels { count: 29 },
            })],
            2 => vec![hero(Order::Cheat {
                cheat: Cheat::StartGame,
            })],
            _ if decisions.is_multiple_of(30) && session.current().is_some() => {
                vec![hero(Order::Attack {
                    target: Target::Pos(target),
                })]
            }
            _ => Vec::new(),
        }
    })
    .expect("the match is played to its end");
    server.join().expect("server thread").expect("server ran");
    (outcome, decisions)
}

#[test]
fn a_player_alone_on_map2_wins_by_the_first_tower() {
    let (outcome, _) = alone_on(MapId(0), dotaoss_proto::RulePreset::SoloMid);
    assert_eq!(outcome.team, Team::Radiant);
    // Not at once, as an empty side lost would have it: it takes a hero's walk to a tower.
    assert!(outcome.ticks > 600, "{outcome:?}");
    assert_eq!(outcome.winner, Team::Radiant, "the tower fell: {outcome:?}");
}

#[test]
fn a_player_alone_on_the_full_map_wins_by_the_ancient() {
    let (outcome, _) = alone_on(MapId(0), dotaoss_proto::RulePreset::Default);
    assert_eq!(
        outcome.winner,
        Team::Radiant,
        "the Ancient fell: {outcome:?}"
    );
}

/// The files one scripted match left.
struct Left {
    replay: PathBuf,
    meta: PathBuf,
}

/// The records of a finished replay file, header first.
fn records(path: &Path) -> Vec<ReplayRecord> {
    let file = std::fs::File::open(path).expect("the file exists");
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut UnpackedReplay::new(file), &mut bytes)
        .expect("a finished stream, a trailer after it skipped");
    let mut reader = FrameReader::new();
    reader.push(&bytes);
    {
        let mut join = dotaoss_replay::keyframes::JoinSkip::default();
        std::iter::from_fn(|| reader.next_message::<ReplayRecord>().expect("a record"))
            .filter(|record| join.admits(record))
            .collect()
    }
}

const BOUGHT: [ItemId; 3] = [ItemId::CLARITY, ItemId::TANGO, ItemId::HEALING_SALVE];

/// A lone player on Map 2 buys three items, goes to level 30, fells a hero the game created
/// beside it, and walks on the enemy's fountain until the map ends the match; the server leaves
/// its replay (with the metadata at its end) and the metadata file.
fn scripted() -> Left {
    scripted_with_observer(false)
}

fn observer(address: &str) -> thread::JoinHandle<()> {
    let mut link = Link::connect(address, crate::common::IO_GUARD).expect("observer connected");
    let lobby = dotaoss_client::greet(
        &mut link,
        dotaoss_proto::Role::Spectator,
        "not-a-seat",
        None,
    )
    .expect("observer welcomed");
    assert_eq!(lobby.slot, None);
    thread::spawn(move || {
        while let Some(message) = link.recv().expect("observer feed") {
            match message {
                ServerMsg::Ping => link.send(&dotaoss_proto::ClientMsg::Pong).expect("pong"),
                ServerMsg::MatchOver { .. } => break,
                _ => {}
            }
        }
    })
}

fn scripted_with_observer(watched: bool) -> Left {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // The temporary directory: a checkout built with CARGO_TARGET_DIR has no `target/`.
    let dir = std::env::temp_dir();
    let id = std::process::id();
    let left = Left {
        replay: dir.join(format!("dotaoss-meta-{id}-{sequence}.drp")),
        meta: dir.join(format!("dotaoss-meta-{id}-{sequence}.meta")),
    };
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let files = (left.replay.clone(), left.meta.clone());
    let mut options = opts(MapId(0), dotaoss_proto::RulePreset::SoloMid, Some(files));
    if watched {
        options.spectators = Spectators::Open;
    }
    let server = thread::spawn(move || run(listener, options));
    let watcher = watched.then(|| observer(&address));
    let map = dotaoss_core::map_of(MapId(0));
    // The mid river, out of both first towers' reach: the seat's hero alone brings the made
    // hero down (beside the Radiant tower, 7.42's sturdier heroes lived long enough for the tower
    // to take the last hit).
    let middle = Vec2::from_ints(8700, 8800);
    let enemy_fountain = dotaoss_core::fountain_pos(map, Team::Dire);
    let mut decisions = 0u32;
    let (mut link, seated) =
        crate::common::join_seat(&address, "meta", HeroId::SHADOW_FIEND, None).expect("a seat");
    let outcome = dotaoss_client::play(&mut link, seated, &mut (), |session| {
        decisions += 1;
        let hero = IssuedOrder::hero;
        let cheat = |cheat| hero(Order::Cheat { cheat });
        match decisions {
            1 => return vec![cheat(Cheat::Levels { count: 29 })],
            2 => return vec![cheat(Cheat::StartGame)],
            3 => return BOUGHT.map(|item| hero(Order::Buy { item })).to_vec(),
            4 => return vec![cheat(Cheat::Teleport { at: middle })],
            5 => {
                return vec![cheat(Cheat::CreateHero {
                    hero: HeroId::SHADOW_FIEND,
                    enemy: true,
                    at: middle + Vec2::from_ints(200, 0),
                })];
            }
            _ => {}
        }
        let Some(view) = session.current() else {
            return Vec::new();
        };
        let killed = session
            .slot()
            .and_then(|slot| view.player(slot))
            .is_some_and(|me| me.kills >= 1);
        let foe = view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Hero && u.team == Team::Dire);
        match foe {
            Some(foe) if !killed => vec![hero(Order::Attack {
                target: Target::Unit(foe.id),
            })],
            _ if killed && decisions.is_multiple_of(30) => vec![hero(Order::Attack {
                target: Target::Pos(enemy_fountain),
            })],
            _ => Vec::new(),
        }
    })
    .expect("the match is played to its end");
    assert_eq!(outcome.winner, Team::Radiant, "{outcome:?}");
    server.join().expect("the server ends").expect("it ran");
    if let Some(watcher) = watcher {
        watcher.join().expect("observer finished");
    }
    left
}

#[test]
fn metadata_keeps_the_seated_player_name_for_a_standalone_replay() {
    let files = scripted_with_observer(true);
    let bytes = std::fs::read(&files.meta).expect("metadata");
    let meta = decode(&bytes).expect("read metadata");
    let names: Vec<_> = meta
        .records
        .iter()
        .filter_map(|record| match record {
            MetaRecord::SeatIdentity(identity) => Some((
                identity.slot.0,
                identity.name.as_str(),
                identity.bot,
                identity.version.as_deref(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [(0, "meta", true, None)],
        "only the held seat, not the observer"
    );
    assert!(
        !meta
            .records
            .iter()
            .any(|record| matches!(record, MetaRecord::SeatName { .. })),
        "the identity is the one record of who sat"
    );
    let rebuilt =
        dotaoss_replay::reader::meta_of_replay(std::fs::File::open(&files.replay).expect("replay"))
            .expect("metadata from replay");
    assert_eq!(
        rebuilt,
        dotaoss_replay::reader::ReplayMeta::Whole(bytes),
        "names survive offline extraction"
    );
}

#[test]
fn metadata_keeps_the_destroyed_towers_lane_and_tier() {
    let files = scripted();
    let bytes = std::fs::read(&files.meta).expect("metadata");
    let meta = decode(&bytes).expect("read metadata");
    assert!(
        meta.records
            .iter()
            .any(|record| matches!(record, MetaRecord::Structure { .. })),
        "the match actually destroyed a building"
    );
    let falls: Vec<_> = records(&files.replay)
        .into_iter()
        .filter_map(|record| match record {
            ReplayRecord::Msg(ServerMsg::Events { tick, events }) => Some(
                events
                    .into_iter()
                    .filter_map(move |event| match event {
                        dotaoss_proto::EventKind::StructureDestroyed {
                            kind,
                            team,
                            lane,
                            tier,
                            ranged,
                            ..
                        } => Some((tick, kind as u8, team, lane, tier, ranged)),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    let locations: Vec<_> = meta
        .records
        .iter()
        .filter_map(|record| match record {
            MetaRecord::StructureLocation {
                index,
                lane,
                tier,
                ranged,
            } => Some((*index, *lane, *tier, *ranged)),
            _ => None,
        })
        .collect();
    assert_eq!(locations.len(), falls.len());
    for (index, (_, _, _, lane, tier, ranged)) in falls.iter().enumerate() {
        assert_eq!(locations[index], (index as u32, *lane, *tier, *ranged));
    }
    assert!(locations.iter().any(|(_, lane, tier, _)| *lane
        == Some(dotaoss_core::rules::LANE_MID)
        && *tier == Some(1)));
}

#[test]
fn a_match_leaves_its_metadata_in_a_file_and_in_its_replay_and_the_recorder_writes_the_same() {
    let left = scripted();
    let meta_file = std::fs::read(&left.meta).expect("the meta file");
    let records = records(&left.replay);
    let mut replay = std::fs::File::open(&left.replay).expect("the replay");
    // The replay carries the file at its end, byte for byte, and plays as before.
    let carried = dotaoss_replay::trailer::find(&mut replay).expect("reads");
    assert_eq!(carried.as_deref(), Some(&meta_file[..]));
    // A tool running the recorder over the replay afterwards writes the very same bytes.
    let rebuilt =
        dotaoss_replay::reader::meta_of_replay(std::fs::File::open(&left.replay).unwrap())
            .expect("the replay records");
    assert_eq!(
        rebuilt,
        dotaoss_replay::reader::ReplayMeta::Whole(meta_file.clone()),
        "the live recorder and the offline one agree"
    );

    let meta = decode(&meta_file).expect("a file");
    assert!(meta.complete && meta.skipped == 0);
    assert_eq!(
        meta.header.wire_fingerprint,
        dotaoss_core::BUILD_FINGERPRINT
    );
    assert_eq!(
        meta.header.rules_version, 0,
        "the frozen legacy field is reserved"
    );
    assert_eq!(
        meta.records.first(),
        Some(&MetaRecord::RulesIdentity {
            identity: dotaoss_core::BUILD_FINGERPRINT
        })
    );
    let over = records
        .iter()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::MatchOver { stats, .. }) => Some(stats.clone()),
            _ => None,
        })
        .expect("the match ended");
    let pregame = meta.header.pregame_ticks;
    let last_tick = records
        .iter()
        .filter_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(view.game_tick()),
            _ => None,
        })
        .next_back()
        .expect("snapshots");
    let sample = |slot: u8| -> Vec<&Vec<(u16, i64)>> {
        meta.records
            .iter()
            .filter_map(|r| match r {
                MetaRecord::Sample { slot: s, stats, .. } if *s == slot => Some(stats),
                _ => None,
            })
            .collect()
    };
    let mine = sample(0);
    let minutes = (last_tick - pregame) / (60 * dotaoss_core::rules::TICKS_PER_SECOND);
    // One sample for the start, one for every whole game minute after, and the last.
    assert_eq!(mine.len() as u32, minutes + 1 + 1, "a sample a minute");
    let value = |stats: &Vec<(u16, i64)>, id| stats.iter().find(|(s, _)| *s == id).map(|v| v.1);
    let last = mine.last().expect("a last sample");
    let own = over.slots.iter().find(|s| s.slot.0 == 0).expect("stats");
    assert_eq!(value(last, stat::KILLS), Some(1));
    assert_eq!(value(last, stat::DEATHS), Some(0));
    assert_eq!(value(last, stat::LEVEL), Some(30));
    for (id, told) in [
        (stat::KILLS, i64::from(own.kills)),
        (stat::DEATHS, i64::from(own.deaths)),
        (stat::ASSISTS, i64::from(own.assists)),
        (stat::LAST_HITS, i64::from(own.last_hits)),
        (stat::DENIES, i64::from(own.denies)),
        (stat::GOLD_EARNED, i64::from(own.net_worth)),
        (stat::HERO_DAMAGE, i64::from(own.hero_damage)),
        (stat::STRUCTURE_DAMAGE, i64::from(own.structure_damage)),
    ] {
        assert_eq!(
            value(last, id),
            Some(told),
            "stat {id} as the match told it"
        );
    }
    assert!(own.hero_damage > 0 && own.structure_damage > 0);
    // Nothing was sold and the player never died: what it holds in gold and goods is what it
    // earned, which the server counts on its own.
    assert_eq!(value(last, stat::NET_WORTH), Some(i64::from(own.net_worth)));
    let bought: Vec<u16> = meta
        .records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Purchase { slot: 0, item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(bought, BOUGHT.map(|item| item.0));
    let kills: Vec<_> = meta
        .records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Kill { victim, killer, .. } => Some((*victim, *killer)),
            _ => None,
        })
        .collect();
    assert_eq!(kills.len(), 1, "one hero fell");
    assert_eq!(
        kills[0],
        (Who::Other, Some(Who::Hero(0))),
        "a hero made for no seat fell to seat 0"
    );
    let inv: Vec<Option<u16>> = meta
        .records
        .iter()
        .find_map(|r| match r {
            MetaRecord::Inventory { slot: 0, items, .. } => Some(items.clone()),
            _ => None,
        })
        .expect("what the hero carried");
    let held: Vec<u16> = inv
        .iter()
        .take(dotaoss_proto::limits::HERO_ITEM_SLOTS)
        .flatten()
        .copied()
        .collect();
    assert_eq!(held, BOUGHT.map(|item| item.0));
    assert_eq!(
        inv.get(dotaoss_proto::limits::HERO_ITEM_SLOTS)
            .copied()
            .flatten(),
        Some(ItemId::TOWN_PORTAL_SCROLL.0),
        "dedicated town portal slot is recorded after inventory+backpack"
    );
    assert!(meta.records.iter().any(|r| matches!(
        r,
        MetaRecord::Structure { kind, team: 1, .. } if *kind == UnitKind::Tower as u8
    )));
    assert!(matches!(
        meta.records.last(),
        Some(MetaRecord::End {
            winner: Some(0),
            ..
        })
    ));
    // The player of this build plays a replay with the trailer to its end, as it plays one
    // without.
    let mut player = dotaoss_replay::reader::ReplayPlayer::load(&left.replay).expect("opens");
    let mut played = 0;
    while !player.finished() && player.error().is_none() && played < 10_000_000 {
        played += player.read_messages_through(u32::MAX).len();
    }
    assert!(player.error().is_none(), "{:?}", player.error());
    assert!(player.finished() && played > 0);
    for path in [&left.replay, &left.meta] {
        std::fs::remove_file(path).expect("remove temp replay");
    }
}
