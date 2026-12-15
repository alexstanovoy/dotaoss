//! Deterministic host tests migrating `picks`, `pick_clock`, `limits`, and `inbound_roles`
//! onto `MemoryHost` + `MonoTime` (zero sockets, zero sleeps).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use dotaoss_core::{DOTA_ID, rules};
use dotaoss_proto::{
    Audience, Body, ClientMsg, HeroId, PickPhase, RejectReason, Role, RulePreset, ServerMsg, SlotId,
};
use dotaoss_testkit::host::{
    LOBBY_BROADCAST_INTERVAL, MAX_QUEUED_CLIENT_MESSAGES, MAX_QUEUED_MESSAGES_PER_PEER,
    MAX_WATCHERS_PER_GROUP, MemoryHost, Spectators, drain_replies, extract_welcome, send_msg,
};

use crate::{
    KEYS, REFEREE, TICK, assert_refused, connect_and_hello, hello_from, last_snapshot, opts,
    reserved_opts, say,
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
        &ClientMsg::PickHero {
            hero: HeroId::SHADOW_FIEND,
        },
    );
    send_msg(&mut host, punctual, &ClientMsg::SetReady(true));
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
            ServerMsg::LobbyState {
                pick: PickPhase::Selecting { left_ms },
                ..
            } => Some(left_ms),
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
        &ClientMsg::PickHero {
            hero: HeroId::SHADOW_FIEND,
        },
    );
    send_msg(&mut host, tardy2, &ClientMsg::SetReady(true));
    assert!(host.advance(Duration::ZERO).expect("start").is_none());
    assert!(host.advance(TICK).expect("tick 1").is_none());

    let p_gold = last_snapshot(&drain_replies(&mut host, punctual))
        .expect("p snap")
        .players
        .iter()
        .find_map(|p| p.gold);
    let t_gold = last_snapshot(&drain_replies(&mut host, tardy2))
        .expect("t snap")
        .players
        .iter()
        .find_map(|p| p.gold);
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
            &ClientMsg::PickHero {
                hero: HeroId::PUDGE,
            },
        );
        send_msg(&mut bh, b, &ClientMsg::SetReady(true));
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
            &ClientMsg::PickHero {
                hero: HeroId::PUDGE,
            },
        );
        send_msg(&mut hh, p, &ClientMsg::SetReady(true));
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
        ServerMsg::LobbyState {
            pick: PickPhase::Tactical { .. },
            ..
        }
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
    let f1 = connect_and_hello(&mut fh, Role::Bot, "f1", None);
    assert!(fh.advance(Duration::ZERO).expect("forced start").is_none());
    assert!(
        drain_replies(&mut fh, f0)
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );
    let _ = f1;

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
    send_msg(&mut dh, dp, &ClientMsg::SetReady(false));
    send_msg(&mut dh, dp, &ClientMsg::SetReady(false));
    assert!(
        dh.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("noop")
            .is_none()
    );
    assert!(drain_replies(&mut dh, dp).is_empty());
    let _ = KEYS;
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
        Some(Some(SlotId(0)))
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
        lh.disconnect(p);
    }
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
        Some(Some(SlotId(0)))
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
        Some(Some(SlotId(0)))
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
    assert_eq!(slot0, Some(SlotId(0)));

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
                .queue_msg(&ClientMsg::SetReady(true))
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
        Some(Some(SlotId(0)))
    );
    drop(held);
}
