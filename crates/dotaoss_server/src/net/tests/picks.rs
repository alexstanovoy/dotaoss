//! A seat picks only an allowed hero, and its pick is final once it was
//! ready with it.

use super::*;
use dotaoss_core::Catalogue;
use dotaoss_proto::{MapId, SeatKey};

use crate::lobby::ReservedSeat;

/// Slot 0 of the lobby states a client is told until `done` holds for one.
fn first_seat_until(
    client: &mut TestClient,
    mut done: impl FnMut(&dotaoss_proto::LobbySlot) -> bool,
) -> Vec<dotaoss_proto::LobbySlot> {
    let mut seen = Vec::new();
    loop {
        let slot = client.recv_until(|msg| match msg {
            ServerMsg::LobbyState { mut slots, .. } => Some(slots.remove(0)),
            _ => None,
        });
        let last = done(&slot);
        seen.push(slot);
        if last {
            return seen;
        }
    }
}

#[test]
fn a_hero_not_allowed_is_never_picked() {
    let mut opts = realtime(30);
    opts.heroes = Some(vec![HeroId::SHADOW_FIEND]);
    // One seat that may not share: the pool of one is then left to the seat to pick.
    opts.players = 1;
    opts.same_heroes = false;
    let addr = start_server(opts);
    let mut client = TestClient::connect(addr);
    client.hello(Role::Bot, None);
    let initial = first_seat_until(&mut client, |slot| !slot.name.is_empty());
    assert_eq!(initial.last().and_then(|s| s.hero), None);
    for msg in [
        ClientMsg::PickHero {
            hero: HeroId::PUDGE,
        },
        ClientMsg::SetReady(false),
        ClientMsg::PickHero {
            hero: HeroId::SHADOW_FIEND,
        },
    ] {
        client.send(&msg);
    }
    let seen = first_seat_until(&mut client, |slot| slot.hero.is_some());
    let heroes: Vec<Option<HeroId>> = seen.iter().map(|slot| slot.hero).collect();
    assert!(
        heroes.iter().all(|h| *h != Some(HeroId::PUDGE)),
        "the refused pick changed nothing: {heroes:?}"
    );
    assert_eq!(heroes.last(), Some(&Some(HeroId::SHADOW_FIEND)));
}

#[test]
fn a_pick_is_final_once_the_seat_was_ready_with_it() {
    let addr = start_server(realtime(31));
    let mut client = TestClient::connect(addr);
    client.hello(Role::Bot, None);
    let switch = ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    };
    client.send(&ClientMsg::PickHero {
        hero: HeroId::PUDGE,
    });
    client.send(&ClientMsg::SetReady(true));
    let _ = first_seat_until(&mut client, |slot| slot.hero.is_some() && slot.ready);
    client.send(&switch);
    client.send(&ClientMsg::SetReady(false));
    let seen_unready = first_seat_until(&mut client, |slot| !slot.ready);
    assert!(
        seen_unready
            .iter()
            .all(|slot| slot.hero == Some(HeroId::PUDGE)),
        "{seen_unready:?}"
    );
    client.send(&switch);
    client.send(&ClientMsg::SetReady(true));
    let seen_ready = first_seat_until(&mut client, |slot| slot.ready);
    assert!(
        seen_ready
            .iter()
            .all(|slot| slot.hero == Some(HeroId::PUDGE)),
        "{seen_ready:?}"
    );
}

/// The heroes two absent seats are given once the lobby runs out of time,
/// on a map, from a seed, with Pudge and Shadow Fiend allowed.
fn heroes_given(
    map: MapId,
    rules: dotaoss_proto::RulePreset,
    seed: u64,
    allowed: Vec<HeroId>,
) -> Vec<HeroId> {
    let mut opts = realtime(seed);
    let keys = [SeatKey([1; 32]), SeatKey([2; 32])];
    opts.reserved = keys
        .iter()
        .zip([Team::Radiant, Team::Dire])
        .map(|(key, team)| ReservedSeat {
            version: crate::lobby::VersionSource::Client,
            kind: None,
            key: *key,
            name: "absent".to_owned(),
            team,
        })
        .collect();
    opts.referee_key = Some(SeatKey([9; 32]));
    // The lobby ends this long after the referee has been welcomed: the clock is held until then.
    opts.start_after = Some(Duration::from_millis(300));
    opts.map = map;
    opts.rules = rules;
    opts.heroes = Some(allowed);
    let (addr, clock) = start_clocked_server(opts);
    let mut referee = TestClient::connect(addr);
    referee.hello(Role::Referee, Some(SeatKey([9; 32])));
    referee.welcome();
    clock.advance(Duration::from_millis(300));
    referee
        .match_start()
        .picks
        .iter()
        .map(|pick| pick.hero)
        .collect()
}

#[test]
fn a_seat_without_a_pick_is_given_an_allowed_hero() {
    // Whatever the seed would draw from every hero, a single allowed one is
    // what each seat gets.
    for hero in [HeroId::PUDGE, HeroId::SHADOW_FIEND] {
        assert_eq!(
            heroes_given(MapId(0), dotaoss_proto::RulePreset::Default, 32, vec![hero]),
            [hero, hero]
        );
    }
}

/// Solo Mid's 1v1 is a Shadow Fiend mirror: a seat that picks none plays
/// Shadow Fiend there whatever else is allowed, where the default Dota rules,
/// which name no default hero, draw one of the allowed.
#[test]
fn a_seat_without_a_pick_plays_the_maps_default_hero() {
    let both = || vec![HeroId::PUDGE, HeroId::SHADOW_FIEND];
    let fiend = [HeroId::SHADOW_FIEND; 2];
    for seed in 33..37 {
        assert_eq!(
            heroes_given(MapId(0), dotaoss_proto::RulePreset::SoloMid, seed, both()),
            fiend,
            "seed {seed}"
        );
    }
    let drawn: Vec<HeroId> = (33..37)
        .flat_map(|seed| heroes_given(MapId(0), dotaoss_proto::RulePreset::Default, seed, both()))
        .collect();
    assert!(
        drawn.contains(&HeroId::PUDGE),
        "drawn on the Dota map: {drawn:?}"
    );
    // Not allowed, it is not given.
    assert_eq!(
        heroes_given(
            MapId(0),
            dotaoss_proto::RulePreset::SoloMid,
            33,
            vec![HeroId::PUDGE]
        ),
        [HeroId::PUDGE; 2]
    );
}

/// A pool of one hero that two seats may share is a forced pick: the server tells it, and gives
/// it to each seat as it is taken, ready; nobody chooses, and the match starts once both are held.
#[test]
fn a_pool_of_one_is_given_to_every_seat_ready() {
    let mut opts = realtime(32);
    opts.map = dotaoss_core::DOTA_ID;
    opts.rules = dotaoss_proto::RulePreset::SoloMid;
    opts.heroes = Some(vec![HeroId::SHADOW_FIEND]);
    opts.same_heroes = true;
    let addr = start_server(opts);
    let mut seats = [TestClient::connect(addr), TestClient::connect(addr)];
    for seat in &mut seats {
        seat.hello(Role::Bot, None);
        seat.welcome();
    }
    // Neither says a word more: the lobby tells the pool and both seats picked and ready.
    for seat in &mut seats {
        let (heroes, slots) = seat.recv_until(|msg| match msg {
            ServerMsg::LobbyState { heroes, slots, .. }
                if slots.iter().all(|s| s.hero.is_some() && s.ready) =>
            {
                Some((heroes, slots))
            }
            _ => None,
        });
        assert_eq!(heroes, [HeroId::SHADOW_FIEND]);
        assert!(slots.iter().all(|s| s.hero == Some(HeroId::SHADOW_FIEND)));
    }
    let view = seats[0].recv_until(|msg| snapshot(msg).filter(|view| view.tick > 1));
    assert_eq!(view.players.len(), 2);
}

/// A pool naming a hero twice is refused with the options: it could grow past the heroes there
/// are, and every client refuses a lobby that offers more.
#[test]
fn a_hero_pool_naming_a_hero_twice_is_refused_with_the_options() {
    let mut opts = realtime(16);
    opts.heroes = Some(vec![HeroId::PUDGE; dotaoss_core::HEROES.len() + 1]);
    assert_eq!(
        crate::game_loop::check_opts(&opts),
        Err(format!(
            "the allowed heroes name hero {} twice",
            HeroId::PUDGE.0
        ))
    );
}

#[test]
fn duplicate_lobby_messages_emit_zero_extra_lobby_state_broadcasts() {
    let addr = start_server(realtime(39));
    let mut client = TestClient::connect(addr);
    client.hello(Role::Bot, None);
    assert_eq!(client.welcome(), Some(SlotId(0)));
    let initial = first_seat_until(&mut client, |slot| !slot.name.is_empty());
    assert_eq!(initial.len(), 1);

    let full_cat = dotaoss_core::Catalogue::FULL.prefix();
    for msg in [
        ClientMsg::hello(Role::Bot, "dup", None, dotaoss_core::WIRE_FINGERPRINT),
        ClientMsg::SetReady(false),
        ClientMsg::SetReady(false),
        ClientMsg::Catalogue(full_cat),
        ClientMsg::Catalogue(full_cat),
    ] {
        client.send(&msg);
    }
    client.send(&ClientMsg::PickHero {
        hero: HeroId::PUDGE,
    });
    let pudge = first_seat_until(&mut client, |slot| slot.hero == Some(HeroId::PUDGE));
    assert_eq!(
        pudge.iter().map(|s| s.hero).collect::<Vec<_>>(),
        vec![Some(HeroId::PUDGE)]
    );

    for msg in [
        ClientMsg::PickHero {
            hero: HeroId::PUDGE,
        },
        ClientMsg::Catalogue(full_cat),
        ClientMsg::SetReady(false),
    ] {
        client.send(&msg);
    }
    client.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });
    let fiend = first_seat_until(&mut client, |slot| slot.hero == Some(HeroId::SHADOW_FIEND));
    assert_eq!(
        fiend.iter().map(|s| s.hero).collect::<Vec<_>>(),
        vec![Some(HeroId::SHADOW_FIEND)],
        "no-op Hello, SetReady(false), Catalogue(same), and PickHero(same) must emit zero extra LobbyState broadcasts"
    );
}

#[test]
fn pre_hello_non_greeting_frames_close_unauthenticated_connections_immediately() {
    let addr = start_server(realtime(40));
    let bad_cat = ClientMsg::Catalogue(dotaoss_proto::CataloguePrefix {
        items: 0,
        digest: 0,
    });
    let order = ClientMsg::Order {
        seq: 1,
        unit: None,
        order: Order::Glyph,
        seen: None,
        queue: false,
    };
    for msg in [
        bad_cat.clone(),
        ClientMsg::SetReady(true),
        order.clone(),
        ClientMsg::PickHero {
            hero: HeroId::PUDGE,
        },
    ] {
        let mut stranger = TestClient::connect(addr);
        stranger.send(&msg);
        assert_eq!(
            stranger.recv_or_hangup(),
            None,
            "pre-Hello {msg:?} must drop connection cleanly without CatalogueMismatch or other reply"
        );
    }

    let (_c1, _) = join_as_bot(addr, "a");
    let (mut c2, _) = join_as_bot(addr, "b");
    let _ = c2.recv_until(snapshot);
    for msg in [bad_cat, order, ClientMsg::SetReady(true)] {
        let mut stranger = TestClient::connect(addr);
        stranger.send(&msg);
        assert_eq!(
            stranger.recv_or_hangup(),
            None,
            "in-match pre-Hello {msg:?} must drop connection cleanly"
        );
    }
}

#[test]
fn lobby_toggle_spam_burst_coalesces_without_overflowing_peer_outbox() {
    let addr = start_server(realtime(41));
    let mut attacker = TestClient::connect(addr);
    attacker.hello(Role::Bot, None);
    assert_eq!(attacker.welcome(), Some(SlotId(0)));

    let mut bystander = TestClient::connect(addr);
    bystander.hello(Role::Bot, None);
    assert_eq!(bystander.welcome(), Some(SlotId(1)));
    let _ = first_seat_until(&mut bystander, |slot| !slot.name.is_empty());

    // Send 1,500 alternating SetReady(true)/SetReady(false) frames in bursts of 32 while the
    // bystander does not read from its socket at all (> Outbox::QUEUE_LIMIT = 1024 total state
    // changes). A Probe is answered before the lobby reads what came ahead of it, so each burst
    // ends with a catalogue change the attacker waits to see broadcast: the lobby has then read
    // the whole burst, and no more than one is ever queued (MAX_QUEUED_MESSAGES_PER_PEER = 64).
    let catalogues = [
        Catalogue::first(Catalogue::FULL.items() - 1).expect("a smaller catalogue"),
        Catalogue::FULL,
    ];
    let mut sent = 0usize;
    for burst in 0usize.. {
        if sent == 1500 {
            break;
        }
        let batch = (1500 - sent).min(32);
        let mut payload = Vec::new();
        for i in 0..batch {
            payload.extend(
                encode_frame_to_vec(&ClientMsg::SetReady((sent + i).is_multiple_of(2)))
                    .expect("encode SetReady"),
            );
        }
        let told = catalogues[burst % 2].prefix();
        payload.extend(encode_frame_to_vec(&ClientMsg::Catalogue(told)).expect("encode Catalogue"));
        attacker
            .stream
            .write_all(&payload)
            .expect("send toggle batch");
        attacker.recv_until(|msg| {
            matches!(msg, ServerMsg::LobbyState { catalogue, .. } if catalogue == told)
                .then_some(())
        });
        sent += batch;
    }
    attacker.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });

    // Bystander must stay alive (not aborted by Outbox::QUEUE_LIMIT = 1024 overflow) and receive
    // a coalesced stream of LobbyState frames ending with PickHero(SHADOW_FIEND).
    let seen = first_seat_until(&mut bystander, |slot| {
        slot.hero == Some(HeroId::SHADOW_FIEND)
    });
    assert!(
        seen.len() < 1024,
        "coalesced LobbyState broadcasts must stay below Outbox::QUEUE_LIMIT (1024), got {}",
        seen.len()
    );
    assert_eq!(seen.last().and_then(|s| s.hero), Some(HeroId::SHADOW_FIEND));
    assert!(!seen.last().expect("final slot").ready);
}

/// Toggle spam is broadcast at most once a throttle interval, so a continuously reading seat is
/// told a bounded number of lobby states however many toggles come in.
#[test]
fn toggle_spam_is_broadcast_at_most_once_a_throttle_interval() {
    use crate::game_loop::LOBBY_BROADCAST_INTERVAL;

    let (addr, clock) = start_clocked_server(realtime(42));
    let mut attacker = TestClient::connect(addr);
    attacker.hello(Role::Bot, None);
    assert_eq!(attacker.welcome(), Some(SlotId(0)));
    let mut bystander = TestClient::connect(addr);
    bystander.hello(Role::Bot, None);
    let slot1 = bystander.welcome().expect("seat 1");
    assert_eq!(slot1, SlotId(1));
    let (told, states) = mpsc::channel();
    let reader = read_lobby_until_picked(bystander, slot1, told);
    let next_state = || states.recv_timeout(HANG_GUARD).expect("a lobby state");

    // Baseline: the bystander is told the lobby with both seats held, whatever states the two
    // welcomes went out in; nothing is left to broadcast after it.
    clock.advance(LOBBY_BROADCAST_INTERVAL);
    while next_state()[1].role.is_none() {}

    // 60 alternating SetReady toggles in one write, fewer than MAX_QUEUED_MESSAGES_PER_PEER, in
    // one instant of the lobby's time. The lobby echoes a chat line at once, so hearing it back
    // says the lobby read every toggle ahead of it.
    let mut payload = Vec::new();
    for i in 0usize..60 {
        payload.extend(
            encode_frame_to_vec(&ClientMsg::SetReady(i.is_multiple_of(2)))
                .expect("encode SetReady"),
        );
    }
    payload.extend(encode_frame_to_vec(&say(Audience::All, "toggled")).expect("encode Say"));
    attacker.stream.write_all(&payload).expect("send toggles");
    heard_back(&mut attacker, "toggled");
    // One interval later the toggles go out as one state, the bystander's next.
    clock.advance(LOBBY_BROADCAST_INTERVAL);
    let toggled = next_state();
    assert_eq!((toggled[0].ready, toggled[0].hero), (false, None));

    attacker.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });
    attacker.send(&say(Audience::All, "picked"));
    heard_back(&mut attacker, "picked");
    clock.advance(LOBBY_BROADCAST_INTERVAL);
    let picked = next_state();
    assert_eq!(
        (picked[0].ready, picked[0].hero),
        (false, Some(HeroId::SHADOW_FIEND)),
        "one lobby state per throttle interval for 60 toggles and a pick"
    );
    reader.join().expect("bystander reader thread");
}

/// Reads `bystander`'s messages on a thread of its own through a real dotaoss_client::Seat,
/// telling `told` the slots of each lobby state, until slot 0 picked Shadow Fiend.
fn read_lobby_until_picked(
    mut bystander: TestClient,
    slot1: SlotId,
    told: mpsc::Sender<Vec<dotaoss_proto::LobbySlot>>,
) -> std::thread::JoinHandle<()> {
    use dotaoss_client::{Seat, Seated, SessionOptions};
    std::thread::spawn(move || {
        let mut seat = Seat::new(
            Seated {
                player: dotaoss_proto::PlayerId(2),
                slot: slot1,
                tick_rate: 30,
                mode: dotaoss_proto::TickMode::Realtime,
                hero: None,
            },
            SessionOptions::default(),
        );
        loop {
            let msg = bystander.recv();
            let picked = match &msg {
                ServerMsg::LobbyState { slots, .. } => {
                    told.send(slots.clone()).expect("the test reads on");
                    slots[0].hero == Some(HeroId::SHADOW_FIEND)
                }
                _ => false,
            };
            seat.ingest(msg, &mut ())
                .expect("Seat must never trip MAX_MESSAGES_BEFORE_MATCH_START");
            if picked {
                break;
            }
        }
    })
}

/// Waits until `client` hears its own all-chat line `text` back.
fn heard_back(client: &mut TestClient, text: &str) {
    client.recv_until(|msg| {
        matches!(msg, ServerMsg::Heard(ref heard)
            if matches!(&heard.line.body, Body::Text(said) if said == text))
        .then_some(())
    });
}
