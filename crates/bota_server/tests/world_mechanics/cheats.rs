//! Dota's cheats end to end: a client types each command (in its chat or
//! console form, through the client library's parser) into a lockstep match
//! over a real socket, and sees what it did in the views that come back; a
//! match without cheats refuses every one; the replay records that cheats
//! were on and every cheat used; and a match of several reserved seats (what the
//! matchmaking service launches for people playing each other) cannot be started with them,
//! while one reserved seat (a service's Demo Hero) and a lobby whose owner turned them on
//! (`--lobby-cheats`) can.

use std::path::PathBuf;
use std::thread;

use bota_client_core::{
    CommandContext, Ingested, IssuedOrder, Link, Plain, Seat, SessionOptions, Transport,
    parse_command,
};
use bota_proto::{
    Cheat, HeroId, ItemId, MapId, Order, RejectReason, ReplayRecord, ServerMsg, SlotId,
    StatusFlags, UnitKind, Vec2, WorldView,
};
use bota_server::game_loop::{ServerOpts, check_opts};
use bota_server::lobby::ReservedSeat;

fn opts(cheats: bool, replay: Option<PathBuf>) -> ServerOpts {
    ServerOpts {
        players: 1,
        replay,
        map: MapId(1),
        rules: bota_proto::RulePreset::Default,
        cheats,
        ..crate::common::server_opts()
    }
}

/// The client's names, with the cursor where the test points.
struct Pointing(Vec2);

impl CommandContext for Pointing {
    fn item(&self, word: &str) -> Option<ItemId> {
        Plain.item(word)
    }

    fn hero(&self, word: &str) -> Option<HeroId> {
        Plain.hero(word)
    }

    fn cursor(&self) -> Option<Vec2> {
        Some(self.0)
    }
}

/// One step: what is typed (or, for a Demo Hero button, the cheat itself),
/// and what the next views must show.
struct Step {
    asked: Asked,
    holds: fn(&WorldView, u32) -> bool,
}

enum Asked {
    Typed(&'static str),
    Button(Cheat),
    /// A Demo Hero button aimed at the hero of seat 1 (one a cheat created), or at one's own
    /// where there is none.
    AtCreated(Cheat),
}

/// The hero of seat 1, which `-createhero` made, while it is seen.
fn created(view: &WorldView) -> Option<&bota_proto::UnitView> {
    view.unit(view.player(SlotId(1))?.unit?)
}

/// The created hero's abilities a point raises, each as its level and its cap.
fn created_learned(view: &WorldView) -> Option<Vec<(Option<u8>, u8)>> {
    let hero = created(view)?;
    Some(
        hero.abilities
            .iter()
            .filter(|ability| ability.max_level > 1)
            .map(|ability| (ability.level, ability.max_level))
            .collect(),
    )
}

fn me(view: &WorldView) -> &bota_proto::PlayerView {
    view.player(SlotId(0)).expect("own row")
}

fn my_hero(view: &WorldView) -> Option<&bota_proto::UnitView> {
    let id = me(view).unit?;
    view.units.iter().find(|unit| unit.id == id)
}

fn creeps(view: &WorldView) -> usize {
    view.units
        .iter()
        .filter(|unit| {
            matches!(
                unit.kind,
                UnitKind::CreepMelee
                    | UnitKind::CreepFlagbearer
                    | UnitKind::CreepRanged
                    | UnitKind::CreepSiege
            )
        })
        .count()
}

fn neutrals(view: &WorldView) -> usize {
    view.units
        .iter()
        .filter(|unit| {
            unit.team == bota_proto::Team::Neutral && bota_core::kind_def(unit.kind).creep
        })
        .count()
}

/// Whether the client's hero carries an item.
fn carries(view: &WorldView, item: ItemId) -> bool {
    my_hero(view).is_some_and(|hero| hero.items.iter().flatten().any(|held| held.id == item))
}

/// Where the test points: open ground a little way from the Radiant
/// fountain of the demo map.
fn spot() -> Vec2 {
    let map = bota_core::map_of(MapId(1));
    let fountain = bota_core::fountain_landing_aim(map, bota_proto::Team::Radiant);
    fountain + Vec2::from_ints(1200, 1200)
}

fn steps() -> Vec<Step> {
    use Asked::{AtCreated, Button, Typed};
    vec![
        Step {
            asked: Typed("-gold 5000"),
            holds: |v, _| me(v).gold.is_some_and(|gold| gold >= 5000),
        },
        Step {
            asked: Typed("dota_dev hero_level 3"),
            holds: |v, _| me(v).level == 4,
        },
        // Experience by the amount, as a kill grants it: on top of what level 4 took.
        Step {
            asked: Button(Cheat::Experience { amount: 1_000 }),
            holds: |v, _| me(v).xp == bota_core::rules::XP_THRESHOLDS[3] + 1_000,
        },
        // Items by their Dota keys, in the chat's and the console's form.
        Step {
            asked: Typed("-item item_blink"),
            holds: |v, _| carries(v, ItemId::BLINK_DAGGER),
        },
        Step {
            asked: Typed("dota_create_item item_flask"),
            holds: |v, _| carries(v, ItemId::HEALING_SALVE),
        },
        Step {
            asked: Typed("-startgame"),
            holds: |v, _| {
                v.game_tick() >= bota_core::default_rules(bota_core::map_of(MapId(1))).pregame_ticks
            },
        },
        Step {
            asked: Typed("-createhero pudge enemy"),
            holds: |v, _| {
                v.player(SlotId(1))
                    .is_some_and(|p| p.hero == HeroId::PUDGE && p.team == bota_proto::Team::Dire)
            },
        },
        Step {
            asked: Typed("-levelbots 2"),
            holds: |v, _| v.player(SlotId(1)).is_some_and(|p| p.level == 3),
        },
        Step {
            asked: Typed("-allvision"),
            holds: |v, _| {
                let pudge = v.player(SlotId(1)).and_then(|p| p.unit);
                pudge.is_some_and(|id| v.units.iter().any(|unit| unit.id == id))
            },
        },
        // The panel's buttons aimed at the created hero, which the player controls.
        Step {
            asked: AtCreated(Cheat::Levels { count: 30 }),
            holds: |v, _| v.player(SlotId(1)).is_some_and(|p| p.level == 30),
        },
        // The player drives the created hero, so it is told its ability levels.
        Step {
            asked: AtCreated(Cheat::MaxAbilities),
            holds: |v, _| {
                created_learned(v)
                    .is_some_and(|levels| levels.iter().all(|(level, cap)| *level == Some(*cap)))
            },
        },
        Step {
            asked: AtCreated(Cheat::UnlearnAbilities),
            holds: |v, _| {
                created_learned(v)
                    .is_some_and(|levels| levels.iter().all(|(level, _)| *level == Some(0)))
            },
        },
        Step {
            asked: AtCreated(Cheat::Item {
                item: ItemId::BLINK_DAGGER,
            }),
            holds: |v, _| {
                created(v).is_some_and(|hero| {
                    hero.items
                        .iter()
                        .flatten()
                        .any(|item| item.id == ItemId::BLINK_DAGGER)
                })
            },
        },
        Step {
            asked: AtCreated(Cheat::RemoveHero),
            holds: |v, _| v.player(SlotId(1)).is_none(),
        },
        Step {
            asked: Typed("-spawncreeps"),
            holds: |v, _| creeps(v) > 0,
        },
        Step {
            asked: Typed("-killcreeps"),
            holds: |v, _| creeps(v) == 0,
        },
        Step {
            asked: Typed("-disablecreepspawn"),
            holds: |v, sent| {
                assert_eq!(
                    creeps(v),
                    0,
                    "no lane wave spawns while creep spawning is disabled"
                );
                v.game_tick() >= sent + bota_core::rules::WAVE_PERIOD_TICKS + 5
            },
        },
        Step {
            asked: Typed("-enablecreepspawn"),
            holds: |v, _| creeps(v) > 0,
        },
        Step {
            asked: Typed("-killcreeps"),
            holds: |v, _| creeps(v) == 0 && neutrals(v) == 0,
        },
        Step {
            asked: Typed("-spawnneutrals"),
            holds: |v, _| neutrals(v) > 0,
        },
        Step {
            asked: Typed("-wtf"),
            holds: |v, _| {
                my_hero(v).is_some_and(|hero| {
                    hero.abilities
                        .iter()
                        .all(|ability| ability.mana_cost == Some(0))
                })
            },
        },
        Step {
            asked: Typed("-unwtf"),
            holds: |v, _| {
                my_hero(v).is_some_and(|hero| {
                    hero.abilities
                        .iter()
                        .any(|ability| ability.mana_cost.is_some_and(|cost| cost > 0))
                })
            },
        },
        // Pools brought low, then mended back over a second by shares of their maxima.
        Step {
            asked: Button(Cheat::SetPools {
                health: 40,
                mana: 40,
            }),
            holds: |v, _| my_hero(v).is_some_and(|hero| hero.hp * 100 <= hero.max_hp * 41),
        },
        Step {
            asked: Button(Cheat::Restore {
                health_bp: 3_500,
                mana_bp: 3_500,
                ticks: 30,
            }),
            holds: |v, _| {
                my_hero(v).is_some_and(|hero| {
                    hero.hp * 100 >= hero.max_hp * 74 && hero.mana * 100 >= hero.max_mana * 74
                })
            },
        },
        Step {
            asked: Typed("-refresh"),
            holds: |v, _| my_hero(v).is_some_and(|hero| hero.hp == hero.max_hp),
        },
        Step {
            asked: Typed("-teleport"),
            holds: |v, _| {
                my_hero(v)
                    .is_some_and(|hero| hero.pos.within(spot(), bota_proto::Fixed::from_int(400)))
            },
        },
        Step {
            asked: Typed("-respawn"),
            holds: |v, _| {
                let map = bota_core::map_of(MapId(1));
                let home = bota_core::fountain_landing_aim(map, bota_proto::Team::Radiant);
                my_hero(v)
                    .is_some_and(|hero| hero.pos.within(home, bota_proto::Fixed::from_int(400)))
            },
        },
        Step {
            asked: Typed("-invulnerable"),
            holds: |v, _| {
                my_hero(v).is_some_and(|hero| hero.statuses.bits & StatusFlags::INVULNERABLE != 0)
            },
        },
        Step {
            asked: Button(Cheat::Stun {
                target: bota_proto::Target::None,
                ticks: 60,
            }),
            holds: |v, _| {
                my_hero(v).is_some_and(|hero| hero.statuses.bits & StatusFlags::STUNNED != 0)
            },
        },
        Step {
            asked: Button(Cheat::TimeOfDay { night: true }),
            holds: |v, _| v.clock.is_some_and(|clock| clock.day > 0),
        },
        Step {
            asked: Button(Cheat::CreateCreeps {
                enemy: true,
                at: spot(),
            }),
            holds: |v, _| creeps(v) > 0,
        },
        Step {
            asked: Typed("-suicide"),
            holds: |v, _| me(v).respawn_left > 0 && me(v).deaths == 1,
        },
        Step {
            // The cooldown's end is told as the tick of the reset, where it told none before.
            asked: Typed("-resetbuyback"),
            holds: |v, _| me(v).buyback.is_some_and(|buyback| buyback.ready_at > 0),
        },
        Step {
            asked: Button(Cheat::ResetHero),
            holds: |v, _| {
                me(v).level == 1
                    && me(v).gold.is_some_and(|g| {
                        (bota_core::rules::STARTING_GOLD..=bota_core::rules::STARTING_GOLD + 1)
                            .contains(&g)
                    })
            },
        },
        // Nothing aimed means the addressed unit: the hero itself falls.
        Step {
            asked: Button(Cheat::Destroy {
                target: bota_proto::Target::None,
            }),
            holds: |v, _| me(v).respawn_left > 0,
        },
    ]
}

/// The cheat a step asks for.
fn cheat_of(asked: &Asked) -> Cheat {
    match asked {
        Asked::Typed(line) => {
            // The chat form (a dash first) must be one the chat takes for a command.
            assert!(
                !line.starts_with('-') || bota_client_core::is_chat_command(line),
                "{line} is a command when typed into the chat"
            );
            parse_command(line, &Pointing(spot())).expect("a command")
        }
        Asked::Button(cheat) | Asked::AtCreated(cheat) => *cheat,
    }
}

/// Plays the steps one after another, each once the last one's effect
/// showed (or, without cheats, once its refusal came). Returns the
/// refusals heard.
fn play_steps(address: &str) -> Vec<RejectReason> {
    let (mut link, seated) =
        crate::common::join_seat(address, "cheater", HeroId::SHADOW_FIEND, None).expect("a seat");
    let mut seat = Seat::new(seated, SessionOptions::default());
    let steps = steps();
    let (mut at, mut waiting, mut sent_game_tick) = (0usize, false, 0u32);
    let mut refused = Vec::new();
    let mut ticks = 0u32;
    while at < steps.len() {
        ticks += 1;
        assert!(ticks < 20_000, "step {at} never showed");
        let msg = link.recv().expect("the link").expect("open");
        match seat.ingest(msg, &mut ()).expect("a sound stream") {
            Ingested::Rejected { reason, .. } => {
                refused.push(reason);
                at += 1;
                waiting = false;
            }
            Ingested::TickComplete { .. } => {
                let session = seat.session_mut().expect("started");
                let view = session.current().expect("a view").clone();
                if waiting && (steps[at].holds)(&view, sent_game_tick) {
                    at += 1;
                    waiting = false;
                }
                if !waiting && at < steps.len() {
                    let order = Order::Cheat {
                        cheat: cheat_of(&steps[at].asked),
                    };
                    let aimed = matches!(steps[at].asked, Asked::AtCreated(_))
                        .then(|| view.player(SlotId(1)).and_then(|row| row.unit))
                        .flatten();
                    let issued = IssuedOrder {
                        unit: aimed,
                        ..IssuedOrder::hero(order)
                    };
                    let outgoing = session.issue(issued).expect("issued");
                    link.send(&outgoing.message()).expect("sent");
                    sent_game_tick = view.game_tick();
                    waiting = true;
                }
                if let Some(tick) = session.end_turn() {
                    link.send(&bota_proto::ClientMsg::Ack { tick })
                        .expect("acked");
                }
            }
            Ingested::Over { .. } => panic!("the match ended at step {at}"),
            _ => {}
        }
    }
    refused
}

use crate::common::serve;

use crate::common::replay_records;

#[test]
fn every_command_does_what_dotas_does_and_the_replay_keeps_them() {
    let path = std::env::temp_dir().join(format!("bota-cheats-{}.brp", std::process::id()));
    let (address, server) = serve(opts(true, Some(path.clone())));
    let refused = play_steps(&address);
    assert!(refused.is_empty(), "nothing refused: {refused:?}");
    server
        .join()
        .expect("the server ends once the seat is empty");
    let records = replay_records(&path);
    let _ = std::fs::remove_file(&path);
    let started = records.iter().find_map(|record| match record {
        ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.cheats),
        _ => None,
    });
    assert_eq!(started, Some(true), "the replay knows cheats were on");
    let cheats: Vec<Cheat> = records
        .iter()
        .flat_map(|record| match record {
            ReplayRecord::Orders { orders, .. } => orders.clone(),
            _ => Vec::new(),
        })
        .filter_map(|order| match order.order {
            Order::Cheat { cheat } => Some(cheat),
            _ => None,
        })
        .collect();
    let seen_levels: Vec<_> = records
        .iter()
        .filter_map(|record| match record {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => created_learned(view),
            _ => None,
        })
        .collect();
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(level, cap)| *level == Some(*cap)))
    );
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(level, _)| *level == Some(0)))
    );
    let asked: Vec<Cheat> = steps().iter().map(|step| cheat_of(&step.asked)).collect();
    assert_eq!(cheats, asked, "every cheat used, in order");
}

#[test]
fn a_match_without_cheats_refuses_every_command() {
    let (address, server) = serve(opts(false, None));
    let refused = play_steps(&address);
    assert_eq!(refused.len(), steps().len());
    assert!(
        refused
            .iter()
            .all(|reason| *reason == RejectReason::NoCheats),
        "{refused:?}"
    );
    server
        .join()
        .expect("the server ends once the seat is empty");
}

#[test]
fn several_reserved_seats_cheat_only_in_a_lobby_that_turned_them_on() {
    let mut reserved = opts(true, None);
    reserved.players = 2;
    reserved.reserved = (0..2)
        .map(|seat| ReservedSeat {
            version: bota_server::lobby::VersionSource::Client,
            key: bota_proto::SeatKey([seat; 32]),
            name: format!("p{seat}"),
            team: if seat == 0 {
                bota_proto::Team::Radiant
            } else {
                bota_proto::Team::Dire
            },
            kind: None,
        })
        .collect();
    assert!(
        check_opts(&reserved).is_err(),
        "matchmaking's matches stay clean"
    );
    // A lobby whose owner turned cheats on, as the service says with --lobby-cheats.
    reserved.lobby_cheats = true;
    assert!(check_opts(&reserved).is_ok(), "a lobby's match may cheat");
    reserved.cheats = false;
    assert!(
        check_opts(&reserved).is_err(),
        "lobby cheats without cheats are no option"
    );
    reserved.lobby_cheats = false;
    assert!(check_opts(&reserved).is_ok());
    // A lone reserved seat has nobody to cheat against: a Demo Hero.
    let mut demo = opts(true, None);
    demo.players = 1;
    demo.reserved = reserved.reserved[..1].to_vec();
    assert!(check_opts(&demo).is_ok(), "one seat may cheat");
    assert!(
        check_opts(&opts(true, None)).is_ok(),
        "a local match may cheat"
    );
}

#[test]
fn a_queued_launch_refuses_the_hero_demo_without_cheats() {
    // What a matchmaking service launches for people playing each other: several reserved
    // seats and no cheats. The refusal is the one every way of setting up a match gives.
    let mut queued = opts(false, None);
    queued.map = bota_core::DEMO_ID;
    queued.rules = bota_proto::RulePreset::HeroDemo;
    queued.players = 2;
    queued.reserved = (0..2)
        .map(|seat| ReservedSeat {
            version: bota_server::lobby::VersionSource::Client,
            key: bota_proto::SeatKey([seat; 32]),
            name: format!("p{seat}"),
            team: if seat == 0 {
                bota_proto::Team::Radiant
            } else {
                bota_proto::Team::Dire
            },
            kind: None,
        })
        .collect();
    assert_eq!(
        check_opts(&queued),
        Err("rules 'hero_demo' require cheats on (--cheats)".to_owned())
    );
    // A lobby whose owner turned cheats on may play it.
    queued.cheats = true;
    queued.lobby_cheats = true;
    assert_eq!(check_opts(&queued), Ok(()));
}

#[test]
fn multi_reserved_seat_hero_demo_startup_enforces_cheats_and_lobby_cheats() {
    let make = |players: u8, cheats: bool, lobby_cheats: bool| {
        let mut o = opts(cheats, None);
        o.map = bota_core::DEMO_ID;
        o.rules = bota_proto::RulePreset::HeroDemo;
        o.players = players;
        o.lobby_cheats = lobby_cheats;
        o.reserved = (0..players)
            .map(|seat| ReservedSeat {
                version: bota_server::lobby::VersionSource::Client,
                key: bota_proto::SeatKey([seat; 32]),
                name: format!("p{seat}"),
                team: if seat % 2 == 0 {
                    bota_proto::Team::Radiant
                } else {
                    bota_proto::Team::Dire
                },
                kind: None,
            })
            .collect();
        o
    };
    assert!(
        check_opts(&make(2, false, false)).is_err(),
        "2 reserved seats without cheats on map 3 refused"
    );
    assert!(
        check_opts(&make(2, true, false)).is_err(),
        "2 reserved seats with --cheats but without --lobby-cheats on map 3 refused"
    );
    assert!(
        check_opts(&make(2, false, true)).is_err(),
        "2 reserved seats with --lobby-cheats without --cheats refused"
    );
    assert_eq!(
        check_opts(&make(2, true, true)),
        Ok(()),
        "2 reserved seats with --cheats and --lobby-cheats on map 3 accepted"
    );
    assert!(
        check_opts(&make(1, false, false)).is_err(),
        "1 reserved seat without cheats on map 3 refused"
    );
    assert_eq!(
        check_opts(&make(1, true, false)),
        Ok(()),
        "1 reserved seat with --cheats on map 3 (solo Demo Hero) accepted"
    );
}

fn map_center(map: MapId) -> Vec2 {
    let f = bota_core::map_of(map).fountains;
    Vec2 {
        x: bota_proto::Fixed {
            raw: (f[0].x.raw + f[1].x.raw) / 2,
        },
        y: bota_proto::Fixed {
            raw: (f[0].y.raw + f[1].y.raw) / 2,
        },
    }
}

fn spawn_walking_peer(address: String, mid: Vec2) -> thread::JoinHandle<()> {
    use bota_proto::{ClientMsg, Target};
    thread::spawn(move || {
        let (mut link, seated) =
            crate::common::join_seat(&address, "peer", HeroId::SHADOW_FIEND, None)
                .expect("peer seated");
        let mut seat = Seat::new(seated, SessionOptions::default());
        let mut walked = false;
        for _ in 0..2_000 {
            let Ok(Some(msg)) = link.recv() else { break };
            match seat.ingest(msg, &mut ()).expect("sound") {
                Ingested::TickComplete { .. } => {
                    let session = seat.session_mut().expect("started");
                    if !walked {
                        let go = session
                            .issue(IssuedOrder::hero(Order::Move {
                                target: Target::Pos(mid),
                            }))
                            .expect("walk");
                        let _ = link.send(&go.message());
                        walked = true;
                    }
                    if let Some(tick) = session.end_turn() {
                        let _ = link.send(&ClientMsg::Ack { tick });
                    }
                }
                Ingested::Over { .. } | Ingested::Aborted { .. } => break,
                _ => {}
            }
        }
    })
}

fn send_order(
    link: &mut Link,
    session: &mut bota_client_core::ClientSession,
    unit: Option<bota_proto::EntityId>,
    order: Order,
) {
    let issued = IssuedOrder {
        unit,
        ..IssuedOrder::hero(order)
    };
    let outgoing = session.issue(issued).expect("issued");
    link.send(&outgoing.message()).expect("sent");
}

#[test]
fn over_tcp_a_player_cannot_order_or_cheat_another_players_hero_with_cheats_off_or_on() {
    use bota_proto::{ClientMsg, Target};
    let mid = map_center(MapId(1));

    for cheats in [false, true] {
        let mut o = opts(cheats, None);
        o.players = 2;
        let (address, server) = serve(o);
        let peer = spawn_walking_peer(address.clone(), mid);

        let (mut link, seated) =
            crate::common::join_seat(&address, "tester", HeroId::SHADOW_FIEND, None)
                .expect("tester seated");
        let other_slot = if seated.slot == SlotId(0) {
            SlotId(1)
        } else {
            SlotId(0)
        };
        let mut seat = Seat::new(seated, SessionOptions::default());
        let orders = [
            Order::Move {
                target: Target::None,
            },
            Order::Cheat {
                cheat: Cheat::RemoveHero,
            },
            Order::Cheat {
                cheat: Cheat::Suicide,
            },
        ];
        let (mut sent, mut waiting, mut walked) = (0usize, false, false);
        let mut refusals = Vec::new();
        for _ in 0..2_000 {
            if refusals.len() == orders.len() {
                break;
            }
            let msg = link.recv().expect("recv").expect("open");
            match seat.ingest(msg, &mut ()).expect("sound") {
                Ingested::Rejected { reason, .. } => {
                    refusals.push(reason);
                    waiting = false;
                }
                Ingested::TickComplete { .. } => {
                    let session = seat.session_mut().expect("started");
                    let view = session.current().expect("view").clone();
                    if let Some(other_hero) = view.player(other_slot).and_then(|p| p.unit) {
                        if !waiting && sent < orders.len() {
                            send_order(&mut link, session, Some(other_hero), orders[sent]);
                            sent += 1;
                            waiting = true;
                        }
                    } else if !walked {
                        send_order(
                            &mut link,
                            session,
                            None,
                            Order::Move {
                                target: Target::Pos(mid),
                            },
                        );
                        walked = true;
                    }
                    if let Some(tick) = session.end_turn() {
                        link.send(&ClientMsg::Ack { tick }).expect("acked");
                    }
                }
                Ingested::Over { .. } | Ingested::Aborted { .. } => break,
                _ => {}
            }
        }
        assert_eq!(
            refusals,
            vec![RejectReason::NotYourUnit; orders.len()],
            "cheats={cheats}: orders to another player's hero over TCP must be refused"
        );
        let _ = link.send(&ClientMsg::LeaveGame);
        drop(link);
        peer.join().expect("peer thread");
        server.join().expect("server thread");
    }
}

fn probe_departed_hero_orders(
    address: &str,
    name: &str,
    key: u8,
    orders: &[Order],
    ready_rx: std::sync::mpsc::Receiver<()>,
    done_tx: std::sync::mpsc::Sender<()>,
) -> Vec<RejectReason> {
    use bota_proto::{ClientMsg, SeatKey};
    let (mut link, seated) = crate::common::join_seat(
        address,
        name,
        HeroId::SHADOW_FIEND,
        Some(SeatKey([key; 32])),
    )
    .expect("peer seated");
    let mut seat = Seat::new(seated, SessionOptions::default());
    let mut ready = false;
    let mut sent = 0usize;
    let mut waiting = false;
    let mut refusals = Vec::new();
    for _ in 0..2_000 {
        let Ok(Some(msg)) = link.recv() else { break };
        match seat.ingest(msg, &mut ()).expect("sound") {
            Ingested::Rejected { reason, .. } => {
                refusals.push(reason);
                waiting = false;
                if refusals.len() == orders.len() {
                    let _ = done_tx.send(());
                }
            }
            Ingested::TickComplete { .. } => {
                if !ready && ready_rx.try_recv().is_ok() {
                    ready = true;
                }
                let session = seat.session_mut().expect("started");
                let departed = session
                    .current()
                    .and_then(|v| v.player(SlotId(1)))
                    .and_then(|p| p.unit);
                if ready
                    && let Some(departed) = departed
                    && !waiting
                    && sent < orders.len()
                {
                    let issued = IssuedOrder {
                        unit: Some(departed),
                        ..IssuedOrder::hero(orders[sent])
                    };
                    let outgoing = session.issue(issued).expect("issued");
                    let _ = link.send(&outgoing.message());
                    sent += 1;
                    waiting = true;
                }
                if let Some(tick) = session.end_turn() {
                    let _ = link.send(&ClientMsg::Ack { tick });
                }
            }
            Ingested::Over { .. } | Ingested::Aborted { .. } => break,
            _ => {}
        }
    }
    refusals
}

fn spawn_leaver(address: String) -> thread::JoinHandle<()> {
    use bota_proto::{ClientMsg, SeatKey};
    thread::spawn(move || {
        let (mut link, seated) = crate::common::join_seat(
            &address,
            "leaver",
            HeroId::SHADOW_FIEND,
            Some(SeatKey([2; 32])),
        )
        .expect("leaver seated");
        let mut seat = Seat::new(seated, SessionOptions::default());
        let mut ticks = 0u32;
        for _ in 0..200 {
            let Ok(Some(msg)) = link.recv() else { break };
            if let Ingested::TickComplete { .. } = seat.ingest(msg, &mut ()).expect("sound") {
                ticks += 1;
                if let Some(tick) = seat.session_mut().and_then(|s| s.end_turn()) {
                    let _ = link.send(&ClientMsg::Ack { tick });
                }
                if ticks == 2 {
                    let _ = link.send(&ClientMsg::LeaveGame);
                    break;
                }
            }
        }
    })
}

#[test]
fn a_departed_players_hero_stays_uncontrollable_and_unremovable_with_cheats_on() {
    use bota_proto::{ClientMsg, SeatKey, Target, Team};

    let make_seat = |key: u8, name: &str, team: Team| ReservedSeat {
        version: bota_server::lobby::VersionSource::Client,
        key: SeatKey([key; 32]),
        name: name.to_owned(),
        team,
        kind: None,
    };
    let mut o = opts(true, None);
    o.players = 3;
    o.lobby_cheats = true;
    o.reserved = vec![
        make_seat(1, "keeper", Team::Radiant),
        make_seat(2, "leaver", Team::Radiant),
        make_seat(3, "enemy", Team::Dire),
    ];
    let (address, server) = serve(o);
    let leaver = spawn_leaver(address.clone());

    let (departed_tx, departed_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let addr_enemy = address.clone();
    let enemy = thread::spawn(move || {
        let enemy_orders = [
            Order::Move {
                target: Target::None,
            },
            Order::Cheat {
                cheat: Cheat::RemoveHero,
            },
            Order::Cheat {
                cheat: Cheat::Suicide,
            },
        ];
        probe_departed_hero_orders(&addr_enemy, "enemy", 3, &enemy_orders, departed_rx, done_tx)
    });

    let (mut link, seated) = crate::common::join_seat(
        &address,
        "keeper",
        HeroId::SHADOW_FIEND,
        Some(SeatKey([1; 32])),
    )
    .expect("keeper seated");
    let mut seat = Seat::new(seated, SessionOptions::default());
    // An allied teammate inherits unit control of an abandoned ally, but cheats remain refused on
    // another real player's hero.
    let orders = [
        Order::Cheat {
            cheat: Cheat::RemoveHero,
        },
        Order::Cheat {
            cheat: Cheat::Suicide,
        },
        Order::Cheat {
            cheat: Cheat::Levels { count: 1 },
        },
    ];
    let (mut leaver_gone, mut forwarded, mut all_vision, mut enemy_done) =
        (false, false, false, false);
    let (mut sent, mut waiting) = (0usize, false);
    let mut refusals = Vec::new();
    let mut last_view = None;
    for _ in 0..2_000 {
        if !enemy_done && done_rx.try_recv().is_ok() {
            enemy_done = true;
        }
        if refusals.len() == orders.len() && enemy_done {
            break;
        }
        let msg = link.recv().expect("recv").expect("open");
        match seat.ingest(msg, &mut ()).expect("sound") {
            Ingested::Passed(boxed) => {
                if matches!(
                    *boxed,
                    ServerMsg::ParticipantLeft {
                        slot: Some(SlotId(1)),
                        ..
                    }
                ) {
                    leaver_gone = true;
                }
            }
            Ingested::Rejected { reason, .. } => {
                refusals.push(reason);
                waiting = false;
            }
            Ingested::TickComplete { .. } => {
                let session = seat.session_mut().expect("started");
                let view = session.current().expect("view").clone();
                if !all_vision {
                    send_order(
                        &mut link,
                        session,
                        None,
                        Order::Cheat {
                            cheat: Cheat::AllVision { on: true },
                        },
                    );
                    all_vision = true;
                } else if leaver_gone && !waiting && sent < orders.len() {
                    let departed_hero = view
                        .player(SlotId(1))
                        .and_then(|p| p.unit)
                        .expect("departed");
                    if !forwarded {
                        let _ = departed_tx.send(());
                        forwarded = true;
                    }
                    send_order(&mut link, session, Some(departed_hero), orders[sent]);
                    sent += 1;
                    waiting = true;
                }
                last_view = Some(view);
                if let Some(tick) = session.end_turn() {
                    link.send(&ClientMsg::Ack { tick }).expect("acked");
                }
            }
            Ingested::Over { .. } | Ingested::Aborted { .. } => break,
            _ => {}
        }
    }
    assert!(leaver_gone, "leaver's PlayerLeft was heard");
    assert_eq!(
        refusals,
        vec![RejectReason::NotYourUnit; orders.len()],
        "cheats targeting a departed teammate's hero must be refused with NotYourUnit"
    );
    let view = last_view.expect("a snapshot");
    assert!(
        view.player(SlotId(1)).is_some_and(|p| p.respawn_left == 0),
        "departed player's hero stayed in the match and alive"
    );
    let _ = link.send(&ClientMsg::LeaveGame);
    drop(link);
    leaver.join().expect("leaver thread");
    let enemy_refusals = enemy.join().expect("enemy thread");
    assert_eq!(
        enemy_refusals,
        vec![RejectReason::NotYourUnit; 3],
        "an enemy must not control or cheat a departed player's hero"
    );
    server.join().expect("server thread");
}

#[test]
fn setup_cheats_reject_out_of_range_values_and_disabled_matches() {
    use bota_proto::{DamageKind, OutgoingOrder, Target, Team};
    use bota_server::{game::OrderDelay, local::LocalMatch};

    let cfg = crate::common::solo_mid_config(&[Team::Radiant]);
    let mut game = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match").0;
    let initial = my_hero(&game.world().view(Team::Radiant))
        .expect("hero")
        .clone();
    let mut seq = 1u32;
    let mut send = |game: &mut LocalMatch, cheat: Cheat| -> Vec<RejectReason> {
        let tick = game.tick();
        seq += 1;
        let order = OutgoingOrder {
            seq,
            unit: None,
            order: Order::Cheat { cheat },
            seen: tick,
            queue: false,
        };
        game.step(&[&[order]])
            .expect("step")
            .remove(0)
            .into_iter()
            .filter_map(|msg| match msg {
                ServerMsg::OrderRejected { reason, .. } => Some(reason),
                _ => None,
            })
            .collect()
    };

    let bad_cheats = [
        Cheat::SetPools {
            health: 0,
            mana: 50,
        },
        Cheat::SetPools {
            health: 101,
            mana: 50,
        },
        Cheat::SetPools {
            health: 50,
            mana: 101,
        },
        Cheat::SetPools {
            health: 255,
            mana: 255,
        },
        Cheat::Damage {
            target: Target::None,
            amount: 0,
            kind: DamageKind::Pure,
        },
        Cheat::Damage {
            target: Target::None,
            amount: 1001,
            kind: DamageKind::Pure,
        },
        Cheat::Damage {
            target: Target::None,
            amount: u16::MAX,
            kind: DamageKind::Pure,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 0,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: u32::MAX,
        },
    ];
    for cheat in bad_cheats {
        assert_eq!(
            send(&mut game, cheat),
            vec![RejectReason::BadCheat],
            "{cheat:?}"
        );
    }

    game.world_mut().cheats = false;
    let valid_cheats = [
        Cheat::SetPools {
            health: 25,
            mana: 10,
        },
        Cheat::Damage {
            target: Target::None,
            amount: 100,
            kind: DamageKind::Pure,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: 1,
        },
    ];
    for cheat in valid_cheats {
        assert_eq!(
            send(&mut game, cheat),
            vec![RejectReason::NoCheats],
            "{cheat:?}"
        );
    }

    let view = game.world().view(Team::Radiant);
    let hero = my_hero(&view).expect("hero");
    assert_eq!(hero.hp, hero.max_hp);
    assert_eq!(hero.mana, hero.max_mana);
    assert_eq!(hero.effects, initial.effects);
    assert_eq!(hero.statuses, initial.statuses);
}
