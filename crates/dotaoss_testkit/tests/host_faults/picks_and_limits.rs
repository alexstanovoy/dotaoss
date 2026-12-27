//! Deterministic host tests migrating `picks`, `pick_clock`, `limits`, and `inbound_roles`
//! onto `MemoryHost` + `MonoTime` (zero sockets, zero sleeps).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use dotaoss_core::{DOTA_ID, rules};
use dotaoss_proto::{
    Audience, Body, ClientMsg, DraftAction, HeroId, PickPhase, RejectReason, Role, RulePreset,
    ServerMsg, SlotId, Tick,
};
use dotaoss_testkit::host::{
    LOBBY_BROADCAST_INTERVAL, MAX_QUEUED_CLIENT_MESSAGES, MAX_QUEUED_MESSAGES_PER_PEER,
    MAX_WATCHERS_PER_GROUP, MemoryHost, Spectators, drain_replies, extract_welcome, send_msg,
};

use crate::{
    REFEREE, TICK, assert_refused, connect_and_hello, hello_from, join_bot, last_snapshot,
    make_lockstep, move_order, opts, reserved_opts, say, start_lockstep_match, step_lockstep,
};

#[test]
fn lobby_pick_clock_late_gold_tactical_forced_pool_and_name_truncation() {
    // 1. Late pick loses exact 2g/s on virtual MonoTime; countdown survives reconnect.
    let mut o = opts(401);
    o.pick_time = Duration::from_secs(2);
    o.pick_penalty_time = Duration::from_secs(10);
    let mut host = MemoryHost::new(o).expect("host");

    let punctual = connect_and_hello(&mut host, Role::Player, "p", None);
    let tardy = connect_and_hello(&mut host, Role::Player, "t", None);
    assert!(host.advance(Duration::ZERO).expect("start clock").is_none());
    let _ = drain_replies(&mut host, punctual);
    let _ = drain_replies(&mut host, tardy);

    send_msg(
        &mut host,
        punctual,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(
        &mut host,
        punctual,
        &ClientMsg::Draft(DraftAction::SetReady(true)),
    );
    assert!(host.advance(Duration::from_secs(1)).expect("1s").is_none());

    // Reconnect tardy after 1s and flush throttle interval: verify countdown kept ticking (~950 ms left).
    host.rst(tardy);
    let tardy2 = connect_and_hello(&mut host, Role::Player, "t2", None);
    assert!(
        host.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("flush lobby")
            .is_none()
    );
    let left_ms = drain_replies(&mut host, tardy2)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::LobbyState { pick, .. } => match *pick {
                PickPhase::Selecting { left } => Some(left.millis()),
                _ => None,
            },
            _ => None,
        })
        .expect("Selecting countdown");
    assert!(left_ms <= 1_000 && left_ms > 0, "left_ms={left_ms}");

    // Advance remaining selection (950 ms) -> enters Late, then 3s into late penalty -> exact 6 gold lost.
    assert!(
        host.advance(Duration::from_secs(1) - LOBBY_BROADCAST_INTERVAL)
            .expect("late")
            .is_none()
    );
    assert!(
        host.advance(Duration::from_secs(3))
            .expect("3s late")
            .is_none()
    );
    send_msg(
        &mut host,
        tardy2,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(
        &mut host,
        tardy2,
        &ClientMsg::Draft(DraftAction::SetReady(true)),
    );
    assert!(host.advance(Duration::ZERO).expect("start").is_none());
    assert!(host.advance(TICK).expect("tick 1").is_none());

    let p_gold = last_snapshot(&drain_replies(&mut host, punctual))
        .expect("p snap")
        .players
        .iter()
        .find_map(|p| p.gold());
    let t_gold = last_snapshot(&drain_replies(&mut host, tardy2))
        .expect("t snap")
        .players
        .iter()
        .find_map(|p| p.gold());
    assert_eq!(p_gold, Some(rules::STARTING_GOLD));
    assert_eq!(t_gold, Some(rules::STARTING_GOLD - 6));

    // 2. Two bots skip tactical phase; human seat waits out exact tactical_time.
    let mut bot_opts = opts(402);
    bot_opts.tactical_time = Duration::from_secs(3_600);
    let mut bh = MemoryHost::new(bot_opts).expect("bh");
    let b0 = connect_and_hello(&mut bh, Role::Bot, "b0", None);
    let b1 = connect_and_hello(&mut bh, Role::Bot, "b1", None);
    for b in [b0, b1] {
        send_msg(
            &mut bh,
            b,
            &ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
        );
        send_msg(&mut bh, b, &ClientMsg::Draft(DraftAction::SetReady(true)));
    }
    assert!(bh.advance(Duration::ZERO).expect("bot start").is_none());
    assert!(
        drain_replies(&mut bh, b0)
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. })),
        "bots skip tactical phase immediately"
    );

    let mut hum_opts = opts(403);
    hum_opts.tactical_time = Duration::from_secs(2);
    let mut hh = MemoryHost::new(hum_opts).expect("hh");
    let h0 = connect_and_hello(&mut hh, Role::Player, "h0", None);
    let h1 = connect_and_hello(&mut hh, Role::Bot, "h1", None);
    for p in [h0, h1] {
        send_msg(
            &mut hh,
            p,
            &ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
        );
        send_msg(&mut hh, p, &ClientMsg::Draft(DraftAction::SetReady(true)));
    }
    assert!(
        hh.advance(Duration::ZERO)
            .expect("enter tactical")
            .is_none()
    );
    assert!(
        hh.advance(Duration::from_secs(1))
            .expect("mid tactical")
            .is_none()
    );
    let mid = drain_replies(&mut hh, h0);
    assert!(mid.iter().any(|m| matches!(
        m,
        ServerMsg::LobbyState { pick, .. } if matches!(pick.as_ref(), PickPhase::Tactical { .. })
    )));
    assert!(
        !mid.iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );
    assert!(
        hh.advance(Duration::from_secs(1))
            .expect("tactical done")
            .is_none()
    );
    assert!(
        drain_replies(&mut hh, h0)
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );

    // 3. Forced pool of 1 auto-picks & readies every seat; SoloMid default SF on absent deadline.
    let mut f_opts = opts(404);
    f_opts.map = DOTA_ID;
    f_opts.rules = RulePreset::SoloMid;
    f_opts.heroes = Some(vec![HeroId::SHADOW_FIEND]);
    f_opts.same_heroes = true;
    let mut fh = MemoryHost::new(f_opts).expect("fh");
    let f0 = connect_and_hello(&mut fh, Role::Bot, "f0", None);
    let _f1 = connect_and_hello(&mut fh, Role::Bot, "f1", None);
    assert!(fh.advance(Duration::ZERO).expect("forced start").is_none());
    assert!(
        drain_replies(&mut fh, f0)
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );

    // SoloMid absent deadline picks default SF when allowed; Default preset draws from allowed pool.
    let mut s_opts = reserved_opts(405);
    s_opts.rules = RulePreset::SoloMid;
    s_opts.heroes = Some(vec![HeroId::PUDGE, HeroId::SHADOW_FIEND]);
    s_opts.start_after = Some(Duration::from_millis(300));
    let mut sh = MemoryHost::new(s_opts).expect("sh");
    let rf = connect_and_hello(&mut sh, Role::Referee, "ref", Some(REFEREE));
    let _ = drain_replies(&mut sh, rf);
    assert!(
        sh.advance(Duration::from_millis(300))
            .expect("start")
            .is_none()
    );
    let picks = drain_replies(&mut sh, rf)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::MatchStart { info } => Some(info.picks),
            _ => None,
        })
        .expect("MatchStart");
    assert_eq!(
        picks.iter().map(|p| p.hero).collect::<Vec<_>>(),
        [HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND]
    );

    // 4. Long UTF-8 name truncated at whole-character boundary (32 bytes = 10 euro signs).
    let mut nh = MemoryHost::new(opts(406)).expect("nh");
    let np = connect_and_hello(&mut nh, Role::Bot, &"\u{20ac}".repeat(20), None);
    assert!(nh.advance(Duration::ZERO).expect("flush").is_none());
    let shown = drain_replies(&mut nh, np)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => Some(slots[0].name.clone()),
            _ => None,
        })
        .expect("lobby");
    assert_eq!(shown, "\u{20ac}".repeat(10));

    // 5. Duplicate no-op lobby messages emit zero extra LobbyState broadcasts.
    let mut dh = MemoryHost::new(opts(407)).expect("dh");
    let dp = connect_and_hello(&mut dh, Role::Bot, "dup", None);
    let _ = drain_replies(&mut dh, dp);
    assert!(
        dh.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("flush")
            .is_none()
    );
    let _ = drain_replies(&mut dh, dp);
    send_msg(&mut dh, dp, &ClientMsg::Draft(DraftAction::SetReady(false)));
    send_msg(&mut dh, dp, &ClientMsg::Draft(DraftAction::SetReady(false)));
    assert!(
        dh.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("noop")
            .is_none()
    );
    assert!(drain_replies(&mut dh, dp).is_empty());
}

#[test]
fn live_server_lobby_draft_rules_disallowed_taken_finality_seeded_and_unique_draw() {
    // 1. Disallowed hero is never picked; allowed hero succeeds afterward.
    let mut o1 = opts(431);
    o1.heroes = Some(vec![HeroId::SHADOW_FIEND]);
    o1.players = 1;
    o1.same_heroes = false;
    let mut h1 = MemoryHost::new(o1).expect("h1");
    let p0 = connect_and_hello(&mut h1, Role::Bot, "solo", None);
    let _ = drain_replies(&mut h1, p0);
    send_msg(
        &mut h1,
        p0,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
    );
    assert!(
        h1.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("flush")
            .is_none()
    );
    let slot0_after_bad = drain_replies(&mut h1, p0)
        .into_iter()
        .rev()
        .find_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => Some(slots[0].hero),
            _ => None,
        });
    assert!(slot0_after_bad.is_none() || slot0_after_bad == Some(None));
    send_msg(
        &mut h1,
        p0,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    assert!(
        h1.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("flush")
            .is_none()
    );
    let picked = drain_replies(&mut h1, p0)
        .into_iter()
        .rev()
        .find_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => slots[0].hero,
            _ => None,
        });
    assert_eq!(picked, Some(HeroId::SHADOW_FIEND));

    // 2. Taken hero is refused when same_heroes=false and accepted when same_heroes=true.
    for same_heroes in [false, true] {
        let mut o2 = opts(432);
        o2.same_heroes = same_heroes;
        let mut h2 = MemoryHost::new(o2).expect("h2");
        let a = connect_and_hello(&mut h2, Role::Bot, "a", None);
        let b = connect_and_hello(&mut h2, Role::Bot, "b", None);
        let _ = drain_replies(&mut h2, a);
        let _ = drain_replies(&mut h2, b);
        send_msg(
            &mut h2,
            a,
            &ClientMsg::Draft(DraftAction::PickHero(HeroId::LINA)),
        );
        send_msg(
            &mut h2,
            b,
            &ClientMsg::Draft(DraftAction::PickHero(HeroId::LINA)),
        );
        assert!(
            h2.advance(LOBBY_BROADCAST_INTERVAL)
                .expect("flush")
                .is_none()
        );
        let b_hero = drain_replies(&mut h2, b)
            .into_iter()
            .rev()
            .find_map(|m| match m {
                ServerMsg::LobbyState { slots, .. } => Some(slots[1].hero),
                _ => None,
            })
            .expect("lobby state");
        assert_eq!(b_hero, same_heroes.then_some(HeroId::LINA));
    }

    // 3. Pick is final once the seat was ready with it (even after unreadying).
    let mut h3 = MemoryHost::new(opts(433)).expect("h3");
    let a = connect_and_hello(&mut h3, Role::Bot, "a", None);
    let _b = connect_and_hello(&mut h3, Role::Bot, "b", None);
    let _ = drain_replies(&mut h3, a);
    send_msg(
        &mut h3,
        a,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
    );
    send_msg(&mut h3, a, &ClientMsg::Draft(DraftAction::SetReady(true)));
    assert!(
        h3.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("ready")
            .is_none()
    );
    let _ = drain_replies(&mut h3, a);
    send_msg(
        &mut h3,
        a,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(&mut h3, a, &ClientMsg::Draft(DraftAction::SetReady(false)));
    send_msg(
        &mut h3,
        a,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(&mut h3, a, &ClientMsg::Draft(DraftAction::SetReady(true)));
    assert!(
        h3.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("re-ready")
            .is_none()
    );
    let final_hero = drain_replies(&mut h3, a)
        .into_iter()
        .rev()
        .find_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => slots[0].hero,
            _ => None,
        });
    assert_eq!(final_hero, Some(HeroId::PUDGE));

    // 4. Timeout draws the exact same heroes for the same seed.
    let timeout_picks = |seed: u64| {
        let mut o = opts(seed);
        o.same_heroes = false;
        o.pick_time = Duration::from_secs(1);
        o.pick_penalty_time = Duration::from_secs(1);
        let mut host = MemoryHost::new(o).expect("host");
        let p0 = connect_and_hello(&mut host, Role::Bot, "p0", None);
        let _p1 = connect_and_hello(&mut host, Role::Bot, "p1", None);
        let _ = drain_replies(&mut host, p0);
        assert!(host.advance(Duration::ZERO).expect("select").is_none());
        assert!(
            host.advance(Duration::from_secs(1))
                .expect("late")
                .is_none()
        );
        assert!(
            host.advance(Duration::from_secs(1))
                .expect("start")
                .is_none()
        );
        drain_replies(&mut host, p0)
            .into_iter()
            .find_map(|m| match m {
                ServerMsg::MatchStart { info } => Some(
                    info.picks
                        .into_iter()
                        .map(|p| (p.slot, p.hero))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .expect("MatchStart")
    };
    let draw_a = timeout_picks(434);
    let draw_b = timeout_picks(434);
    assert_eq!(draw_a, draw_b);
    assert_ne!(draw_a[0].1, draw_a[1].1);

    // 5. Timeout draws unique heroes from the allowed pool and never a hero already taken.
    let mut o5 = opts(435);
    o5.players = 3;
    o5.same_heroes = false;
    o5.heroes = Some(vec![HeroId::PUDGE, HeroId::LINA, HeroId::AXE]);
    o5.pick_time = Duration::from_secs(1);
    o5.pick_penalty_time = Duration::from_secs(1);
    let mut h5 = MemoryHost::new(o5).expect("h5");
    let s0 = connect_and_hello(&mut h5, Role::Bot, "s0", None);
    let _s1 = connect_and_hello(&mut h5, Role::Bot, "s1", None);
    let _s2 = connect_and_hello(&mut h5, Role::Bot, "s2", None);
    let _ = drain_replies(&mut h5, s0);
    send_msg(
        &mut h5,
        s0,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
    );
    assert!(h5.advance(Duration::ZERO).expect("select").is_none());
    assert!(h5.advance(Duration::from_secs(1)).expect("late").is_none());
    assert!(h5.advance(Duration::from_secs(1)).expect("start").is_none());
    let picks5: Vec<HeroId> = drain_replies(&mut h5, s0)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::MatchStart { info } => {
                Some(info.picks.into_iter().map(|p| p.hero).collect())
            }
            _ => None,
        })
        .expect("MatchStart 5");
    assert_eq!(picks5[0], HeroId::PUDGE);
    assert_ne!(picks5[1], HeroId::PUDGE);
    assert_ne!(picks5[2], HeroId::PUDGE);
    assert_ne!(picks5[1], picks5[2]);
    for &hero in &picks5 {
        assert!([HeroId::PUDGE, HeroId::LINA, HeroId::AXE].contains(&hero));
    }
}

#[test]
fn connection_limits_source_eviction_lan_party_and_watcher_bounds() {
    let near = Some(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)));
    let far = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));

    // 1. Newcomer past strangers' share evicts a stranger from another source, NEVER a greeted peer.
    let mut o = opts(408);
    o.max_connections = Some(4);
    o.players = 4;
    let mut host = MemoryHost::new(o).expect("host");
    let stranger = host.connect_from(near).expect("stranger");
    let fair = hello_from(&mut host, far, Role::Bot, "fair", None).expect("fair");
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, fair)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );
    assert!(
        !host.is_connected(stranger),
        "stranger evicted to make room"
    );

    for i in 0..3 {
        let p = hello_from(&mut host, far, Role::Bot, &format!("o{i}"), None).expect("greeted");
        assert!(extract_welcome(&drain_replies(&mut host, p)).is_some());
    }
    // Full of 4 greeted connections: newcomer from near is turned away and fair stays connected.
    assert!(host.connect_from(near).is_err());
    assert!(host.is_connected(fair));

    // 2. Ten LAN players behind one IP all join at once, break protocol, and all rejoin cleanly.
    let mut lan_opts = opts(409);
    lan_opts.max_connections = Some(64);
    lan_opts.players = 10;
    let mut lh = MemoryHost::new(lan_opts).expect("lh");
    let first_lan: Vec<_> = (0..10)
        .map(|i| {
            let p = hello_from(&mut lh, near, Role::Bot, &format!("lan{i}"), None).expect("lan");
            assert!(extract_welcome(&drain_replies(&mut lh, p)).is_some());
            p
        })
        .collect();
    for p in first_lan {
        lh.pipe_mut(p).expect("p").queue_raw_up(&[1, 0, 0, 0, 0xff]);
        lh.pump_all(p);
    }
    // Greeted players that drop do not linger as strangers of their address!
    assert_eq!(lh.parting_count(), 0);
    for i in 0..10 {
        let p = hello_from(&mut lh, near, Role::Bot, &format!("back{i}"), None).expect("rejoin");
        assert!(extract_welcome(&drain_replies(&mut lh, p)).is_some());
    }

    // 3. Keyless watchers bounded per source (MAX_WATCHERS_PER_GROUP = 4) and globally (max_conn / 4 = 8).
    let mut wo = opts(410);
    wo.max_connections = Some(32);
    wo.spectators = Spectators::Open;
    let mut wh = MemoryHost::new(wo).expect("wh");
    for _ in 0..MAX_WATCHERS_PER_GROUP {
        let w = hello_from(&mut wh, near, Role::Spectator, "w", None).expect("w");
        assert_eq!(
            extract_welcome(&drain_replies(&mut wh, w)).map(|(s, _)| s),
            Some(None)
        );
    }
    let over_src = hello_from(&mut wh, near, Role::Spectator, "w", None).expect("over_src");
    assert_refused(&mut wh, over_src, RejectReason::NotAdmitted);
    wh.disconnect(over_src);
    for _ in 0..MAX_WATCHERS_PER_GROUP {
        let w = hello_from(&mut wh, far, Role::Spectator, "w", None).expect("w far");
        assert_eq!(
            extract_welcome(&drain_replies(&mut wh, w)).map(|(s, _)| s),
            Some(None)
        );
    }
    let over_all = hello_from(&mut wh, far, Role::Spectator, "w", None).expect("over_all");
    assert_refused(&mut wh, over_all, RejectReason::NotAdmitted);
    wh.disconnect(over_all);
    let player = hello_from(&mut wh, far, Role::Bot, "p", None).expect("player");
    assert_eq!(
        extract_welcome(&drain_replies(&mut wh, player)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );

    // 4. Fair client with own stranger joins against 16 single-stranger IPs.
    let mut fo = opts(411);
    fo.max_connections = Some(64);
    let mut fh = MemoryHost::new(fo).expect("fh");
    for last in 2..18u8 {
        let ip = Some(IpAddr::V4(Ipv4Addr::new(127, 0, 0, last)));
        let _ = fh.connect_from(ip).expect("stranger");
    }
    let fair_ip = Some(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 100)));
    let _own_stranger = fh.connect_from(fair_ip).expect("own stranger");
    let fair_seated = hello_from(&mut fh, fair_ip, Role::Bot, "fair", None).expect("fair");
    assert_eq!(
        extract_welcome(&drain_replies(&mut fh, fair_seated)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );
}

#[test]
fn inbound_budget_isolates_seated_and_reconnecting_players_from_unseated_crowd() {
    let crowd_size = MAX_QUEUED_CLIENT_MESSAGES / MAX_QUEUED_MESSAGES_PER_PEER;
    let mut o = opts(412);
    o.spectators = Spectators::Open;
    let mut host = MemoryHost::new(o).expect("host");

    let bot = connect_and_hello(&mut host, Role::Bot, "seated", None);
    let (slot0, rejoin0) = extract_welcome(&drain_replies(&mut host, bot)).expect("welcome");
    assert_eq!(slot0, Some(SlotId::of::<0>()));

    // Open `crowd_size` spectators from distinct IPs and hold all their QueuedClientMessages in `held`
    // so the shared unseated InboundBudget bucket is 100% saturated (zero threads, zero sleeps!).
    let mut held = Vec::new();
    for i in 0..crowd_size {
        let ip = Some(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2 + i as u8)));
        let spec = hello_from(&mut host, ip, Role::Spectator, "spec", None).expect("spec");
        let _ = drain_replies(&mut host, spec);
        for _ in 0..MAX_QUEUED_MESSAGES_PER_PEER {
            host.pipe_mut(spec)
                .expect("spec")
                .queue_msg(&ClientMsg::Draft(DraftAction::SetReady(true)))
                .expect("queue");
            if let Some(ev) = host.pump_event(spec) {
                held.push(ev);
            }
        }
    }
    assert_eq!(held.len(), MAX_QUEUED_CLIENT_MESSAGES);

    // Seated player draws from its own private budget and is heard immediately while unseated is full!
    host.pipe_mut(bot)
        .expect("bot")
        .queue_msg(&say(Audience::All, "still here"))
        .expect("say");
    let bot_ev = host
        .pump_event(bot)
        .expect("seated player acquires its own budget while unseated is full");
    host.feed_event(bot_ev);
    assert!(drain_replies(&mut host, bot).iter().any(|m| matches!(
        m,
        ServerMsg::Heard(h) if h.line.body == Body::Text("still here".into())
    )));

    // Reconnecting seat holder's first Hello frame also gets its pre-Hello slot while unseated is full!
    host.rst(bot);
    let reconnector = host.connect().expect("reconnector");
    {
        let pipe = host.pipe_mut(reconnector).expect("reconnector");
        pipe.queue_preamble(dotaoss_core::BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello(Role::Bot, "seated", Some(rejoin0)))
            .expect("hello");
    }
    let hello_ev = host
        .pump_event(reconnector)
        .expect("reconnecting Hello bypasses full unseated bucket");
    host.feed_event(hello_ev);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, reconnector)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );
    drop(held);
}

#[test]
fn refused_peers_linger_against_source_and_are_cut_short_for_newcomer() {
    let near = Some(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)));
    let far = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));
    let mut o = opts(440);
    o.max_connections = Some(4);
    o.players = 4;
    o.spectators = Spectators::Off;
    let mut host = MemoryHost::new(o).expect("host");

    // Refused Hellos linger in `parting` and count against their source (never calling disconnect).
    let refused = hello_from(&mut host, near, Role::Spectator, "bad", None).expect("refused");
    assert_refused(&mut host, refused, RejectReason::NotAdmitted);
    assert_eq!(
        host.parting_count(),
        1,
        "refused peer must linger in parting against stranger budget"
    );

    // A fair newcomer from another source cuts the lingering refused peer short and claims seat 0.
    let fair = hello_from(&mut host, far, Role::Bot, "fair", None).expect("fair");
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, fair)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );
    assert_eq!(
        host.parting_count(),
        0,
        "lingering refused peer cut short for newcomer"
    );
}

#[test]
fn ungreeted_peers_receive_no_ticks_mid_match_stranger_order_closes_and_order_received_is_seat_only()
 {
    let mut o = make_lockstep(opts(441));
    o.spectators = Spectators::Open;
    let mut host = MemoryHost::new(o).expect("host");

    // Ungreeted stranger present before match start receives zero ticks or events.
    let silent_stranger = host.connect().expect("stranger");
    let (p0, _, _) = join_bot(&mut host, "a", None, HeroId::SHADOW_FIEND, true);
    let (p1, _, _) = join_bot(&mut host, "b", None, HeroId::SHADOW_FIEND, true);
    let spec = connect_and_hello(&mut host, Role::Spectator, "spec", None);
    let _ = drain_replies(&mut host, spec);

    let t1 = start_lockstep_match(&mut host, &[p0, p1]);
    assert_eq!(last_snapshot(&t1[0]).expect("t1").tick, Tick::new(1));
    let _ = drain_replies(&mut host, spec);
    assert!(
        drain_replies(&mut host, silent_stranger).is_empty(),
        "ungreeted peer must receive no MatchStart, Snapshot, or Events"
    );

    // Mid-match order from an ungreeted peer closes it immediately while the match continues.
    let mid_stranger = host.connect().expect("mid_stranger");
    {
        let pipe = host.pipe_mut(mid_stranger).expect("pipe");
        pipe.queue_preamble(dotaoss_core::BUILD_ID);
        pipe.queue_msg(&move_order(1, 500, 500)).expect("order");
    }
    host.pump_all(mid_stranger);
    assert!(
        !host.is_connected(mid_stranger),
        "mid-match order from ungreeted peer must close it"
    );

    // OrderReceived is sent to the ordering seated peer ONLY, naming the next tick (latest + 1).
    send_msg(&mut host, p0, &move_order(42, 10_000, 10_000));
    let p0_msgs = drain_replies(&mut host, p0);
    let p1_msgs = drain_replies(&mut host, p1);
    let spec_msgs = drain_replies(&mut host, spec);
    assert!(
        p0_msgs.iter().any(|m| matches!(
            m,
            ServerMsg::OrderReceived {
                seq: 42,
                tick,
                ..
            } if *tick == Tick::new(2)
        )),
        "ordering seat must receive OrderReceived naming next tick: {p0_msgs:?}"
    );
    assert!(
        !p1_msgs
            .iter()
            .any(|m| matches!(m, ServerMsg::OrderReceived { .. })),
        "other seat must not receive OrderReceived for seat 0"
    );
    assert!(
        !spec_msgs
            .iter()
            .any(|m| matches!(m, ServerMsg::OrderReceived { .. })),
        "spectator must not receive OrderReceived"
    );

    // Advancing ticks still sends zero snapshots or events to the ungreeted peer.
    let t2 = step_lockstep(&mut host, &[p0, p1], 1);
    assert_eq!(last_snapshot(&t2[0]).expect("t2").tick, Tick::new(2));
    assert!(drain_replies(&mut host, silent_stranger).is_empty());
}

#[test]
fn live_interactive_ability_draft_over_wire_and_turn_timeout() {
    use dotaoss_proto::DraftChoice;
    use dotaoss_testkit::draft_match::AbilityDraftConfig;

    let mut o = opts(441);
    o.players = 2;
    o.rules = RulePreset::Default;
    o.same_heroes = false;
    o.tactical_time = Duration::ZERO;
    let ad_cfg = AbilityDraftConfig {
        seat_count: 2,
        extra_heroes: 2,
        pick_timeout_ticks: 30,
        ..AbilityDraftConfig::default()
    };
    let mut host = MemoryHost::new_ability_draft(o, Some(ad_cfg)).expect("ad host");
    let p0 = connect_and_hello(&mut host, Role::Bot, "ad0", None);
    let p1 = connect_and_hello(&mut host, Role::Bot, "ad1", None);
    let _ = drain_replies(&mut host, p0);
    let _ = drain_replies(&mut host, p1);

    // Both seats connected: draft starts and broadcasts PickPhase::AbilityDraft.
    assert!(
        host.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("begin ad")
            .is_none()
    );
    let snap = drain_replies(&mut host, p0)
        .into_iter()
        .rev()
        .find_map(|m| match m {
            ServerMsg::LobbyState { pick, .. } => match *pick {
                PickPhase::AbilityDraft(ad) => Some(ad),
                _ => None,
            },
            _ => None,
        })
        .expect("PickPhase::AbilityDraft broadcast");
    assert_eq!(snap.active_slot, Some(SlotId::of::<0>()));
    assert_eq!(snap.pool.heroes.len(), 4);

    // Seat 0 explicitly picks a hero body and a basic ability across turns; seat 1 times out to
    // verify turn-timeout auto-pick over live MemoryHost.
    let chosen_hero = snap.pool.heroes[0].hero;
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Draft(DraftAction::TakeAbility(DraftChoice::Hero(chosen_hero))),
    );
    assert!(
        host.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("turn 1")
            .is_none()
    );
    let after_pick = drain_replies(&mut host, p0)
        .into_iter()
        .rev()
        .find_map(|m| match m {
            ServerMsg::LobbyState { pick, .. } => match *pick {
                PickPhase::AbilityDraft(ad) => Some(ad),
                _ => None,
            },
            _ => None,
        })
        .expect("updated AD state");
    assert_eq!(after_pick.active_slot, Some(SlotId::of::<1>()));
    assert_eq!(after_pick.seats[0].hero, Some(chosen_hero));

    // Advance past remaining 9 turns (9 * 1s = 9s) so turn-timeout auto-picks complete the draft.
    assert!(
        host.advance(Duration::from_secs(10))
            .expect("finish ad")
            .is_none()
    );
    let _ = drain_replies(&mut host, p1);
    assert!(host.advance(TICK).expect("tick 1").is_none());
    let replies = drain_replies(&mut host, p0);
    let info = replies
        .iter()
        .find_map(|m| match m {
            ServerMsg::MatchStart { info } => Some(info),
            _ => None,
        })
        .expect("Ability Draft MatchStart");
    assert_eq!(info.picks[0].hero, chosen_hero);
    let view = last_snapshot(&replies).expect("tick 1 snapshot");
    let hero_unit = view
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.unit)
        .and_then(|id| view.units.iter().find(|u| u.id == id))
        .expect("seat 0 hero unit");
    assert!(
        hero_unit.abilities.len() >= 4,
        "drafted Ability Draft kit must populate abilities on spawned hero"
    );
}

#[test]
fn ability_draft_pong_traffic_does_not_broadcast_lobby_at_20hz() {
    use dotaoss_testkit::draft_match::AbilityDraftConfig;

    let mut o = opts(442);
    o.players = 2;
    o.rules = RulePreset::Default;
    o.same_heroes = false;
    o.tactical_time = Duration::ZERO;
    let mut host =
        MemoryHost::new_ability_draft(o, Some(AbilityDraftConfig::default())).expect("ad host");
    let p0 = connect_and_hello(&mut host, Role::Bot, "ad0", None);
    let p1 = connect_and_hello(&mut host, Role::Bot, "ad1", None);
    let _ = drain_replies(&mut host, p0);
    let _ = drain_replies(&mut host, p1);
    assert!(host.advance(LOBBY_BROADCAST_INTERVAL).unwrap().is_none());
    let initial = drain_replies(&mut host, p0);
    assert!(
        initial.iter().any(|m| matches!(
            m,
            ServerMsg::LobbyState { pick, .. }
                if matches!(pick.as_ref(), PickPhase::AbilityDraft(_))
        )),
        "initial AbilityDraft LobbyState must flush"
    );

    // Send Pong every 60ms across 420ms (< 500ms periodic CM/AD timer): no structural draft
    // change happened, so the server must NOT re-broadcast LobbyState at 20 Hz.
    let mut broadcasts = 0usize;
    for _ in 0..7 {
        send_msg(&mut host, p0, &ClientMsg::Pong);
        assert!(host.advance(Duration::from_millis(60)).unwrap().is_none());
        broadcasts += drain_replies(&mut host, p0)
            .into_iter()
            .filter(|m| matches!(m, ServerMsg::LobbyState { .. }))
            .count();
    }
    assert_eq!(
        broadcasts, 0,
        "Pong wakes inside the 500ms interval must not trigger extra LobbyState broadcasts"
    );

    // Crossing the 500ms periodic timer MUST still emit a countdown broadcast.
    assert!(host.advance(Duration::from_millis(120)).unwrap().is_none());
    let after_500ms = drain_replies(&mut host, p0)
        .into_iter()
        .filter(|m| matches!(m, ServerMsg::LobbyState { .. }))
        .count();
    assert!(
        after_500ms >= 1,
        "periodic 500ms broadcast must still fire after 500ms"
    );
}

#[test]
fn forged_entity_id_generation_rejected_with_unknown_target() {
    use dotaoss_proto::{EntityId, Order, Vec2};

    let mut host = MemoryHost::new(make_lockstep(opts(442))).expect("host");
    let (p0, _, _) = join_bot(&mut host, "a", None, HeroId::SHADOW_FIEND, true);
    let (p1, _, _) = join_bot(&mut host, "b", None, HeroId::SHADOW_FIEND, true);
    let t1 = start_lockstep_match(&mut host, &[p0, p1]);
    let view = last_snapshot(&t1[0]).expect("tick 1 view");
    let own_hero = view
        .players
        .iter()
        .find(|p| p.slot == SlotId::of::<0>())
        .and_then(|p| p.unit)
        .expect("seat 0 hero id");
    assert_eq!(own_hero.generation(), 0);
    let forged = EntityId::new(own_hero.index(), 1);

    // Forged unit receiver with non-zero generation resolves to NOBODY -> NotYourUnit.
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Order {
            seq: 10,
            unit: Some(forged),
            order: Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9_000, 9_000)),
            },
            seen: Some(Tick::new(1)),
            queue: dotaoss_proto::QueueMode::Now,
            layout: None,
        },
    );
    // Forged target EntityId with non-zero generation resolves to NOBODY -> UnknownTarget.
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Order {
            seq: 11,
            unit: None,
            order: Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(forged),
            },
            seen: Some(Tick::new(1)),
            queue: dotaoss_proto::QueueMode::Now,
            layout: None,
        },
    );
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Order {
            seq: 12,
            unit: None,
            order: Order::Move {
                target: dotaoss_proto::NavTarget::Unit(forged),
            },
            seen: Some(Tick::new(1)),
            queue: dotaoss_proto::QueueMode::Now,
            layout: None,
        },
    );

    let replies = drain_replies(&mut host, p0);
    let mut rejected_seqs: Vec<(u32, RejectReason)> = replies
        .iter()
        .filter_map(|m| match *m {
            ServerMsg::OrderRejected { seq, reason } => Some((seq, reason)),
            _ => None,
        })
        .collect();
    if rejected_seqs.len() < 3 {
        let t2 = step_lockstep(&mut host, &[p0, p1], 1);
        rejected_seqs.extend(t2[0].iter().filter_map(|m| match *m {
            ServerMsg::OrderRejected { seq, reason } => Some((seq, reason)),
            _ => None,
        }));
    }
    assert!(
        rejected_seqs.contains(&(10, RejectReason::NotYourUnit)),
        "forged unit receiver generation!=0 must be rejected with NotYourUnit: {rejected_seqs:?}"
    );
    assert!(
        rejected_seqs.contains(&(11, RejectReason::UnknownTarget)),
        "forged attack target EntityId generation!=0 must be rejected with UnknownTarget: {rejected_seqs:?}"
    );
    assert!(
        rejected_seqs.contains(&(12, RejectReason::UnknownTarget)),
        "forged move target EntityId generation!=0 must be rejected with UnknownTarget: {rejected_seqs:?}"
    );
}
