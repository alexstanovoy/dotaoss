//! Deterministic host tests migrating `spectators`, `chat`, and `versions` onto `MemoryHost`.

use std::time::Duration;

use dotaoss_core::{DOTA_ID, rules};
use dotaoss_proto::{
    Audience, Body, ClientMsg, DraftAction, EntityId, GameSpan, Heard, HeroId, Line, MatchAction,
    Order, Ping, PingAt, PingKind, RejectReason, ReplayRecord, Role, RulePreset, SayRefusal,
    SeatKey, ServerMsg, SlotId, SlotOrder, Speaker, Team, Vec2,
};
use dotaoss_testkit::host::{
    ChatOpts, MemoryHost, OrderDelay, ReservedSeat, SeatChat, Spectators, VersionSource,
    drain_replies, send_msg,
};

use crate::{
    KEYS, assert_refused, connect_and_hello, decode_replay_records, join_bot, last_snapshot,
    make_lockstep, move_order_seen, opts, reserved_opts, say, start_lockstep_match, step_lockstep,
};

fn orders_in(msgs: &[ServerMsg]) -> Vec<SlotOrder> {
    msgs.iter()
        .filter_map(|m| match m {
            ServerMsg::Orders { orders, .. } => Some(orders.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn heard_in(msgs: &[ServerMsg]) -> Vec<Heard> {
    msgs.iter()
        .filter_map(|m| match m {
            ServerMsg::Heard(h) => Some(h.clone()),
            _ => None,
        })
        .collect()
}

fn texts_of(lines: &[Heard]) -> Vec<&str> {
    lines
        .iter()
        .map(|h| match &h.line.body {
            Body::Text(s) => s.as_str(),
            Body::Ping(_) => "(ping)",
            Body::Call(_) => "(call)",
        })
        .collect()
}

#[test]
fn spectators_open_keyed_delayed_privacy_and_mid_match_neutral_rehydration() {
    // 1. Keyless spectator refused when Spectators::Off; Open borrows fog without orders or settlements.
    let mut off = MemoryHost::new(opts(301)).expect("off");
    for key in [None, Some(SeatKey([5; 32]))] {
        let w = connect_and_hello(&mut off, Role::Spectator, "w", key);
        assert_refused(&mut off, w, RejectReason::NotAdmitted);
        off.disconnect(w);
    }

    let mut o = make_lockstep(opts(302));
    o.spectators = Spectators::Open;
    o.order_delays = vec![OrderDelay { base: 1, jitter: 0 }; 2];
    let mut host = MemoryHost::new(o).expect("open host");

    // Early spectator numbered apart; seats hear nothing of spectators coming/going.
    let early = connect_and_hello(&mut host, Role::Spectator, "early", None);
    let early_id = drain_replies(&mut host, early)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::Welcome { player_id, .. } => Some(player_id),
            _ => None,
        })
        .expect("early welcome");
    assert!(early_id.0 > 2);
    host.rst(early);

    let (p0, _, k0) = join_bot(&mut host, "a", None, HeroId::SHADOW_FIEND, true);
    let (p1, _, _) = join_bot(&mut host, "b", None, HeroId::SHADOW_FIEND, true);
    let open = connect_and_hello(&mut host, Role::Spectator, "open", None);
    let keyed = connect_and_hello(&mut host, Role::Spectator, "keyed", Some(k0));
    let _ = drain_replies(&mut host, open);
    let _ = drain_replies(&mut host, keyed);

    let _ = start_lockstep_match(&mut host, &[p0, p1]);
    let open_t1 = drain_replies(&mut host, open);
    assert_eq!(last_snapshot(&open_t1).expect("open t1").viewer, None);

    // Open spectator switches ViewAs to Dire (slot 1): gets Dire fog, ZERO orders, ZERO settlements.
    send_msg(
        &mut host,
        open,
        &ClientMsg::ViewAs {
            seat: Some(SlotId(1)),
        },
    );
    // Keyed spectator tries ViewAs to Dire: ignored, stays locked to Radiant + receives slot 0 orders.
    send_msg(
        &mut host,
        keyed,
        &ClientMsg::ViewAs {
            seat: Some(SlotId(1)),
        },
    );
    send_msg(&mut host, p0, &move_order_seen(1, 15000, 15000, Some(1)));
    send_msg(&mut host, p1, &move_order_seen(2, 16000, 16000, Some(1)));
    let step2 = step_lockstep(&mut host, &[p0, p1], 1);
    let step3 = step_lockstep(&mut host, &[p0, p1], 2);

    // Prove seated peers DO observe order settlement metadata when `seen: Some(tick)` is supplied.
    let seat1_saw_settlement = step2[1].iter().chain(&step3[1]).any(|m| {
        matches!(m, ServerMsg::Tick(rec) if rec.view.order_delays.iter().any(|d| d.settled.is_some()))
    });
    assert!(
        seat1_saw_settlement,
        "seated peer p1 must observe settlement metadata after delayed order with seen: Some(1)"
    );

    let open_msgs = drain_replies(&mut host, open);
    let keyed_msgs = drain_replies(&mut host, keyed);
    assert_eq!(
        last_snapshot(&open_msgs).expect("open snap").viewer,
        Some(Team::Dire)
    );
    assert!(
        orders_in(&open_msgs).is_empty(),
        "open spectator gets no orders"
    );
    assert!(
        open_msgs.iter().all(|m| match m {
            ServerMsg::Tick(rec) => rec.view.order_delays.iter().all(|d| d.settled.is_none()),
            ServerMsg::Spectate(full) => full.view.order_delays.iter().all(|d| d.settled.is_none()),
            _ => true,
        }),
        "open spectator gets no settlement metadata even while seat 1 observes one"
    );
    assert_eq!(
        last_snapshot(&keyed_msgs).expect("keyed snap").viewer,
        Some(Team::Radiant)
    );
    let k_orders = orders_in(&keyed_msgs);
    assert!(!k_orders.is_empty());
    assert!(k_orders.iter().all(|o| o.slot == SlotId(0)));

    // Leaving spectator tells fellow spectator, NEVER tells players.
    host.rst(keyed);
    let _ = step_lockstep(&mut host, &[p0, p1], 3);
    assert!(
        drain_replies(&mut host, open)
            .iter()
            .any(|m| matches!(m, ServerMsg::ParticipantLeft { slot: None, .. }))
    );
    assert!(
        !drain_replies(&mut host, p0)
            .iter()
            .any(|m| matches!(m, ServerMsg::ParticipantLeft { .. }))
    );

    // 2. Delayed spectator (1s = 30 ticks): mid-match join + neutral rehydration without future leak.
    let delay = rules::TICKS_PER_SECOND;
    let mut d_opts = make_lockstep(opts(303));
    d_opts.neutral_items = true;
    d_opts.cheats = true;
    d_opts.spectators = Spectators::Delayed { secs: 1 };
    let mut dh = MemoryHost::new(d_opts).expect("dh");
    let (r, _, _) = join_bot(&mut dh, "r", None, HeroId::SHADOW_FIEND, true);
    let (d, _, _) = join_bot(&mut dh, "d", None, HeroId::SHADOW_FIEND, true);
    let _ = start_lockstep_match(&mut dh, &[r, d]);

    for (seq, cheat) in [
        (1, dotaoss_proto::Cheat::StartGame),
        (2, dotaoss_proto::Cheat::Madstone { amount: 6 }),
    ] {
        send_msg(
            &mut dh,
            r,
            &ClientMsg::Order {
                seq,
                unit: None,
                order: Order::Cheat { cheat },
                seen: None,
                queue: false,
            },
        );
    }
    for tick in 1..5u32 {
        step_lockstep(&mut dh, &[r, d], tick);
    }
    send_msg(
        &mut dh,
        r,
        &ClientMsg::Order {
            seq: 3,
            unit: None,
            order: Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            },
            seen: None,
            queue: false,
        },
    );
    for tick in 5..(delay + 7) {
        step_lockstep(&mut dh, &[r, d], tick);
    }
    // Live future Dire Madstone at delay + 8 MUST NOT leak to delayed spectator!
    send_msg(
        &mut dh,
        d,
        &ClientMsg::Order {
            seq: 1,
            unit: None,
            order: Order::Cheat {
                cheat: dotaoss_proto::Cheat::Madstone { amount: 5 },
            },
            seen: None,
            queue: false,
        },
    );
    step_lockstep(&mut dh, &[r, d], delay + 7);

    let late = connect_and_hello(&mut dh, Role::Spectator, "late", None);
    let _ = drain_replies(&mut dh, late);
    step_lockstep(&mut dh, &[r, d], delay + 8);
    step_lockstep(&mut dh, &[r, d], delay + 9);
    let late_msgs = drain_replies(&mut dh, late);
    let snap = last_snapshot(&late_msgs).expect("delayed snap");
    assert_eq!(snap.viewer, None);
    let rad_hero = snap.player(SlotId(0)).and_then(|p| p.unit).expect("hero");
    assert!(snap.unit(rad_hero).expect("u").neutral.is_some());
    assert!(
        snap.players.iter().all(|p| p.neutral_offer.is_none()),
        "open delayed spectator never sees private neutral offers"
    );
}

#[test]
fn chat_routing_utf8_refusals_rate_limit_pings_replay_and_determinism() {
    const TEAM_TEXT: &str = "мид мой, 下路 来 한국어 👍";
    const ALL_TEXT: &str = "gg wp — ありがとう";
    const LOBBY_TEXT: &str = "glhf ✌";
    const SPEC_TEXT: &str = "смотрю";

    // 1. Full chat routing + UTF-8 + bidi refusal + in-memory replay recording.
    let mut o = make_lockstep(reserved_opts(304));
    o.spectators = Spectators::Open;
    o.empty_after = Some(Duration::ZERO);
    let mut host = MemoryHost::new_recorded(o).expect("recorded host");

    let r = connect_and_hello(&mut host, Role::Bot, "r", Some(KEYS[0]));
    let d = connect_and_hello(&mut host, Role::Bot, "d", Some(KEYS[1]));
    let keyed = connect_and_hello(&mut host, Role::Spectator, "k", Some(KEYS[0]));
    let open = connect_and_hello(&mut host, Role::Spectator, "o", None);
    for p in [r, d, keyed, open] {
        let _ = drain_replies(&mut host, p);
    }
    send_msg(&mut host, r, &say(Audience::All, LOBBY_TEXT));
    for p in [r, d] {
        send_msg(
            &mut host,
            p,
            &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
        );
        send_msg(&mut host, p, &ClientMsg::Draft(DraftAction::SetReady(true)));
    }
    let _ = start_lockstep_match(&mut host, &[r, d]);
    let _ = drain_replies(&mut host, keyed);
    let _ = drain_replies(&mut host, open);
    send_msg(
        &mut host,
        open,
        &ClientMsg::ViewAs {
            seat: Some(SlotId(1)),
        },
    );

    send_msg(&mut host, r, &say(Audience::Team, TEAM_TEXT));
    send_msg(&mut host, r, &say(Audience::Team, "a\u{202E}b"));
    send_msg(&mut host, d, &say(Audience::All, ALL_TEXT));
    send_msg(&mut host, open, &say(Audience::Spectators, SPEC_TEXT));

    let r_msgs = drain_replies(&mut host, r);
    let d_msgs = drain_replies(&mut host, d);
    let k_msgs = drain_replies(&mut host, keyed);
    let o_msgs = drain_replies(&mut host, open);

    assert_eq!(texts_of(&heard_in(&r_msgs)), [TEAM_TEXT, ALL_TEXT]);
    assert!(r_msgs.contains(&ServerMsg::SayRefused {
        reason: SayRefusal::Unfit
    }));
    assert_eq!(texts_of(&heard_in(&d_msgs)), [ALL_TEXT]);
    assert_eq!(
        texts_of(&heard_in(&k_msgs)),
        [TEAM_TEXT, ALL_TEXT, SPEC_TEXT]
    );
    assert_eq!(texts_of(&heard_in(&o_msgs)), [ALL_TEXT, SPEC_TEXT]);
    assert_eq!(heard_in(&k_msgs)[0].from, Speaker::Seat(SlotId(0)));

    for p in [r, d, keyed, open] {
        host.rst(p);
    }
    assert!(host.advance(Duration::ZERO).expect("end").is_some());
    let buffers = host.take_replay().expect("replay buffers");
    let kept: Vec<Heard> = decode_replay_records(&buffers.replay)
        .into_iter()
        .filter_map(|rec| match rec {
            ReplayRecord::Heard(h) => Some(h),
            _ => None,
        })
        .collect();
    assert_eq!(texts_of(&kept), [LOBBY_TEXT, TEAM_TEXT, ALL_TEXT]);
    assert_eq!(kept[0].tick, None);

    // 2. SeatChat modes + deterministic rate limit (5 burst then 1/s on MonoTime).
    for (seats, refused_to) in [
        (SeatChat::All, Audience::Spectators),
        (SeatChat::Team, Audience::All),
        (SeatChat::Off, Audience::Team),
        (SeatChat::Pings, Audience::Team),
    ] {
        let mut co = make_lockstep(opts(305));
        co.chat = ChatOpts {
            seats,
            ..ChatOpts::DEFAULT
        };
        let mut ch = MemoryHost::new(co).expect("ch");
        let (s, _, _) = join_bot(&mut ch, "s", None, HeroId::SHADOW_FIEND, true);
        let (l, _, _) = join_bot(&mut ch, "l", None, HeroId::SHADOW_FIEND, true);
        let _ = start_lockstep_match(&mut ch, &[s, l]);

        let allowed = match seats {
            SeatChat::All => Some(Audience::All),
            SeatChat::Team => Some(Audience::Team),
            SeatChat::Off | SeatChat::Pings => None,
        };
        send_msg(&mut ch, s, &say(refused_to, "nope"));
        send_msg(&mut ch, s, &say(Audience::Team, "two\nlines"));
        for i in 0..4 {
            send_msg(
                &mut ch,
                s,
                &say(allowed.unwrap_or(Audience::Team), &format!("m{i}")),
            );
        }
        let s_msgs = drain_replies(&mut ch, s);
        let refusals: Vec<SayRefusal> = s_msgs
            .iter()
            .filter_map(|m| match m {
                ServerMsg::SayRefused { reason } => Some(match *reason {
                    SayRefusal::TooFast { retry_in } => {
                        assert!((1..=1000).contains(&retry_in.millis()));
                        SayRefusal::TooFast {
                            retry_in: GameSpan::ZERO,
                        }
                    }
                    other => other,
                }),
                _ => None,
            })
            .collect();
        let expected = match allowed {
            Some(_) => vec![
                SayRefusal::NotAllowed,
                SayRefusal::Unfit,
                SayRefusal::TooFast {
                    retry_in: GameSpan::ZERO,
                },
            ],
            None => vec![
                SayRefusal::NotAllowed,
                SayRefusal::NotAllowed,
                SayRefusal::NotAllowed,
                SayRefusal::NotAllowed,
                SayRefusal::NotAllowed,
                SayRefusal::TooFast {
                    retry_in: GameSpan::ZERO,
                },
            ],
        };
        assert_eq!(refusals, expected, "{seats}");

        // After advancing 30 simulation ticks (1s game time), seat text rate refills!
        for tick in 1..=30u32 {
            step_lockstep(&mut ch, &[s, l], tick);
        }
        if let Some(aud) = allowed {
            send_msg(&mut ch, s, &say(aud, "after_1s"));
            assert_eq!(
                texts_of(&heard_in(&drain_replies(&mut ch, s))),
                ["after_1s"]
            );
        }
    }

    // 3. Tactical pings: team-only, replay_team toggle, simulation handles recorded.
    for replay_team in [true, false] {
        let mut po = make_lockstep(reserved_opts(306));
        po.spectators = Spectators::Open;
        po.empty_after = Some(Duration::ZERO);
        po.chat.seats = SeatChat::Pings;
        po.chat.replay_team = replay_team;
        let mut ph = MemoryHost::new_recorded(po).expect("ph");
        let (r, _, _) = join_bot(&mut ph, "r", Some(KEYS[0]), HeroId::SHADOW_FIEND, true);
        let (d, _, _) = join_bot(&mut ph, "d", Some(KEYS[1]), HeroId::SHADOW_FIEND, true);
        let opening = start_lockstep_match(&mut ph, &[r, d]);
        let hero = last_snapshot(&opening[0]).expect("t1").players[0]
            .unit
            .expect("hero");

        send_msg(
            &mut ph,
            r,
            &ClientMsg::Say(Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Regular,
                    at: PingAt::Spot(Vec2::from_ints(9000, 9000)),
                }),
            }),
        );
        send_msg(
            &mut ph,
            r,
            &ClientMsg::Say(Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Danger,
                    at: PingAt::Unit(hero),
                }),
            }),
        );
        send_msg(
            &mut ph,
            r,
            &ClientMsg::Say(Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Danger,
                    at: PingAt::Unit(EntityId::new(999_999, 0)),
                }),
            }),
        );
        let r_msgs = drain_replies(&mut ph, r);
        assert_eq!(heard_in(&r_msgs).len(), 2);
        assert!(heard_in(&drain_replies(&mut ph, d)).is_empty());

        ph.rst(r);
        ph.rst(d);
        assert!(ph.advance(Duration::ZERO).expect("end").is_some());
        let replay_pings: Vec<Heard> =
            decode_replay_records(&ph.take_replay().expect("bufs").replay)
                .into_iter()
                .filter_map(|rec| match rec {
                    ReplayRecord::Heard(h) if matches!(h.line.body, Body::Ping(_)) => Some(h),
                    _ => None,
                })
                .collect();
        if replay_team {
            assert_eq!(replay_pings.len(), 2);
            let Body::Ping(Ping {
                at: PingAt::Unit(named),
                ..
            }) = replay_pings[1].line.body
            else {
                panic!("expected unit ping");
            };
            assert_ne!(named.generation(), 0);
        } else {
            assert!(replay_pings.is_empty());
        }
    }

    // 4. Match flooded with chat is byte-for-byte identical to quiet match.
    let run_ticks = |chatty: bool| {
        let mut o = make_lockstep(opts(307));
        o.dummy_seat = true;
        let mut h = MemoryHost::new(o).expect("h");
        let (s, _, _) = join_bot(&mut h, "solo", None, HeroId::SHADOW_FIEND, true);
        let mut snaps = Vec::new();
        let open = start_lockstep_match(&mut h, &[s]).pop().expect("open");
        snaps.push(last_snapshot(&open).expect("t1").clone());
        for tick in 1..=30u32 {
            if chatty {
                send_msg(&mut h, s, &say(Audience::All, &format!("тик {tick} 🎉")));
            }
            let msgs = step_lockstep(&mut h, &[s], tick).pop().expect("step");
            snaps.push(last_snapshot(&msgs).expect("snap").clone());
        }
        snaps
    };
    assert_eq!(run_ticks(false), run_ticks(true));

    // 5. Delayed open spectator never leaks team chat even after ViewAs and delay expiry.
    let delay = rules::TICKS_PER_SECOND;
    let mut do_opts = make_lockstep(reserved_opts(308));
    do_opts.spectators = Spectators::Delayed { secs: 1 };
    let mut dh = MemoryHost::new(do_opts).expect("dh");
    let (r, _, _) = join_bot(&mut dh, "r", Some(KEYS[0]), HeroId::SHADOW_FIEND, true);
    let (d, _, _) = join_bot(&mut dh, "d", Some(KEYS[1]), HeroId::SHADOW_FIEND, true);
    let open = connect_and_hello(&mut dh, Role::Spectator, "open", None);
    let _ = drain_replies(&mut dh, open);
    let _ = start_lockstep_match(&mut dh, &[r, d]);
    send_msg(
        &mut dh,
        open,
        &ClientMsg::ViewAs {
            seat: Some(SlotId(0)),
        },
    );
    send_msg(&mut dh, r, &say(Audience::Team, TEAM_TEXT));
    send_msg(&mut dh, r, &say(Audience::All, ALL_TEXT));
    let _ = drain_replies(&mut dh, r);
    // Early: neither all-chat nor team-chat reached delayed spectator.
    let early_texts = texts_of(&heard_in(&drain_replies(&mut dh, open)))
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    assert!(early_texts.is_empty());

    for tick in 1..=(delay + 2) {
        step_lockstep(&mut dh, &[r, d], tick);
    }
    let late = heard_in(&drain_replies(&mut dh, open));
    assert!(texts_of(&late).contains(&ALL_TEXT));
    assert!(!texts_of(&late).contains(&TEAM_TEXT));
}

#[test]
fn versions_structured_fixed_invalid_human_and_replay_recorded() {
    // 1. Structured bot version in SeatIdentity + late spectator + in-memory replay.
    let mut o = make_lockstep(opts(309));
    o.players = 1;
    o.map = DOTA_ID;
    o.rules = RulePreset::SoloMid;
    o.spectators = Spectators::Open;
    o.empty_after = Some(Duration::ZERO);
    let mut host = MemoryHost::new_recorded(o).expect("host");

    let bot = host.connect().expect("bot");
    {
        let pipe = host.pipe_mut(bot).expect("pipe");
        pipe.queue_preamble(dotaoss_core::BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello_with_agent(
            Role::Bot,
            "engine",
            None,
            Some("v1.0.0 (buster)".into()),
        ))
        .expect("hello");
    }
    host.pump_all(bot);
    let bot_msgs = drain_replies(&mut host, bot);
    let identity = bot_msgs
        .iter()
        .find_map(|m| match m {
            ServerMsg::SeatIdentity(id) => Some(id.clone()),
            _ => None,
        })
        .expect("SeatIdentity");
    assert_eq!(identity.name, "engine");
    assert_eq!(identity.version.as_deref(), Some("v1.0.0 (buster)"));

    send_msg(
        &mut host,
        bot,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(
        &mut host,
        bot,
        &ClientMsg::Draft(DraftAction::SetReady(true)),
    );
    let _ = start_lockstep_match(&mut host, &[bot]);

    let watcher = connect_and_hello(&mut host, Role::Spectator, "w", None);
    let w_id = drain_replies(&mut host, watcher)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::SeatIdentity(id) => Some(id),
            _ => None,
        })
        .expect("watcher SeatIdentity");
    assert_eq!(w_id, identity);

    send_msg(&mut host, bot, &ClientMsg::Match(MatchAction::Leave));
    host.rst(bot);
    host.rst(watcher);
    assert!(host.advance(Duration::ZERO).expect("end").is_some());
    let recorded = decode_replay_records(&host.take_replay().expect("bufs").replay)
        .into_iter()
        .find_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::SeatIdentity(id)) => Some(id),
            _ => None,
        });
    assert_eq!(recorded, Some(identity));

    // 2. Service VersionSource::Fixed overrides any claimed version/name.
    let key = SeatKey([79; 32]);
    let mut fo = opts(310);
    fo.players = 1;
    fo.reserved = vec![ReservedSeat {
        key,
        name: "engine".into(),
        team: Team::Radiant,
        kind: Some(Role::Bot),
        version: VersionSource::Fixed(Some("v1 (official)".into())),
    }];
    let mut fh = MemoryHost::new(fo).expect("fh");
    let fp = fh.connect().expect("fp");
    {
        let pipe = fh.pipe_mut(fp).expect("pipe");
        pipe.queue_preamble(dotaoss_core::BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello_with_agent(
            Role::Bot,
            "spoofed",
            Some(key),
            Some("bad\nclaim".into()),
        ))
        .expect("hello");
    }
    fh.pump_all(fp);
    let fid = drain_replies(&mut fh, fp)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::SeatIdentity(id) => Some(id),
            _ => None,
        })
        .expect("fixed SeatIdentity");
    assert_eq!(fid.name, "engine");
    assert_eq!(fid.version.as_deref(), Some("v1 (official)"));

    // 3. Invalid bot versions -> RejectReason::BadVersion; human version -> VersionNotAllowed.
    for bad in ["", " v1", "v1 ", "v1\nline", "v1\u{200b}"] {
        let mut bh = MemoryHost::new(opts(311)).expect("bh");
        let p = bh.connect().expect("p");
        {
            let pipe = bh.pipe_mut(p).expect("pipe");
            pipe.queue_preamble(dotaoss_core::BUILD_ID);
            pipe.queue_msg(&ClientMsg::hello_with_agent(
                Role::Bot,
                "engine",
                None,
                Some(bad.into()),
            ))
            .expect("hello");
        }
        bh.pump_all(p);
        assert_refused(&mut bh, p, RejectReason::BadVersion);
    }
    let mut hh = MemoryHost::new(opts(312)).expect("hh");
    let hp = hh.connect().expect("hp");
    {
        let pipe = hh.pipe_mut(hp).expect("pipe");
        pipe.queue_preamble(dotaoss_core::BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello_with_agent(
            Role::Player,
            "person",
            None,
            Some("v1".into()),
        ))
        .expect("hello");
    }
    hh.pump_all(hp);
    assert_refused(&mut hh, hp, RejectReason::VersionNotAllowed);
}
