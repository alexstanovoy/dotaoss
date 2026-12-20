//! Shared deterministic match harness for contract tests across `dotaoss_bot_sdk` and
//! downstream bot crates (pure over sessions and step closures; no `dotaoss_world` dependency).

#![expect(clippy::expect_used, reason = "contract test harness")]
#![expect(clippy::panic, reason = "contract test harness")]

use std::sync::Arc;

use crate::{
    Bot, BotRng, BotSession, Commands, Turn,
    orders::{Delivery, delivery},
};
use dotaoss_client::{IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_core::admission::Verdict;
use dotaoss_proto::{HeroId, Order, OutgoingOrder, ServerMsg, SlotId, Team};

/// Shortened pregame (1 second) so 1,200-tick contract runs enter real post-horn creep waves and
/// lane fighting rather than stopping inside pregame walk-to-lane.
pub const CONTRACT_PREGAME_TICKS: u32 = 30;
pub const POST_HORN_TICKS: usize = 1_200;

pub fn solo_mid_roster() -> Vec<(Team, HeroId)> {
    vec![
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ]
}

pub fn full_5v5_roster() -> Vec<(Team, HeroId)> {
    vec![
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::LION),
        (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
        (Team::Dire, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::TIDEHUNTER),
        (Team::Dire, HeroId::EARTHSHAKER),
        (Team::Dire, HeroId::WITCH_DOCTOR),
    ]
}

pub fn open_sessions(
    heroes: &[(Team, HeroId)],
    opening: Vec<Vec<ServerMsg>>,
) -> (Vec<BotSession>, Vec<ServerMsg>) {
    let seat0_opening = opening[0].clone();
    let info = match &opening[0][0] {
        ServerMsg::MatchStart { info } => info.clone(),
        other => panic!("expected MatchStart, got {other:?}"),
    };
    let statics = MatchStatic::new(&info).expect("valid match statics");
    let mut sessions = Vec::with_capacity(heroes.len());
    for (index, messages) in opening.into_iter().enumerate() {
        let mut session = BotSession::seat(
            Arc::clone(&statics),
            SlotId(index as u8),
            Some(heroes[index].1),
            SessionOptions::default(),
        )
        .expect("seat session");
        for message in messages {
            if !matches!(message, ServerMsg::MatchStart { .. }) {
                session.ingest(message, &mut ()).expect("opening message");
            }
        }
        sessions.push(session);
    }
    (sessions, seat0_opening)
}

pub fn fold_stream(session: &mut BotSession, stream: Vec<ServerMsg>) {
    for msg in stream {
        assert!(
            !matches!(msg, ServerMsg::OrderRejected { .. }),
            "server rejected an emitted bot order: {msg:?}"
        );
        session.ingest(msg, &mut ()).expect("fold message");
    }
}

pub fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

pub fn hash_issued_order(hash: &mut u64, tick: u32, slot: SlotId, order: IssuedOrder) {
    hash_bytes(hash, &tick.to_le_bytes());
    hash_bytes(hash, &[slot.0]);
    match order.unit {
        Some(id) => {
            hash_bytes(hash, &[1]);
            hash_bytes(hash, &id.index().to_le_bytes());
            hash_bytes(hash, &id.generation().to_le_bytes());
        }
        None => hash_bytes(hash, &[0]),
    }
    hash_bytes(hash, &[u8::from(order.queue)]);
    let encoded = dotaoss_proto::encode_frame_to_vec(&order.order).expect("encode order");
    hash_bytes(hash, &encoded);
}

pub struct RunSummary {
    pub commands: Vec<(u32, SlotId, IssuedOrder)>,
    pub world_hash: u64,
    pub digest: u64,
    pub lane_creeps_seen: usize,
    pub combat_orders: usize,
    pub damage_events: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn run_match_with_bots<G, R: Bot, D: Bot>(
    game: &mut G,
    mut sessions: Vec<BotSession>,
    ticks: usize,
    seeds: [u64; 2],
    verify_admission: bool,
    radiant: &mut R,
    dire: &mut D,
    mut step: impl FnMut(&mut G, &[&[OutgoingOrder]]) -> Vec<Vec<ServerMsg>>,
    final_hash: impl FnOnce(&G) -> u64,
) -> RunSummary {
    let radiant_slots = radiant.seats().to_vec();
    let dire_slots = dire.seats().to_vec();
    let mut radiant_rng = BotRng::new(seeds[0]);
    let mut dire_rng = BotRng::new(seeds[1]);
    let mut radiant_out = Commands::for_seats(&radiant_slots).expect("radiant commands");
    let mut dire_out = Commands::for_seats(&dire_slots).expect("dire commands");

    let mut commands = Vec::new();
    let mut digest = 0xcbf2_9ce4_8422_2325_u64;
    let mut lane_creeps_seen = 0usize;
    let mut combat_orders = 0usize;
    let mut damage_events = 0usize;

    for _ in 0..ticks {
        let tick = sessions[0].current().expect("current view").tick;
        for session in &sessions {
            if let Some(view) = session.current() {
                lane_creeps_seen += view
                    .units
                    .iter()
                    .filter(|unit| dotaoss_core::kind_def(unit.kind).lane_creep)
                    .count();
            }
        }
        radiant_out.clear();
        dire_out.clear();

        let rad_refs: Vec<&BotSession> = radiant_slots
            .iter()
            .map(|slot| &sessions[usize::from(slot.0)])
            .collect();
        radiant
            .think(
                Turn {
                    tick,
                    sessions: &rad_refs,
                    rng: &mut radiant_rng,
                },
                &mut radiant_out,
            )
            .expect("radiant think");

        let dire_refs: Vec<&BotSession> = dire_slots
            .iter()
            .map(|slot| &sessions[usize::from(slot.0)])
            .collect();
        dire.think(
            Turn {
                tick,
                sessions: &dire_refs,
                rng: &mut dire_rng,
            },
            &mut dire_out,
        )
        .expect("dire think");

        let mut outgoing: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); sessions.len()];

        for (slot, order) in radiant_out.iter().chain(dire_out.iter()) {
            let idx = usize::from(slot.0);
            commands.push((tick.index(), slot, order.clone()));
            if matches!(
                order.order,
                Order::Attack { .. } | Order::Cast { .. } | Order::Use { .. }
            ) {
                combat_orders += 1;
            }
            hash_issued_order(&mut digest, tick.index(), slot, order.clone());

            let session = &mut sessions[idx];
            if verify_admission {
                let verdict = session
                    .seated()
                    .expect("seated session")
                    .check(order)
                    .expect("check admission");
                assert!(
                    !matches!(verdict, Verdict::Illegal(_)),
                    "bot emitted illegal command at tick {} slot {}: {:?} -> {:?}",
                    tick.index(),
                    slot.0,
                    order,
                    verdict
                );
            }
            if delivery(session, order.clone()) == Delivery::Send {
                let mut seat = session.seated().expect("seated session");
                let seen = seat.latest();
                seat.issue(order.clone(), seen, |wire| {
                    outgoing[idx].push(wire.clone());
                    Ok::<(), std::convert::Infallible>(())
                })
                .expect("admitted bot order must issue cleanly");
            }
        }

        let slices: Vec<&[OutgoingOrder]> = outgoing.iter().map(Vec::as_slice).collect();
        let replies = step(game, &slices);
        for (session, stream) in sessions.iter_mut().zip(replies) {
            for msg in &stream {
                if let ServerMsg::Tick(record) = msg {
                    damage_events += record
                        .events
                        .iter()
                        .filter(|ev| {
                            matches!(
                                ev,
                                dotaoss_proto::EventKind::Damaged { .. }
                                    | dotaoss_proto::EventKind::Died { .. }
                            )
                        })
                        .count();
                }
            }
            fold_stream(session, stream);
        }
    }

    let world_hash = final_hash(game);
    hash_bytes(&mut digest, &world_hash.to_le_bytes());
    RunSummary {
        commands,
        world_hash,
        digest,
        lane_creeps_seen,
        combat_orders,
        damage_events,
    }
}
