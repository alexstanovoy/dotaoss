//! Who may watch without a seat's key, and which orders a watcher is told:
//! live ones only through the eyes its key opens.

use bota_proto::{PlayerId, SeatKey, SlotOrder, Vec2};

use super::*;
use crate::spectators::Spectators;

fn orders_told(messages: &[ServerMsg]) -> Vec<SlotOrder> {
    messages
        .iter()
        .filter_map(|msg| match msg {
            ServerMsg::Orders { orders, .. } => Some(orders.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn a_keyless_spectator_is_refused_unless_the_server_lets_anyone_watch() {
    let addr = start_server(realtime(20));
    for key in [None, Some(SeatKey([5; 32]))] {
        let mut watcher = TestClient::connect(addr);
        watcher.hello(Role::Spectator, key);
        assert_eq!(watcher.refusal(), RejectReason::NotAdmitted, "{key:?}");
    }
    let (_seated, slot) = join_as_bot(addr, "alpha");
    assert_eq!(slot, Some(SlotId(0)), "the seats are untouched");
}

#[test]
fn an_open_spectator_borrows_a_sides_fog_but_is_told_no_order() {
    let mut opts = realtime(9);
    opts.spectators = Spectators::Open;
    let addr = start_server(opts);
    let (mut c1, _) = join_as_bot(addr, "alpha");
    let (mut c2, _) = join_as_bot(addr, "beta");
    let mut watcher = TestClient::connect(addr);
    watcher.hello(Role::Spectator, None);
    assert_eq!(watcher.welcome(), None, "a spectator takes no seat");
    let first = watcher.recv_until(snapshot);
    assert_eq!(
        first.viewer, None,
        "everything, before any eyes are asked for"
    );

    watcher.send(&ClientMsg::ViewAs {
        seat: Some(SlotId(1)),
    });
    let fogged = watcher.recv_until(|msg| snapshot(msg).filter(|view| view.viewer.is_some()));
    assert_eq!(fogged.viewer, Some(Team::Dire), "the chosen side's fog");
    for (seq, client) in [&mut c1, &mut c2].into_iter().enumerate() {
        client.send(&move_order(seq as u32 + 1, 15000, 15000));
    }
    // A seat's line is taken after its order, and an order is told with the tick it is taken on
    // or the one after: the watcher has been told every order once it is shown the tick after
    // the later line.
    let spoken: Vec<ServerMsg> = [&mut c1, &mut c2]
        .into_iter()
        .flat_map(|client| client.say_all_and_hear("go"))
        .collect();
    let said_at = spoken
        .iter()
        .filter_map(|msg| match msg {
            ServerMsg::Heard(heard) => heard.tick,
            _ => None,
        })
        .max()
        .expect("a line said in the match");
    let told = watcher.collect_through_tick(said_at + 2);
    assert!(
        told.iter()
            .filter_map(|msg| snapshot(msg.clone()))
            .all(|view| view.viewer == Some(Team::Dire)),
        "the chosen side's fog throughout"
    );
    assert_eq!(
        orders_told(&told),
        Vec::new(),
        "borrowed eyes are told no order"
    );
}

#[test]
fn the_key_that_claimed_a_seat_watches_it_live_with_its_orders() {
    let addr = start_server(realtime(21));
    let key = SeatKey([7; 32]);
    let mut c1 = TestClient::connect(addr);
    c1.hello(Role::Bot, Some(key));
    assert_eq!(c1.welcome(), Some(SlotId(0)));
    c1.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });
    c1.send(&ClientMsg::SetReady(true));
    let mut watcher = TestClient::connect(addr);
    watcher.hello(Role::Spectator, Some(key));
    assert_eq!(watcher.welcome(), None);
    let (_c2, _) = join_as_bot(addr, "beta");
    // Its eyes are its key's: asking for the other side's changes nothing.
    watcher.send(&ClientMsg::ViewAs {
        seat: Some(SlotId(1)),
    });
    assert_eq!(watcher.recv_until(snapshot).viewer, Some(Team::Radiant));
    // The seat names a unit as its side does, and so is it told on.
    let seen = c1.recv_until(snapshot);
    let target = Target::Unit(seen.units.last().expect("a unit of its own").id);
    c1.send(&ClientMsg::Order {
        seq: 1,
        unit: None,
        order: Order::Move { target },
        seen: None,
        queue: false,
    });
    let told = watcher.recv_until(|msg| match msg {
        ServerMsg::Orders { orders, .. } => Some(orders),
        _ => None,
    });
    assert!(told.iter().all(|given| given.slot == SlotId(0)), "{told:?}");
    assert_eq!(told[0].order, Order::Move { target });
}

/// Plays a lockstep match by hand: both seats acknowledge every tick up to
/// `last`, and the first seat gives one order on tick 5. Returns the tick the
/// match then stands on, waiting.
fn play_to(c1: &mut TestClient, c2: &mut TestClient, last: u32) -> u32 {
    let mut tick = 0;
    while tick < last {
        for client in [&mut *c1, &mut *c2] {
            tick = client.recv_until(snapshot).tick;
            client.send(&ClientMsg::Ack { tick });
        }
        if tick == 5 {
            c1.send(&move_order(1, 1000, 1000));
        }
    }
    c1.recv_until(snapshot).tick
}

#[test]
fn a_late_spectator_is_shown_the_match_that_many_seconds_behind_with_both_seats_orders() {
    let mut opts = realtime(22);
    opts.mode = bota_proto::TickMode::Lockstep;
    // A hundred seconds: only acknowledgements move this match.
    opts.ack_timeout_ticks = 6000;
    opts.spectators = Spectators::Delayed { secs: 1 };
    // A second of game time, at a pace of 20 ticks a second.
    let delay = bota_core::rules::TICKS_PER_SECOND;
    let addr = start_server(opts);
    let (mut c1, _) = join_as_bot(addr, "alpha");
    let (mut c2, _) = join_as_bot(addr, "beta");
    let mut watcher = TestClient::connect(addr);
    watcher.hello(Role::Spectator, None);
    assert_eq!(watcher.welcome(), None);

    let live = play_to(&mut c1, &mut c2, delay + 10);
    // The match stands waiting for acknowledgements on `live`. A late spectator hears its own
    // lines as they are said, so a line it says comes after every tick it is shown.
    watcher.send(&say(Audience::Spectators, "now"));
    let told = watcher.collect_until(|msg| matches!(msg, ServerMsg::Heard(_)));
    let ticks: Vec<u32> = told
        .iter()
        .filter_map(|msg| snapshot(msg.clone()))
        .map(|view| view.tick)
        .collect();
    assert_eq!(
        ticks.last(),
        Some(&(live - delay)),
        "{ticks:?} with {live} live"
    );
    assert!(
        told.iter()
            .filter_map(|msg| snapshot(msg.clone()))
            .all(|v| v.viewer.is_none())
    );
    let orders = orders_told(&told);
    assert_eq!(orders.len(), 1, "the order, a second late: {orders:?}");
    assert_eq!(orders[0].slot, SlotId(0));
    assert_eq!(
        orders[0].order,
        Order::Move {
            target: Target::Pos(Vec2::from_ints(1000, 1000))
        }
    );
}

/// Players are not told about spectators: a seat hears nothing of one
/// coming or going, in the lobby or the match, and its number counts seats
/// only; spectators are told a fellow left.
#[test]
fn a_seat_is_told_nothing_of_spectators_coming_and_going() {
    let mut opts = realtime(23);
    opts.spectators = Spectators::Open;
    let addr = start_server(opts);
    let mut early = TestClient::connect(addr);
    early.hello(Role::Spectator, None);
    let welcomed = |client: &mut TestClient| {
        client.recv_until(|msg| match msg {
            ServerMsg::Welcome { player_id, .. } => Some(player_id),
            _ => None,
        })
    };
    assert!(welcomed(&mut early).0 > 2, "a watcher is numbered apart");
    early.leave();
    let mut first = TestClient::connect(addr);
    first.hello(Role::Bot, None);
    assert_eq!(welcomed(&mut first), PlayerId(1), "the first seat is one");
    // A seat's own pick is told back to it as the lobby; reading to it flushes what it was
    // told on joining, and the next pick or readiness marks the end of what a watcher's
    // coming and going could have told it.
    first.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });
    first.collect_until(|msg| seat_zero(msg).is_some_and(|seat| seat.hero.is_some()));
    let mut lobby_watcher = TestClient::connect(addr);
    lobby_watcher.hello(Role::Spectator, None);
    welcomed(&mut lobby_watcher);
    lobby_watcher.leave();
    first.send(&ClientMsg::SetReady(true));
    let told = first.collect_until(|msg| seat_zero(msg).is_some_and(|seat| seat.ready));
    assert_eq!(
        told.len(),
        1,
        "a seat is told nothing of a watcher: {told:?}"
    );

    let mut second = TestClient::connect(addr);
    second.hello(Role::Bot, None);
    assert_eq!(welcomed(&mut second), PlayerId(2));
    second.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });
    second.send(&ClientMsg::SetReady(true));
    first.recv_until(snapshot);
    second.recv_until(snapshot);
    let mut stays = TestClient::connect(addr);
    stays.hello(Role::Spectator, None);
    welcomed(&mut stays);
    let mut leaves = TestClient::connect(addr);
    leaves.hello(Role::Spectator, None);
    let gone = welcomed(&mut leaves);
    leaves.leave();
    let left = |messages: &[ServerMsg]| -> Vec<(PlayerId, Option<SlotId>)> {
        messages
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::ParticipantLeft { player_id, slot } => Some((*player_id, *slot)),
                _ => None,
            })
            .collect()
    };
    // The seat's line, said once the watcher is gone, comes after anything the departure
    // queued for the others.
    const AFTER: &str = "the watcher is gone";
    let told_first = first.say_all_and_hear(AFTER);
    let after = |msg: &ServerMsg| matches!(msg, ServerMsg::Heard(heard) if heard.line.body == Body::Text(AFTER.to_owned()));
    assert_eq!(left(&stays.collect_until(after)), [(gone, None)]);
    for told in [told_first, second.collect_until(after)] {
        assert!(left(&told).is_empty(), "{:?}", left(&told));
    }
    second.leave();
    let told = first.say_all_and_hear("and the other seat");
    assert_eq!(
        left(&told),
        [(PlayerId(2), Some(SlotId(1)))],
        "a seat's leaving is told"
    );
}

/// What a lobby state says of the first seat.
fn seat_zero(msg: &ServerMsg) -> Option<&bota_proto::LobbySlot> {
    match msg {
        ServerMsg::LobbyState { slots, .. } => slots.first(),
        _ => None,
    }
}

#[test]
fn an_open_spectator_gets_no_input_settlements_in_full_or_borrowed_views() {
    let mut opts = realtime(79);
    opts.players = 1;
    opts.spectators = Spectators::Open;
    let addr = start_server(opts);
    let (mut player, _) = join_as_bot(addr, "seated");
    let mut watcher = TestClient::connect(addr);
    watcher.hello(Role::Spectator, None);
    assert_eq!(watcher.welcome(), None);
    for (seq, eyes) in [(1, None), (2, Some(SlotId(0)))] {
        watcher.send(&ClientMsg::ViewAs { seat: eyes });
        let perspective = watcher.recv_until(|message| {
            snapshot(message).filter(|view| view.viewer == eyes.map(|_| Team::Radiant))
        });
        assert_eq!(perspective.viewer, eyes.map(|_| Team::Radiant));
        let view = player.recv_until(snapshot);
        player.send(&ClientMsg::Order {
            seq,
            unit: None,
            order: Order::Move {
                target: Target::Pos(Vec2::from_ints(7000, 7000)),
            },
            seen: Some(view.tick),
            queue: false,
        });
        let settled = player.recv_until(|message| {
            snapshot(message).filter(|view| {
                view.order_delays
                    .iter()
                    .any(|delay| delay.settled.is_some_and(|settled| settled.sequence == seq))
            })
        });
        let told = watcher.collect_through_tick(settled.tick + 1);
        let views: Vec<_> = told
            .iter()
            .filter_map(|message| snapshot(message.clone()))
            .filter(|view| view.tick >= settled.tick && view.viewer == eyes.map(|_| Team::Radiant))
            .collect();
        assert!(
            !views.is_empty(),
            "the requested spectator perspective reached the settlement tick"
        );
        assert!(
            views.iter().any(|view| !view.order_delays.is_empty()),
            "measured latency remains public"
        );
        assert!(
            views
                .iter()
                .flat_map(|view| &view.order_delays)
                .all(|delay| delay.settled.is_none()),
            "an open spectator gets no sequence, connection or input snapshot metadata"
        );
        assert!(
            orders_told(&told).is_empty(),
            "open spectators still receive no orders"
        );
    }
}

#[test]
fn delayed_spectator_mid_match_join_and_view_as_rehydrate_neutral_state_without_future_leak() {
    let mut opts = realtime(80);
    opts.mode = bota_proto::TickMode::Lockstep;
    opts.ack_timeout_ticks = 6000;
    opts.neutral_items = true;
    opts.cheats = true;
    opts.spectators = Spectators::Delayed { secs: 1 };
    let delay = bota_core::rules::TICKS_PER_SECOND;
    let addr = start_server(opts);
    let (mut c1, _) = join_as_bot(addr, "alpha");
    let (mut c2, _) = join_as_bot(addr, "beta");

    let step = |c1: &mut TestClient, c2: &mut TestClient| -> u32 {
        let t1 = c1.recv_until(snapshot).tick;
        c1.send(&ClientMsg::Ack { tick: t1 });
        let t2 = c2.recv_until(snapshot).tick;
        c2.send(&ClientMsg::Ack { tick: t2 });
        t1.max(t2)
    };
    let send_cheat = |c: &mut TestClient, seq: u32, cheat: bota_proto::Cheat| {
        c.send(&ClientMsg::Order {
            seq,
            unit: None,
            order: Order::Cheat { cheat },
            seen: None,
            queue: false,
        });
    };

    // Tick 1: StartGame + grant Radiant 6 Madstone.
    let mut tick = step(&mut c1, &mut c2);
    send_cheat(&mut c1, 1, bota_proto::Cheat::StartGame);
    send_cheat(&mut c1, 2, bota_proto::Cheat::Madstone { amount: 6 });
    while tick < 5 {
        tick = step(&mut c1, &mut c2);
    }
    // Tick 5: Radiant crafts Tier 1 neutral item.
    c1.send(&ClientMsg::Order {
        seq: 3,
        unit: None,
        order: Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
        seen: None,
        queue: false,
    });
    // Advance until delayed ticks past tick 5 are almost due, then give Dire 5 Madstone in the
    // LIVE future (at `delay + 8`), which MUST NOT leak to the delayed spectator before that tick!
    while tick < delay + 7 {
        tick = step(&mut c1, &mut c2);
    }
    send_cheat(&mut c2, 1, bota_proto::Cheat::Madstone { amount: 5 });
    let future_dire_tick = step(&mut c1, &mut c2);

    // Delayed spectator joins MID-MATCH (well after Radiant crafted on tick 5).
    let mut watcher = TestClient::connect(addr);
    watcher.hello(Role::Spectator, None);
    assert_eq!(watcher.welcome(), None);

    // Advance 2 ticks so delayed feed delivers a due tick (`tick - delay`, which is AFTER tick 5
    // when Radiant crafted, and BEFORE `future_dire_tick` when Dire got 5 Madstone!).
    step(&mut c1, &mut c2);
    let target = step(&mut c1, &mut c2) - delay;
    let (viewer, events1) = delayed_tick_events(&mut watcher, target);
    assert_eq!(viewer, None);
    assert!(
        events1.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralEquipped { slot, tier, .. }
                if *slot == SlotId(0) && *tier == 1
        )),
        "mid-match delayed spectator must receive Radiant NeutralEquipped catch-up: {events1:?}"
    );
    assert!(
        !events1.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralCrafting(v) if v.slot == SlotId(1) && v.madstone >= 5
        )),
        "delayed spectator must NOT leak Dire's live future Madstone (tick {future_dire_tick}): {events1:?}"
    );

    // Drive lockstep until a delayed snapshot reports that ViewAs took effect.
    watcher.send(&ClientMsg::ViewAs {
        seat: Some(SlotId(0)),
    });
    let events2 = (0..delay)
        .find_map(|_| {
            let target = step(&mut c1, &mut c2) - delay;
            let (viewer, events) = delayed_tick_events(&mut watcher, target);
            (viewer == Some(Team::Radiant)).then_some(events)
        })
        .expect("delayed snapshot switched to Radiant");
    assert!(
        events2.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralEquipped { slot, tier, .. }
                if *slot == SlotId(0) && *tier == 1
        )),
        "delayed spectator ViewAs(Radiant) must re-hydrate Radiant NeutralEquipped: {events2:?}"
    );
}

/// Read the qualifying snapshot's events as well as events from any ticks the writer combined.
fn delayed_tick_events(
    watcher: &mut TestClient,
    target: u32,
) -> (Option<Team>, Vec<bota_proto::EventKind>) {
    let mut messages = watcher.collect_through_tick(target);
    let Some(ServerMsg::Snapshot { view }) = messages.last() else {
        unreachable!("collected through the delayed snapshot");
    };
    let (viewer, tick) = (view.viewer, view.tick);
    messages.extend(
        watcher
            .collect_until(|msg| matches!(msg, ServerMsg::Events { tick: at, .. } if *at == tick)),
    );
    let mut events = Vec::new();
    for message in messages {
        match message {
            ServerMsg::Snapshot { view } => {
                events.extend(
                    view.skipped_ticks
                        .into_iter()
                        .flat_map(|skipped| skipped.events),
                );
            }
            ServerMsg::Events { events: batch, .. } => events.extend(batch),
            _ => {}
        }
    }
    (viewer, events)
}

fn setup_crafted_lockstep_match(key: SeatKey) -> (std::net::SocketAddr, TestClient, TestClient) {
    let mut opts = realtime(81);
    opts.mode = bota_proto::TickMode::Lockstep;
    opts.ack_timeout_ticks = 6000;
    opts.neutral_items = true;
    opts.cheats = true;
    let addr = start_server(opts);

    let mut c1 = TestClient::connect(addr);
    c1.hello(Role::Bot, Some(key));
    assert_eq!(c1.welcome(), Some(SlotId(0)));
    c1.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    });
    c1.send(&ClientMsg::SetReady(true));
    let (mut c2, _) = join_as_bot(addr, "beta");

    let step = |c1: &mut TestClient, c2: &mut TestClient| {
        let t1 = c1.recv_until(snapshot).tick;
        c1.send(&ClientMsg::Ack { tick: t1 });
        let t2 = c2.recv_until(snapshot).tick;
        c2.send(&ClientMsg::Ack { tick: t2 });
    };
    step(&mut c1, &mut c2);
    for (seq, cheat) in [
        (1, bota_proto::Cheat::StartGame),
        (2, bota_proto::Cheat::Madstone { amount: 6 }),
    ] {
        c1.send(&ClientMsg::Order {
            seq,
            unit: None,
            order: Order::Cheat { cheat },
            seen: None,
            queue: false,
        });
    }
    c2.send(&ClientMsg::Order {
        seq: 1,
        unit: None,
        order: Order::Cheat {
            cheat: bota_proto::Cheat::Madstone { amount: 6 },
        },
        seen: None,
        queue: false,
    });
    for _ in 0..4 {
        step(&mut c1, &mut c2);
    }
    c1.send(&ClientMsg::Order {
        seq: 3,
        unit: None,
        order: Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
        seen: None,
        queue: false,
    });
    step(&mut c1, &mut c2);
    step(&mut c1, &mut c2);
    (addr, c1, c2)
}

#[test]
fn reconnecting_seat_receives_own_neutral_catchup_once_without_cross_team_leak() {
    let key = SeatKey([91; 32]);
    let (addr, c1, mut c2) = setup_crafted_lockstep_match(key);

    c1.leave();
    let mut rejoined = TestClient::connect(addr);
    rejoined.hello(Role::Bot, Some(key));
    assert_eq!(rejoined.welcome(), Some(SlotId(0)));

    let mut dire_messages = collect_and_ack_snapshot(&mut c2);

    let r_tick1 = rejoined.recv_until(snapshot).tick;
    let events1 = rejoined.recv_until(|msg| match msg {
        ServerMsg::Events { tick, events } if tick == r_tick1 => Some(events),
        _ => None,
    });
    rejoined.send(&ClientMsg::Ack { tick: r_tick1 });
    assert!(
        events1.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralCrafting(v) if v.slot == SlotId(0) && v.crafted_tier == 1
        )),
        "rejoined seat must receive own NeutralCrafting on first tick: {events1:?}"
    );
    assert!(
        events1.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralEquipped { slot, tier, .. } if *slot == SlotId(0) && *tier == 1
        )),
        "rejoined seat must receive own NeutralEquipped on first tick: {events1:?}"
    );
    assert!(
        !events1.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralCrafting(v) if v.slot == SlotId(1)
        )),
        "rejoined Radiant seat must receive no Dire NeutralCrafting: {events1:?}"
    );

    // Second tick after reconnect: needs_neutral_sync was cleared, so catch-up is NOT re-sent!
    dire_messages.extend(collect_and_ack_snapshot(&mut c2));
    let r_tick2 = rejoined.recv_until(snapshot).tick;
    let events2 = rejoined.recv_until(|msg| match msg {
        ServerMsg::Events { tick, events } if tick == r_tick2 => Some(events),
        _ => None,
    });
    assert!(
        !events2.iter().any(|e| matches!(
            e,
            bota_proto::EventKind::NeutralCrafting(_)
                | bota_proto::EventKind::NeutralEquipped { .. }
        )),
        "needs_neutral_sync must clear after first tick: {events2:?}"
    );
    dire_messages.extend(
        c2.collect_until(|msg| matches!(msg, ServerMsg::Events { tick, .. } if *tick >= r_tick2)),
    );
    assert_no_radiant_neutral_catchup(dire_messages);
}

fn assert_no_radiant_neutral_catchup(dire_messages: Vec<ServerMsg>) {
    // The heroes never see each other, so Dire receives no NeutralEquipped through vision either.
    for msg in dire_messages {
        if let ServerMsg::Events { tick, events } = msg {
            assert!(
                !events.iter().any(|e| matches!(
                    e,
                    bota_proto::EventKind::NeutralCrafting(v) if v.slot == SlotId(0)
                ) || matches!(
                    e,
                    bota_proto::EventKind::NeutralEquipped { slot, .. } if *slot == SlotId(0)
                )),
                "Dire seat must never receive Radiant neutral catch-up at tick {tick}: {events:?}"
            );
        }
    }
}

fn collect_and_ack_snapshot(client: &mut TestClient) -> Vec<ServerMsg> {
    let messages = client.collect_until(|msg| matches!(msg, ServerMsg::Snapshot { .. }));
    let Some(ServerMsg::Snapshot { view }) = messages.last() else {
        unreachable!("collected through the next snapshot");
    };
    client.send(&ClientMsg::Ack { tick: view.tick });
    messages
}

/// A delay is told in seconds of game time, as Dota's `tv_delay`: the ticks it holds back do not
/// depend on the pace the match is played at, and the longest delay is taken at any pace.
#[test]
fn a_spectator_delay_is_game_time_whatever_the_pace() {
    let delayed = |secs| Spectators::Delayed { secs };
    assert_eq!(delayed(120).delay_ticks(), Some(3_600));
    for tick_rate in [10, 30, 120, 1_000] {
        let mut opts = realtime(90);
        opts.tick_rate = tick_rate;
        opts.spectators = delayed(600);
        assert_eq!(
            crate::game_loop::check_opts(&opts),
            Ok(()),
            "the longest delay at {tick_rate} ticks a second"
        );
    }
}

#[test]
fn a_spectator_delay_out_of_bounds_is_refused_with_the_options() {
    for secs in [0, 601, u32::MAX] {
        let mut opts = realtime(91);
        opts.spectators = Spectators::Delayed { secs };
        assert_eq!(
            crate::game_loop::check_opts(&opts),
            Err(format!(
                "spectators delayed={secs}: a delay is 1 to 600 seconds of game time"
            ))
        );
    }
}
