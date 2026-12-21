//! Differential reference-model fuzzer for admission and rate-limiting structures:
//! - `Places` (`source.rs`) + `over_bound` / `over_watchers_bound`
//! - `HandshakeTable` (with the bounds of the WebSocket and of the TCP listener)
//! - `InboundBudget` (handshake / unseated / seated shares via `Connection::in_memory`)
//! - `Allowance` (monotonic / non-monotonic times + tick credits)
#![no_main]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, PlayerId, Role, Tick, WIRE_PREAMBLE_MAGIC, encode_frame_to_vec, encode_preamble,
};
use dotaoss_wire::MonoTime;
use dotaoss_wire::server::{
    Allowance, BURST, Breach, Conn, Connection, DEFAULT_MESSAGES_PER_SEC, Group, HandshakeTable,
    InboundBudget, Linger, LiveConnections, MAX_HANDSHAKES, MAX_HANDSHAKES_PER_IPV6_48,
    MAX_HANDSHAKES_PER_SOURCE, MAX_PENDING_CONNECTIONS, MAX_PER_IPV4, MAX_PER_IPV6_48,
    MAX_QUEUED_CLIENT_MESSAGES, MAX_QUEUED_MESSAGES_PER_PEER, MAX_QUEUED_SEATED_MESSAGES,
    MAX_WATCHERS_PER_GROUP, MESSAGES_PER_TICK, NetEvent, Places, QueuedClientMessage,
    ReservedGroups, Terms, groups, handshake_groups, over_bound, over_watchers_bound,
};
use libfuzzer_sys::fuzz_target;

const BUILD_ID: [u8; 32] = [0x71; 32];
const MAX_OPS: usize = 160;

struct Cursor<'a> {
    data: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    fn u8(&mut self) -> Option<u8> {
        let (&first, rest) = self.data.split_first()?;
        self.data = rest;
        Some(first)
    }

    fn u16(&mut self) -> Option<u16> {
        let (chunk, rest) = self.data.split_at_checked(2)?;
        self.data = rest;
        Some(u16::from_le_bytes([chunk[0], chunk[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let (chunk, rest) = self.data.split_at_checked(4)?;
        self.data = rest;
        Some(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
    }
}

/// Deterministic IP generator covering IPv4, IPv4-mapped IPv6, same `/64`, same `/48` different
/// `/64`, and > 64 distinct `/48`s so table saturation and eviction are both exercised.
fn sample_ip(tag: u8) -> IpAddr {
    match tag & 0x03 {
        0 => IpAddr::V4(Ipv4Addr::new(198, 51, 100, (tag >> 2) % 24)),
        1 => IpAddr::V6(Ipv4Addr::new(198, 51, 100, (tag >> 2) % 24).to_ipv6_mapped()),
        2 => {
            // Shared /48 (`0..4`), varying /64 (`0..16`), varying host (`1..4`).
            let p48 = u16::from((tag >> 2) & 0x03);
            let p64 = u16::from((tag >> 4) & 0x0f);
            let host = u16::from((tag & 0x03) + 1);
            IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, p48, p64, 0, 0, 0, host))
        }
        _ => {
            // Distinct /48s (up to 64 distinct values from tag >> 2, plus offset 0x100).
            let p48 = 0x100 + u16::from(tag >> 2);
            IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, p48, 1, 0, 0, 0, 1))
        }
    }
}

fn fuzz_places(cursor: &mut Cursor<'_>) {
    let mut places = Places::default();
    let max_groups = 2 * MAX_PENDING_CONNECTIONS;
    let mut model_counts: Vec<(Group, usize)> = Vec::new();
    let mut held: Vec<(IpAddr, ReservedGroups)> = Vec::new();

    let count_of = |counts: &[(Group, usize)], g: &Group| -> usize {
        counts
            .iter()
            .find_map(|(k, c)| (k == g).then_some(*c))
            .unwrap_or(0)
    };

    for _ in 0..MAX_OPS {
        let Some(op) = cursor.u8() else {
            break;
        };
        if (op & 1) == 0 {
            let ip = sample_ip(cursor.u8().unwrap_or(0));
            let gs = groups(ip);
            let mut needed = 0usize;
            let mut ok = true;
            for (g, bound) in gs.iter() {
                let c = count_of(&model_counts, &g);
                if c >= bound {
                    ok = false;
                    break;
                }
                if c == 0 {
                    needed += 1;
                }
            }
            if ok && model_counts.len() + needed > max_groups {
                ok = false;
            }
            let actual = places.try_take(ip);
            assert_eq!(actual.is_some(), ok, "Places::try_take diverged from model");
            if let Some(token) = actual {
                for (g, _) in gs.iter() {
                    if let Some((_, c)) = model_counts.iter_mut().find(|(k, _)| *k == g) {
                        *c += 1;
                    } else {
                        model_counts.push((g, 1));
                    }
                }
                held.push((ip, token));
            }
        } else if !held.is_empty() {
            let idx = usize::from(cursor.u8().unwrap_or(0)) % held.len();
            let (ip, token) = held.swap_remove(idx);
            places.release(token);
            for (g, _) in groups(ip).iter() {
                if let Some(pos) = model_counts.iter().position(|(k, _)| *k == g) {
                    if model_counts[pos].1 <= 1 {
                        model_counts.swap_remove(pos);
                    } else {
                        model_counts[pos].1 -= 1;
                    }
                }
            }
        }

        // Cross-check `over_bound` and `over_watchers_bound` against the active peer list.
        let probe_ip = sample_ip(op);
        let expected_over = groups(probe_ip)
            .iter()
            .any(|(g, bound)| count_of(&model_counts, &g) >= bound);
        assert_eq!(
            over_bound(probe_ip, held.iter().map(|(ip, _)| *ip)),
            expected_over
        );
        let expected_watchers = groups(probe_ip)
            .iter()
            .any(|(g, _)| count_of(&model_counts, &g) >= MAX_WATCHERS_PER_GROUP);
        assert_eq!(
            over_watchers_bound(probe_ip, held.iter().map(|(ip, _)| *ip)),
            expected_watchers
        );
    }

    for (_, token) in held {
        places.release(token);
    }
    // After releasing everything, taking a brand-new IPv6 /48 must succeed.
    let fresh = IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0x9999, 1, 0, 0, 0, 1));
    let tok = places
        .try_take(fresh)
        .expect("empty Places must accept fresh IPv6 /48");
    places.release(tok);
}

struct ModelHandshakeEntry {
    id: u64,
    source: Group,
    groups: Vec<Group>,
}

struct ModelHandshakeTable {
    next_id: u64,
    max_per_source: usize,
    max_per_ipv6_48: usize,
    active: Vec<ModelHandshakeEntry>,
    counts: Vec<(Group, u16)>,
}

impl ModelHandshakeTable {
    fn new(max_per_source: usize, max_per_ipv6_48: usize) -> Self {
        Self {
            next_id: 0,
            max_per_source,
            max_per_ipv6_48,
            active: Vec::new(),
            counts: Vec::new(),
        }
    }

    fn group_count(&self, g: &Group) -> u16 {
        self.counts
            .iter()
            .find_map(|(k, c)| (k == g).then_some(*c))
            .unwrap_or(0)
    }

    fn decrement(&mut self, gs: &[Group]) {
        for g in gs {
            if let Some(pos) = self.counts.iter().position(|(k, _)| k == g) {
                if self.counts[pos].1 <= 1 {
                    self.counts.swap_remove(pos);
                } else {
                    self.counts[pos].1 -= 1;
                }
            }
        }
    }

    fn reserve(&mut self, ip: IpAddr) -> Option<u64> {
        let base = groups(ip);
        let mut gs = vec![(base.narrow.0, self.max_per_source)];
        if let Some((wide, _)) = base.wide {
            gs.push((wide, self.max_per_ipv6_48));
        }
        let source = base.narrow.0;
        if gs
            .iter()
            .any(|(g, bound)| usize::from(self.group_count(g)) >= *bound)
        {
            return None;
        }
        if self.active.len() >= MAX_HANDSHAKES {
            let victim_idx = self
                .active
                .iter()
                .enumerate()
                .max_by_key(|(_, e)| {
                    (
                        self.group_count(&e.source),
                        e.source != source,
                        std::cmp::Reverse(e.id),
                    )
                })
                .map(|(i, _)| i)?;
            if self.active[victim_idx].source == source {
                return None;
            }
            let evicted = self.active.remove(victim_idx);
            self.decrement(&evicted.groups);
        }
        let needed = gs.iter().filter(|(g, _)| self.group_count(g) == 0).count();
        if self.counts.len() + needed > 2 * MAX_HANDSHAKES {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        for (g, _) in &gs {
            if let Some((_, c)) = self.counts.iter_mut().find(|(k, _)| k == g) {
                *c += 1;
            } else {
                self.counts.push((*g, 1));
            }
        }
        self.active.push(ModelHandshakeEntry {
            id,
            source,
            groups: gs.into_iter().map(|(g, _)| g).collect(),
        });
        Some(id)
    }

    fn release(&mut self, id: u64) {
        if let Some(pos) = self.active.iter().position(|e| e.id == id) {
            let removed = self.active.remove(pos);
            self.decrement(&removed.groups);
        }
    }
}

fn fuzz_handshake_table(cursor: &mut Cursor<'_>, for_tcp: bool) {
    // Each accept loop reserves with groups of its own.
    let groups_of = if for_tcp { groups } else { handshake_groups };
    let mut table = HandshakeTable::default();
    let mut model = if for_tcp {
        ModelHandshakeTable::new(MAX_PER_IPV4, MAX_PER_IPV6_48)
    } else {
        ModelHandshakeTable::new(MAX_HANDSHAKES_PER_SOURCE, MAX_HANDSHAKES_PER_IPV6_48)
    };
    let mut seen_ids: Vec<u64> = Vec::new();

    for _ in 0..MAX_OPS {
        let Some(op) = cursor.u8() else {
            break;
        };
        if (op % 3) != 0 {
            let ip = sample_ip(cursor.u8().unwrap_or(0));
            let actual = table.reserve_groups(groups_of(ip));
            let expected = model.reserve(ip);
            assert_eq!(actual, expected, "HandshakeTable::reserve_groups diverged");
            if let Some(id) = actual {
                seen_ids.push(id);
            }
        } else if !seen_ids.is_empty() {
            let idx = usize::from(cursor.u8().unwrap_or(0)) % seen_ids.len();
            let id = seen_ids[idx];
            table.release(id);
            model.release(id);
        }
        assert_eq!(table.active_count(), model.active.len());
        assert!(table.active_count() <= MAX_HANDSHAKES);
        for (g, expected_count) in &model.counts {
            assert_eq!(table.group_count(g), *expected_count);
        }
        for &id in seen_ids.iter().rev().take(8) {
            let expected_present = model.active.iter().any(|e| e.id == id);
            assert_eq!(table.contains(id), expected_present);
        }
    }

    for id in seen_ids {
        table.release(id);
        model.release(id);
    }
    assert_eq!(table.active_count(), 0);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelStanding {
    Handshake,
    Unseated,
    Seated,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PermitShare {
    Handshake,
    Unseated,
    Seated,
}

struct PeerSlot {
    conn: Connection,
    link: Conn,
    standing: ModelStanding,
    handshake_spent: bool,
    queued: usize,
    closed: bool,
    dead: bool,
}

fn fuzz_inbound_budget(cursor: &mut Cursor<'_>) {
    let inbound = InboundBudget::default();
    let (events_tx, _) = mpsc::channel();
    let world_tick = Arc::new(AtomicU32::new(1));
    let live = LiveConnections::default();
    let terms = Terms {
        events: &events_tx,
        inbound: &inbound,
        idle_timeout: None,
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &world_tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id: BUILD_ID,
    };

    const PEER_COUNT: usize = 20;
    let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, BUILD_ID);
    let hello_frame = encode_frame_to_vec(&ClientMsg::hello(Role::Spectator, "adm", None))
        .expect("hello encodes");
    let ack_frame =
        encode_frame_to_vec(&ClientMsg::Ack { tick: Tick::new(1) }).expect("ack encodes");

    let mut peers: Vec<PeerSlot> = (0..PEER_COUNT)
        .map(|i| {
            let (conn, mut link) =
                Connection::in_memory(PlayerId(i as u32 + 1), &terms, MonoTime::ZERO)
                    .expect("in_memory connection");
            let mut slice = preamble.as_slice();
            assert!(link.receive(MonoTime::ZERO, &mut slice).is_none());
            PeerSlot {
                conn,
                link,
                standing: ModelStanding::Handshake,
                handshake_spent: false,
                queued: 0,
                closed: false,
                dead: false,
            }
        })
        .collect();

    let mut permits: Vec<(usize, PermitShare, QueuedClientMessage)> = Vec::new();
    let mut unseated_held = 0usize;
    let mut seated_held = 0usize;
    let mut now = MonoTime::ZERO;

    for _ in 0..MAX_OPS {
        let Some(op) = cursor.u8() else {
            break;
        };
        let p = usize::from(cursor.u8().unwrap_or(0)) % PEER_COUNT;
        // Advance time every op so Allowance never trips before InboundBudget.
        now = now.saturating_add(Duration::from_millis(5));
        match op % 7 {
            0 | 1 => {
                // Send Hello (when Handshake) or Ack (when Greeted/Seated).
                let slot = &mut peers[p];
                if slot.dead {
                    continue;
                }
                let frame = if slot.standing == ModelStanding::Handshake {
                    &hello_frame
                } else {
                    &ack_frame
                };
                let mut slice = frame.as_slice();
                let ev = slot.link.receive(now, &mut slice);

                if slot.closed {
                    assert!(
                        !matches!(ev, Some(NetEvent::Msg(..))),
                        "closed peer must never enqueue new message"
                    );
                    continue;
                }
                if slot.queued >= MAX_QUEUED_MESSAGES_PER_PEER {
                    assert!(
                        matches!(ev, Some(NetEvent::Breached(_, Breach::InputBacklog))),
                        "peer past per-peer cap must breach InputBacklog"
                    );
                    slot.dead = true;
                    continue;
                }
                let share = match slot.standing {
                    ModelStanding::Handshake => {
                        if slot.handshake_spent {
                            assert!(
                                matches!(ev, Some(NetEvent::Disconnected(_))),
                                "second pre-hello message must disconnect"
                            );
                            slot.dead = true;
                            continue;
                        }
                        slot.handshake_spent = true;
                        PermitShare::Handshake
                    }
                    ModelStanding::Unseated => {
                        if unseated_held >= MAX_QUEUED_CLIENT_MESSAGES {
                            assert!(
                                matches!(ev, Some(NetEvent::Disconnected(_))),
                                "full unseated share must disconnect"
                            );
                            slot.dead = true;
                            continue;
                        }
                        unseated_held += 1;
                        PermitShare::Unseated
                    }
                    ModelStanding::Seated => {
                        if seated_held >= MAX_QUEUED_SEATED_MESSAGES {
                            assert!(
                                matches!(ev, Some(NetEvent::Disconnected(_))),
                                "full seated share must disconnect"
                            );
                            slot.dead = true;
                            continue;
                        }
                        seated_held += 1;
                        PermitShare::Seated
                    }
                };
                match ev {
                    Some(NetEvent::Msg(_, qmsg)) => {
                        slot.queued += 1;
                        permits.push((p, share, qmsg));
                    }
                    Some(NetEvent::Disconnected(_)) => {
                        panic!("unexpected Disconnected under InboundBudget")
                    }
                    Some(NetEvent::Breached(_, breach)) => {
                        panic!("unexpected Breached({breach:?}) under InboundBudget")
                    }
                    Some(NetEvent::Connected(_)) => {
                        panic!("unexpected Connected from in-memory link")
                    }
                    Some(NetEvent::ListenerFailed(f)) => {
                        panic!("unexpected ListenerFailed({f}) from in-memory link")
                    }
                    None => panic!("expected NetEvent::Msg under budget, got None"),
                }
            }
            2 => {
                // Greet peer (Handshake -> Unseated; Seated stays Seated).
                let slot = &mut peers[p];
                slot.conn.greet();
                if slot.standing == ModelStanding::Handshake {
                    slot.standing = ModelStanding::Unseated;
                }
            }
            3 => {
                // Seat peer (any -> Seated).
                let slot = &mut peers[p];
                slot.conn.seat();
                slot.standing = ModelStanding::Seated;
            }
            4 => {
                // Close peer.
                let slot = &mut peers[p];
                slot.conn.close();
                slot.closed = true;
            }
            5 => {
                // Drop oldest permit.
                if !permits.is_empty() {
                    let (owner, share, qmsg) = permits.remove(0);
                    drop(qmsg);
                    peers[owner].queued = peers[owner].queued.saturating_sub(1);
                    match share {
                        PermitShare::Handshake => {}
                        PermitShare::Unseated => unseated_held -= 1,
                        PermitShare::Seated => seated_held -= 1,
                    }
                }
            }
            _ => {
                // Drop a burst of permits (up to 16).
                let count = usize::from(cursor.u8().unwrap_or(4) % 16).min(permits.len());
                for _ in 0..count {
                    let (owner, share, qmsg) = permits.pop().expect("non-empty");
                    drop(qmsg);
                    peers[owner].queued = peers[owner].queued.saturating_sub(1);
                    match share {
                        PermitShare::Handshake => {}
                        PermitShare::Unseated => unseated_held -= 1,
                        PermitShare::Seated => seated_held -= 1,
                    }
                }
            }
        }
        assert!(unseated_held <= MAX_QUEUED_CLIENT_MESSAGES);
        assert!(seated_held <= MAX_QUEUED_SEATED_MESSAGES);
    }

    drop(permits);
}

fn fuzz_allowance(cursor: &mut Cursor<'_>) {
    let per_sec_raw = u32::from(cursor.u16().unwrap_or(10)).max(1);
    let per_sec = NonZeroU32::new(per_sec_raw).unwrap_or(NonZeroU32::MIN);
    let start_ns = u64::from(cursor.u32().unwrap_or(0));
    let start = MonoTime(start_ns);
    let sent = Arc::new(AtomicU32::new(cursor.u32().unwrap_or(0)));
    let mut allowance = Allowance::new(per_sec, Arc::clone(&sent), start);

    // Exact reference schedule matching `Allowance`.
    let spacing = Duration::from_secs(1)
        .checked_div(per_sec.get())
        .unwrap_or(Duration::ZERO);
    let mut model_paid_until = start;
    let mut model_credited = sent.load(Ordering::Relaxed);
    let mut now = start;

    // Static burst bound check at `start` before stepping: at constant time with zero ticks,
    // no more than `1 + BURST / spacing` calls may be granted.
    let mut probe_sent = Arc::new(AtomicU32::new(0));
    let mut probe = Allowance::new(per_sec, Arc::clone(&probe_sent), start);
    if !spacing.is_zero() {
        let max_burst = (BURST.as_nanos() / spacing.as_nanos()) as usize;
        let cap = max_burst.min(4096);
        let granted = (0..=cap + 2).take_while(|_| probe.take(start)).count();
        assert!(
            granted <= max_burst,
            "allowance granted {granted} > max_burst {max_burst} at rate {per_sec}"
        );
    }
    let _ = &mut probe_sent;

    for _ in 0..MAX_OPS {
        let Some(op) = cursor.u8() else {
            break;
        };
        match op % 4 {
            0 => {
                // Advance time monotonically.
                let delta_ms = u64::from(cursor.u16().unwrap_or(0));
                now = now.saturating_add(Duration::from_millis(delta_ms));
            }
            1 => {
                // Non-monotonic / extreme timestamp probe (near u64::MAX or backwards).
                let shift = u64::from(cursor.u16().unwrap_or(0));
                if (op & 0x80) != 0 {
                    now = MonoTime(u64::MAX.saturating_sub(shift));
                } else {
                    now = MonoTime(now.0.saturating_sub(shift * 1_000_000));
                }
            }
            2 => {
                // Credit sent ticks (including wrapping u32 boundary).
                let ticks = u32::from(cursor.u8().unwrap_or(1));
                sent.fetch_add(ticks, Ordering::Relaxed);
            }
            _ => {}
        }

        let actual = allowance.take(now);

        let cur_sent = sent.load(Ordering::Relaxed);
        let ticks = cur_sent.wrapping_sub(model_credited);
        model_credited = cur_sent;
        let credit = spacing.saturating_mul(ticks.saturating_mul(MESSAGES_PER_TICK));
        let paid = model_paid_until.checked_sub(credit).unwrap_or(now).max(now);
        let next = paid.saturating_add(spacing);
        let expected = if next > now.saturating_add(BURST) {
            model_paid_until = paid;
            false
        } else {
            model_paid_until = next;
            true
        };
        assert_eq!(
            actual, expected,
            "Allowance::take diverged from reference schedule"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    if data.is_empty() {
        return;
    }
    let mut cursor = Cursor::new(data);
    let mode = cursor.u8().unwrap_or(0) % 5;
    match mode {
        0 => fuzz_places(&mut cursor),
        1 => fuzz_handshake_table(&mut cursor, false),
        2 => fuzz_handshake_table(&mut cursor, true),
        3 => fuzz_inbound_budget(&mut cursor),
        _ => fuzz_allowance(&mut cursor),
    }
});
