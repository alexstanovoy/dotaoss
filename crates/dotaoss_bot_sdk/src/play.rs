//! Joined-seat driver for one team. Only this feature performs wire I/O.
#[cfg(all(feature = "cli", not(target_arch = "wasm32")))]
pub mod cli;
pub mod lobby;
pub mod output;
mod seat;
pub mod seats;
use crate::{Bot, BotRng, BotSession, Commands, Turn};
#[cfg(all(feature = "cli", not(target_arch = "wasm32")))]
pub use cli::{init_tracing, write_stdout_line};
use dotaoss_client_sdk::{IssuedOrder, Seated, Transport};
use dotaoss_proto::{AbortReason, ClientMsg, Order, ServerMsg, Tick};
pub use dotaoss_replay::writer::ReplayWriter;
pub use output::{AtomicOutput, ReplayOutput};
pub use seat::{Outcome, PauseResponse, PlayError, TurnStream, play_seat};
#[cfg(not(target_arch = "wasm32"))]
pub use seat::{play_at, play_link};
pub use seats::escape_diagnostic;
use std::io;

/// Maximum buffered ticks drained when a final-turn send hits a peer-closed socket.
pub(super) const MAX_DRAIN_TICKS: usize = 1024;
/// Maximum catch-up rounds spent aligning behind connections onto the newest observed tick.
const MAX_CATCHUP_ROUNDS: usize = MAX_DRAIN_TICKS;

pub(super) fn is_peer_closed(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    )
}

#[derive(Debug, Default)]
pub struct Played {
    pub outcomes: Vec<Outcome>,
    pub orders_sent: u64,
    pub aborted: Option<AbortReason>,
    pub last_tick: Option<u32>,
}
struct Connection<T> {
    transport: T,
    stream: TurnStream,
    outcome: Option<Outcome>,
}

/// Play a stream with one connection per controlled seat, continuing past ticks dropped by a
/// real-time server.
pub fn play<T: Transport>(
    connections: Vec<(T, Seated)>,
    bot: &mut dyn Bot,
    seed: u64,
) -> io::Result<Played> {
    play_recorded(connections, bot, seed, None)
}

/// Play a stream with one connection per controlled seat, continuing past skipped ticks and
/// optionally recording the first seat's filtered stream to `recording`.
pub fn play_recorded<T: Transport>(
    connections: Vec<(T, Seated)>,
    bot: &mut dyn Bot,
    seed: u64,
    recording: Option<&mut ReplayWriter>,
) -> io::Result<Played> {
    let mut rng = BotRng::new(seed);
    let mut last: Option<Tick> = None;
    drive(connections, &[], recording, |sessions, commands| {
        let tick = sessions
            .first()
            .and_then(|session| session.current())
            .ok_or_else(|| io::Error::other("missing bot snapshot"))?
            .tick;
        if last.is_some_and(|prev| tick <= prev) {
            return Err(io::Error::other("repeated or non-increasing bot turn"));
        }
        last = Some(tick);
        let turn = Turn {
            tick,
            sessions,
            rng: &mut rng,
        };
        turn.validate(bot.seats(), commands)
            .map_err(io::Error::other)?;
        bot.think(turn, commands).map_err(io::Error::other)?;
        if commands.seats() != bot.seats() {
            return Err(io::Error::other("bot changed its seats"));
        }
        Ok(false)
    })
}

/// A deadline host may retire its controller. Returning true stops its bodies.
pub fn drive<T: Transport>(
    connections: Vec<(T, Seated)>,
    draft_frames: &[ServerMsg],
    mut recording: Option<&mut ReplayWriter>,
    mut decide: impl FnMut(&[&BotSession], &mut Commands) -> io::Result<bool>,
) -> io::Result<Played> {
    if connections.is_empty() || connections.len() > dotaoss_proto::limits::MAX_SEATS / 2 {
        return Err(io::Error::other(crate::CommandError::InvalidSeatSet));
    }
    let mut seats: Vec<_> = connections.iter().map(|(_, seat)| seat.slot).collect();
    seats.sort_unstable();
    let mut commands = Commands::for_seats(&seats).map_err(io::Error::other)?;
    if let Some(writer) = recording.as_deref_mut() {
        for frame in draft_frames {
            record_msg(writer, frame)?;
        }
    }
    let mut connections: Vec<_> = connections
        .into_iter()
        .map(|(transport, seated)| Connection {
            transport,
            stream: TurnStream::new(seated),
            outcome: None,
        })
        .collect();
    let mut result = Played::default();
    let mut last = None;
    let mut retired = false;
    for _ in 0..u32::MAX {
        for (index, connection) in connections.iter_mut().enumerate() {
            if connection.outcome.is_none() {
                let aborted = if index == 0 {
                    collect_tick(connection, recording.as_deref_mut())
                        .map_err(CollectError::into_io)?
                } else {
                    collect_tick(connection, None).map_err(CollectError::into_io)?
                };
                if let Some(reason) = aborted {
                    result.aborted = Some(reason);
                    return Ok(result);
                }
            }
        }
        if connections
            .iter()
            .all(|connection| connection.outcome.is_some())
        {
            result.outcomes = connections
                .into_iter()
                .map(|connection| {
                    connection
                        .outcome
                        .ok_or_else(|| io::Error::other("missing seat outcome"))
                })
                .collect::<io::Result<Vec<_>>>()?;
            return Ok(result);
        }
        if connections
            .iter()
            .any(|connection| connection.outcome.is_some())
        {
            continue;
        }
        let match_id = connections[0].stream.match_id();
        if match_id.is_none()
            || connections
                .iter()
                .any(|seat| seat.stream.match_id() != match_id)
        {
            return Err(io::Error::other(
                "connections belong to different teams or matches",
            ));
        }
        if connections.len() > 1 {
            let mut synchronized = false;
            for _ in 0..MAX_CATCHUP_ROUNDS {
                let newest = connections
                    .iter()
                    .filter_map(|connection| {
                        connection
                            .stream
                            .session()
                            .and_then(|session| session.current())
                            .map(|view| view.tick)
                    })
                    .max()
                    .ok_or_else(|| io::Error::other("missing bot snapshot"))?;
                let mut behind = false;
                for (index, connection) in connections.iter_mut().enumerate() {
                    if connection.outcome.is_some() {
                        continue;
                    }
                    let tick = connection
                        .stream
                        .session()
                        .and_then(|session| session.current())
                        .map(|view| view.tick);
                    if tick.is_some_and(|tick| tick < newest) {
                        behind = true;
                        let aborted = if index == 0 {
                            collect_tick(connection, recording.as_deref_mut())
                                .map_err(CollectError::into_io)?
                        } else {
                            collect_tick(connection, None).map_err(CollectError::into_io)?
                        };
                        if let Some(reason) = aborted {
                            result.aborted = Some(reason);
                            return Ok(result);
                        }
                    }
                }
                if connections
                    .iter()
                    .any(|connection| connection.outcome.is_some())
                {
                    break;
                }
                if !behind {
                    synchronized = true;
                    break;
                }
            }
            if connections
                .iter()
                .all(|connection| connection.outcome.is_some())
            {
                result.outcomes = connections
                    .into_iter()
                    .map(|connection| {
                        connection
                            .outcome
                            .ok_or_else(|| io::Error::other("missing seat outcome"))
                    })
                    .collect::<io::Result<Vec<_>>>()?;
                return Ok(result);
            }
            if connections
                .iter()
                .any(|connection| connection.outcome.is_some())
            {
                continue;
            }
            if !synchronized {
                return Err(io::Error::other(
                    "connections failed to synchronize on a common tick",
                ));
            }
        }
        let mut sessions = connections
            .iter()
            .map(|connection| {
                connection
                    .stream
                    .session()
                    .ok_or_else(|| io::Error::other("tick without a session"))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let first = sessions[0];
        // Match terms and seat ownership are immutable after the initial MatchStart.
        if last.is_none()
            && sessions.iter().any(|session| {
                session.team() != first.team() || session.statics() != first.statics()
            })
        {
            return Err(io::Error::other(
                "connections belong to different teams or matches",
            ));
        }
        let tick = sessions
            .iter()
            .filter_map(|session| session.current().map(|view| view.tick))
            .max()
            .ok_or_else(|| io::Error::other("missing bot snapshot"))?;
        result.last_tick = Some(tick.index());
        commands.clear();
        if last.is_none_or(|last| tick > last) {
            last = Some(tick);
            sessions.sort_unstable_by_key(|session| session.slot());
            retired = decide(&sessions, &mut commands)?;
            if commands.seats() != seats {
                return Err(io::Error::other("bot changed its seats"));
            }
        }
        for (index, connection) in connections.iter_mut().enumerate() {
            match send_turn(connection, &commands, &mut result, retired) {
                Ok(()) => {}
                Err(err) if is_peer_closed(&err) => {
                    let record = if index == 0 {
                        recording.as_deref_mut()
                    } else {
                        None
                    };
                    if let Some(reason) = drain_peer_closed(connection, record, err)? {
                        result.aborted = Some(reason);
                        return Ok(result);
                    }
                }
                Err(err) => return Err(err),
            }
        }
    }
    Err(io::Error::other("match exceeded the protocol tick range"))
}

fn drain_peer_closed<T: Transport>(
    connection: &mut Connection<T>,
    mut recording: Option<&mut ReplayWriter>,
    send_err: io::Error,
) -> io::Result<Option<AbortReason>> {
    for _ in 0..MAX_DRAIN_TICKS {
        match collect_tick(connection, recording.as_deref_mut()) {
            Ok(Some(reason)) => return Ok(Some(reason)),
            Ok(None) if connection.outcome.is_some() => return Ok(None),
            Ok(None) => continue,
            Err(CollectError::Record(record_err)) => return Err(record_err),
            Err(CollectError::Transport(_)) => return Err(send_err),
        }
    }
    Err(send_err)
}

fn send_turn<T: Transport>(
    connection: &mut Connection<T>,
    commands: &Commands,
    result: &mut Played,
    retired: bool,
) -> io::Result<()> {
    let mut counts = seat::IssueCounts::default();
    let send_result = (|| -> io::Result<()> {
        let session = connection
            .stream
            .session_mut()
            .ok_or_else(|| io::Error::other("tick without a session"))?;
        if retired {
            stand(&mut connection.transport, session, &mut counts)?;
        }
        let slot = session
            .slot()
            .ok_or_else(|| io::Error::other("unseated bot session"))?;
        for (_, line) in commands.lines().filter(|(seat, _)| *seat == slot) {
            connection.transport.send(&ClientMsg::Say(line.clone()))?;
        }
        for (_, action) in commands.actions().filter(|(seat, _)| *seat == slot) {
            connection.transport.send(&ClientMsg::Match(*action))?;
        }
        let orders = commands
            .iter()
            .filter(|(seat, _)| *seat == slot)
            .map(|(_, order)| order.clone());
        seat::issue_orders(
            &mut connection.transport,
            session,
            orders,
            &mut counts,
            |error| io::Error::other(error.to_string()),
            |error| error,
        )?;
        if let Some(tick) = session.end_turn() {
            connection.transport.send(&ClientMsg::Ack { tick })?;
        }
        Ok(())
    })();
    result.orders_sent += counts.sent;
    connection.stream.withheld(counts.unsent);
    connection.stream.refused(counts.refused);
    send_result
}

enum CollectError {
    Transport(io::Error),
    Record(io::Error),
}

impl CollectError {
    fn into_io(self) -> io::Error {
        match self {
            Self::Transport(err) | Self::Record(err) => err,
        }
    }
}

fn collect_tick<T: Transport>(
    connection: &mut Connection<T>,
    mut recording: Option<&mut ReplayWriter>,
) -> Result<Option<AbortReason>, CollectError> {
    let mut record_err = None;
    let next = connection.stream.receive(
        &mut connection.transport,
        &mut (),
        PauseResponse::Wait,
        |message| {
            if let Some(writer) = recording.as_deref_mut()
                && let Err(err) = record_msg(writer, message)
            {
                record_err = Some(err);
                return Err(io::Error::other("recording failed"));
            }
            Ok(())
        },
    );
    if let Some(err) = record_err {
        return Err(CollectError::Record(err));
    }
    match next {
        Ok(outcome) => {
            connection.outcome = outcome;
            Ok(None)
        }
        Err(PlayError::Aborted(reason)) => Ok(Some(reason)),
        Err(PlayError::Closed) => Err(CollectError::Transport(io::Error::other(
            "server closed before match end",
        ))),
        Err(PlayError::Io(error)) => Err(CollectError::Transport(error)),
        Err(PlayError::Session(error)) => {
            Err(CollectError::Transport(io::Error::other(error.to_string())))
        }
        Err(PlayError::Observer(never)) => match never {},
    }
}

// Retirement is a host decision, so it uses only ordinary stop orders for the controlled bodies.
fn stand(
    transport: &mut impl Transport,
    session: &mut BotSession,
    counts: &mut seat::IssueCounts,
) -> io::Result<()> {
    let stop = Order::Move {
        target: dotaoss_proto::NavTarget::None,
    };
    let hero = session.own_hero().map(|_| IssuedOrder::hero(stop));
    let courier = session
        .own_courier()
        .map(|unit| IssuedOrder::courier(unit.id, stop));
    seat::issue_orders(
        transport,
        session,
        [hero, courier].into_iter().flatten(),
        counts,
        |error| io::Error::other(error.to_string()),
        |error| error,
    )
}

fn record_msg(writer: &mut ReplayWriter, msg: &ServerMsg) -> io::Result<()> {
    writer.record(&dotaoss_proto::ReplayRecord::Msg(msg.clone()));
    if writer.is_truncated() {
        let cause = writer
            .last_error()
            .unwrap_or("recording cap reached or write failed");
        return Err(io::Error::other(format!(
            "recording failed ({cause}); recording was not published"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod recording_tests {
    use super::*;
    #[test]
    fn recording_uses_replay_writer_and_surfaces_cap_truncation() {
        let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false).unwrap();
        record_msg(&mut writer, &ServerMsg::Ping).unwrap();
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated);
        let replay = buffers.expect("buffered replay").replay;
        let expected_preamble = dotaoss_proto::encode_replay_header(
            dotaoss_proto::ReplayHeader::current(dotaoss_core::BUILD_ID),
        );
        assert!(replay.starts_with(&expected_preamble));

        let mut capped = ReplayWriter::buffered_with_keyframes(Some(64), false, false).unwrap();
        let mut hit_cap = None;
        for _ in 0..32 {
            if let Err(err) = record_msg(&mut capped, &ServerMsg::Ping) {
                hit_cap = Some(err);
                break;
            }
        }
        let err = hit_cap.expect("small byte cap should surface as an error");
        assert!(err.to_string().contains("size cap"), "err={err}");
        assert!(capped.finish());
    }

    #[test]
    fn drive_survives_locally_refused_order_and_plays_to_completion() {
        use dotaoss_client_sdk::test_fixtures::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{
            ItemSlot, MatchStats, PlayerId, SlotId, Team, TickMode, Ticks, UnitKind,
        };
        use std::collections::VecDeque;

        struct Scripted {
            inbound: VecDeque<ServerMsg>,
            outbound: Vec<ClientMsg>,
        }
        impl Transport for Scripted {
            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                Ok(self.inbound.pop_front())
            }
            fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
                self.outbound.push(msg.clone());
                Ok(())
            }
        }

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.items = vec![None; dotaoss_proto::limits::HERO_ITEM_SLOTS];
        let view = view_at(1, vec![hero]);
        let transport = Scripted {
            inbound: VecDeque::from([
                ServerMsg::MatchStart {
                    info: Box::new(info),
                },
                ServerMsg::Tick(Box::new(side_record(view))),
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::new(1),
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(hero_id),
            rejoin: None,
        };
        let played = drive(
            vec![(transport, seated)],
            &[],
            None,
            |_sessions, commands| {
                commands
                    .push(
                        SlotId::of::<0>(),
                        IssuedOrder::hero(Order::Use {
                            slot: ItemSlot::of::<0>(),
                            target: dotaoss_proto::Target::None,
                        }),
                    )
                    .map_err(io::Error::other)?;
                commands
                    .push(
                        SlotId::of::<0>(),
                        IssuedOrder::hero(Order::Move {
                            target: dotaoss_proto::NavTarget::None,
                        }),
                    )
                    .map_err(io::Error::other)?;
                Ok(false)
            },
        )
        .expect("refused order must not abort drive");
        assert_eq!(played.outcomes.len(), 1);
        assert_eq!(played.outcomes[0].winner, Team::Radiant);
        assert_eq!(played.outcomes[0].rejections, 1);
        assert_eq!(played.orders_sent, 1);
    }

    #[test]
    fn drive_drains_buffered_ticks_to_match_over_preserves_counts_and_handles_negative_cases() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{
            ItemSlot, MatchStats, PlayerId, SlotId, Team, TickMode, Ticks, UnitKind,
        };
        use std::collections::VecDeque;

        struct FaultTransport {
            inbound: VecDeque<io::Result<Option<ServerMsg>>>,
            fail_send_after: usize,
            send_error: io::ErrorKind,
            sends: usize,
        }

        impl Transport for FaultTransport {
            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                self.inbound.pop_front().unwrap_or(Ok(None))
            }
            fn send(&mut self, _: &ClientMsg) -> io::Result<()> {
                if self.sends >= self.fail_send_after {
                    return Err(io::Error::new(self.send_error, "peer closed on send"));
                }
                self.sends += 1;
                Ok(())
            }
        }

        let make_view = |tick: u32| {
            let mut hero = unit_row(1, UnitKind::Hero, 600);
            hero.owner = Some(SlotId::of::<0>());
            let mut view = view_at(tick, vec![hero]);
            view.viewer = Some(Team::Radiant);
            view.players[0].unit = Some(view.units[0].id);
            ServerMsg::Tick(Box::new(side_record(view)))
        };
        let make_seated = || {
            let info = test_match_info();
            let hero_id = info.picks[0].hero;
            (
                info,
                Seated {
                    player: PlayerId(1),
                    slot: SlotId::of::<0>(),
                    tick_rate: 30,
                    mode: TickMode::Lockstep,
                    hero: Some(hero_id),
                    rejoin: None,
                },
            )
        };

        // Case 1: [Tick 1, Tick 2, MatchOver] (realtime 1-tick lag); first order succeeds,
        // refused order counted, Ack fails with BrokenPipe -> drain loops past Tick 2,
        // returns MatchOver, records MatchOver to replay, and preserves counts.
        let (info, seated) = make_seated();
        let transport = FaultTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(1))),
                Ok(Some(make_view(2))),
                Ok(Some(ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::new(2),
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                })),
            ]),
            fail_send_after: 1, // allow 1st Move order, fail Ack with BrokenPipe
            send_error: io::ErrorKind::BrokenPipe,
            sends: 0,
        };
        let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false).unwrap();
        let played = drive(
            vec![(transport, seated)],
            &[],
            Some(&mut writer),
            |_sessions, commands| {
                commands
                    .push(
                        SlotId::of::<0>(),
                        IssuedOrder::hero(Order::Use {
                            slot: ItemSlot::of::<0>(),
                            target: dotaoss_proto::Target::None,
                        }),
                    )
                    .map_err(io::Error::other)?;
                commands
                    .push(
                        SlotId::of::<0>(),
                        IssuedOrder::hero(Order::Move {
                            target: dotaoss_proto::NavTarget::None,
                        }),
                    )
                    .map_err(io::Error::other)?;
                Ok(false)
            },
        )
        .expect("drain past buffered Tick 2 to MatchOver");
        assert_eq!(played.outcomes.len(), 1);
        assert_eq!(played.outcomes[0].winner, Team::Radiant);
        assert_eq!(played.outcomes[0].ticks, 2);
        assert_eq!(
            played.outcomes[0].rejections, 1,
            "refusal count on final turn must be preserved"
        );
        assert_eq!(
            played.orders_sent, 1,
            "sent order count on final turn must be preserved"
        );
        let (stats, bufs) = writer.finish_buffered();
        assert!(!stats.truncated);
        assert!(bufs.is_some());

        // Case 2: ConnectionAborted + buffered [Tick 2, MatchAborted] -> returns aborted cleanly.
        let (info, seated) = make_seated();
        let transport = FaultTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(1))),
                Ok(Some(make_view(2))),
                Ok(Some(ServerMsg::MatchAborted {
                    reason: AbortReason::TimeLimit,
                    stats: None,
                })),
            ]),
            fail_send_after: 0,
            send_error: io::ErrorKind::ConnectionAborted,
            sends: 0,
        };
        let played = drive(vec![(transport, seated)], &[], None, |_, _| Ok(false))
            .expect("ConnectionAborted drains to MatchAborted");
        assert_eq!(played.aborted, Some(AbortReason::TimeLimit));

        // Case 3: Drain hits only [Tick 2] + EOF -> returns original BrokenPipe error.
        let (info, seated) = make_seated();
        let transport = FaultTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(1))),
                Ok(Some(make_view(2))),
                Ok(None),
            ]),
            fail_send_after: 0,
            send_error: io::ErrorKind::BrokenPipe,
            sends: 0,
        };
        let err = drive(vec![(transport, seated)], &[], None, |_, _| Ok(false))
            .expect_err("EOF without MatchOver must return original BrokenPipe");
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);

        // Case 4: Drain hits transport read error -> returns original ConnectionReset error.
        let (info, seated) = make_seated();
        let transport = FaultTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(1))),
                Err(io::Error::new(io::ErrorKind::TimedOut, "read timed out")),
            ]),
            fail_send_after: 0,
            send_error: io::ErrorKind::ConnectionReset,
            sends: 0,
        };
        let err = drive(vec![(transport, seated)], &[], None, |_, _| Ok(false))
            .expect_err("read failure during drain must return original send error");
        assert_eq!(err.kind(), io::ErrorKind::ConnectionReset);

        // Case 5: Recording truncation error during drain must NOT be masked by BrokenPipe.
        // Give the writer enough headroom for MatchStart + Tick 1 (even uncompressed staged blocks)
        // so decide() runs and triggers BrokenPipe on Ack, then overflow the cap during the drain.
        let (info, seated) = make_seated();
        let mut probe = ReplayWriter::buffered_with_keyframes(None, false, false).unwrap();
        record_msg(
            &mut probe,
            &ServerMsg::MatchStart {
                info: Box::new(test_match_info()),
            },
        )
        .unwrap();
        record_msg(&mut probe, &make_view(1)).unwrap();
        let (probe_stats, _) = probe.finish_buffered();
        let cap_past_tick_1 = (dotaoss_proto::REPLAY_HEADER_LEN as u64)
            .saturating_add(probe_stats.unpacked_bytes)
            .saturating_add(64);
        let mut inbound = VecDeque::new();
        inbound.push_back(Ok(Some(ServerMsg::MatchStart {
            info: Box::new(info),
        })));
        inbound.push_back(Ok(Some(make_view(1))));
        // Enqueue enough distinct ticks in the drain to overflow the cap past Tick 1.
        for t in 2..=512 {
            inbound.push_back(Ok(Some(make_view(t))));
        }
        inbound.push_back(Ok(Some(ServerMsg::MatchOver {
            winner: Team::Radiant,
            stats: MatchStats {
                duration: Ticks::new(512),
                leaves: Vec::new(),
                slots: Vec::new(),
            },
        })));
        let transport = FaultTransport {
            inbound,
            fail_send_after: 0,
            send_error: io::ErrorKind::BrokenPipe,
            sends: 0,
        };
        let mut capped =
            ReplayWriter::buffered_with_keyframes(Some(cap_past_tick_1), false, false).unwrap();
        let mut decided = 0u32;
        let err = drive(vec![(transport, seated)], &[], Some(&mut capped), |_, _| {
            decided += 1;
            Ok(false)
        })
        .expect_err("recording error during drain must surface instead of BrokenPipe");
        assert_eq!(
            decided, 1,
            "decide must run on Tick 1 so the cap trips during the drain, not before it"
        );
        assert!(
            err.to_string().contains("recording failed"),
            "expected recording failure, got: {err}"
        );
    }

    #[test]
    fn play_continues_past_skipped_tick_to_match_over() {
        use dotaoss_client_sdk::test_fixtures::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{MatchStats, PlayerId, SlotId, Team, TickMode, Ticks, UnitKind};
        use std::collections::VecDeque;

        struct QueueTransport(VecDeque<ServerMsg>);
        impl Transport for QueueTransport {
            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                Ok(self.0.pop_front())
            }
            fn send(&mut self, _: &ClientMsg) -> io::Result<()> {
                Ok(())
            }
        }
        struct CountingBot {
            seats: [SlotId; 1],
            memory: crate::memory::Memory,
            turns: u32,
        }
        impl crate::Bot for CountingBot {
            fn seats(&self) -> &[SlotId] {
                &self.seats
            }
            fn think(
                &mut self,
                turn: crate::Turn<'_>,
                out: &mut crate::Commands,
            ) -> Result<(), crate::BotError> {
                let session = turn.validate(&self.seats, out)?;
                let _ = self.memory.observe(session).map_err(crate::BotError::new)?;
                self.turns += 1;
                Ok(())
            }
        }

        let mut info = test_match_info();
        info.mode = TickMode::Realtime;
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Realtime,
            hero: Some(info.picks[0].hero),
            rejoin: None,
        };
        let mut inbound = VecDeque::new();
        inbound.push_back(ServerMsg::MatchStart {
            info: Box::new(info),
        });
        for tick in 1..=21 {
            if tick == 10 {
                continue;
            }
            let mut hero = unit_row(1, UnitKind::Hero, 600);
            hero.owner = Some(SlotId::of::<0>());
            let mut view = view_at(tick, vec![hero]);
            view.viewer = Some(Team::Radiant);
            view.players[0].unit = Some(view.units[0].id);
            inbound.push_back(ServerMsg::Tick(Box::new(side_record(view))));
        }
        inbound.push_back(ServerMsg::MatchOver {
            winner: Team::Radiant,
            stats: MatchStats {
                duration: Ticks::new(21),
                leaves: Vec::new(),
                slots: Vec::new(),
            },
        });
        let mut bot = CountingBot {
            seats: [SlotId::of::<0>()],
            memory: crate::memory::Memory::new(),
            turns: 0,
        };
        let played = play(vec![(QueueTransport(inbound), seated)], &mut bot, 7)
            .expect("live runner must continue after a skipped tick");
        assert_eq!(played.outcomes.len(), 1);
        assert_eq!(played.outcomes[0].winner, Team::Radiant);
        assert_eq!(bot.turns, 20);
    }

    #[test]
    fn play_synchronizes_multi_connection_staggered_tick_skips() {
        use dotaoss_client_sdk::test_fixtures::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{
            HeroId, MatchStats, Pick, PlayerId, SlotId, Team, TickMode, Ticks, UnitKind,
        };
        use std::collections::VecDeque;

        struct QueueTransport(VecDeque<ServerMsg>);
        impl Transport for QueueTransport {
            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                Ok(self.0.pop_front())
            }
            fn send(&mut self, _: &ClientMsg) -> io::Result<()> {
                Ok(())
            }
        }
        struct TeamBot {
            seats: [SlotId; 2],
            memory: crate::memory::Memory,
            ticks: Vec<u32>,
        }
        impl crate::Bot for TeamBot {
            fn seats(&self) -> &[SlotId] {
                &self.seats
            }
            fn think(
                &mut self,
                turn: crate::Turn<'_>,
                out: &mut crate::Commands,
            ) -> Result<(), crate::BotError> {
                turn.validate(&self.seats, out)?;
                let snap = self
                    .memory
                    .observe_team(turn.sessions)
                    .map_err(crate::BotError::new)?;
                self.ticks.push(snap.tick);
                Ok(())
            }
        }

        let make_two_seat_info = || {
            let mut info = test_match_info();
            info.mode = TickMode::Realtime;
            info.picks.push(Pick {
                slot: SlotId::of::<1>(),
                team: Team::Radiant,
                hero: HeroId::AXE,
            });
            info
        };

        let make_tick = |tick: u32| {
            let mut hero0 = unit_row(1, UnitKind::Hero, 600);
            hero0.owner = Some(SlotId::of::<0>());
            let mut hero1 = unit_row(2, UnitKind::Hero, 600);
            hero1.owner = Some(SlotId::of::<1>());
            hero1.hero = Some(HeroId::AXE);
            let mut view = view_at(tick, vec![hero0, hero1]);
            view.viewer = Some(Team::Radiant);
            view.players[0].unit = Some(view.units[0].id);
            let mut p1 = view.players[0].clone();
            p1.slot = SlotId::of::<1>();
            p1.hero = HeroId::AXE;
            p1.unit = Some(view.units[1].id);
            view.players.push(p1);
            ServerMsg::Tick(Box::new(side_record(view)))
        };

        let build_connections = |skip0: &[u32], skip1: &[u32], end0: ServerMsg, end1: ServerMsg| {
            let info = make_two_seat_info();
            let mut q0 = VecDeque::new();
            let mut q1 = VecDeque::new();
            q0.push_back(ServerMsg::MatchStart {
                info: Box::new(info.clone()),
            });
            q1.push_back(ServerMsg::MatchStart {
                info: Box::new(info.clone()),
            });
            for tick in 1..=21 {
                if !skip0.contains(&tick) {
                    q0.push_back(make_tick(tick));
                }
                if !skip1.contains(&tick) {
                    q1.push_back(make_tick(tick));
                }
            }
            q0.push_back(end0);
            q1.push_back(end1);
            let s0 = Seated {
                player: PlayerId(1),
                slot: SlotId::of::<0>(),
                tick_rate: 30,
                mode: TickMode::Realtime,
                hero: Some(info.picks[0].hero),
                rejoin: None,
            };
            let s1 = Seated {
                player: PlayerId(2),
                slot: SlotId::of::<1>(),
                tick_rate: 30,
                mode: TickMode::Realtime,
                hero: Some(info.picks[1].hero),
                rejoin: None,
            };
            vec![(QueueTransport(q0), s0), (QueueTransport(q1), s1)]
        };

        let match_over = || ServerMsg::MatchOver {
            winner: Team::Radiant,
            stats: MatchStats {
                duration: Ticks::new(21),
                leaves: Vec::new(),
                slots: Vec::new(),
            },
        };

        // Case 1: Only the second connection skips tick 10.
        let mut bot = TeamBot {
            seats: [SlotId::of::<0>(), SlotId::of::<1>()],
            memory: crate::memory::Memory::new(),
            ticks: Vec::new(),
        };
        let played = play(
            build_connections(&[], &[10], match_over(), match_over()),
            &mut bot,
            7,
        )
        .expect("second-connection tick skip must synchronize cleanly");
        assert_eq!(played.outcomes.len(), 2);
        assert!(played.outcomes.iter().all(|o| o.winner == Team::Radiant));
        assert_eq!(bot.ticks.len(), 20);
        assert!(!bot.ticks.contains(&10));
        assert!(bot.ticks.windows(2).all(|w| w[1] > w[0]));

        // Case 2: Only the first connection skips tick 10 (with replay recording enabled).
        let mut bot = TeamBot {
            seats: [SlotId::of::<0>(), SlotId::of::<1>()],
            memory: crate::memory::Memory::new(),
            ticks: Vec::new(),
        };
        let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false).unwrap();
        let played = play_recorded(
            build_connections(&[10], &[], match_over(), match_over()),
            &mut bot,
            7,
            Some(&mut writer),
        )
        .expect("first-connection tick skip must synchronize cleanly");
        assert_eq!(played.outcomes.len(), 2);
        assert_eq!(bot.ticks.len(), 20);
        assert!(!bot.ticks.contains(&10));
        let (rec_stats, bufs) = writer.finish_buffered();
        assert!(!rec_stats.truncated);
        assert!(bufs.is_some());

        // Case 3: Chained staggered skips (conn 0 skips 10, conn 1 skips 11) plus MatchOver on
        // conn 1 skipping tick 21.
        let mut bot = TeamBot {
            seats: [SlotId::of::<0>(), SlotId::of::<1>()],
            memory: crate::memory::Memory::new(),
            ticks: Vec::new(),
        };
        let played = play(
            build_connections(&[10], &[11, 21], match_over(), match_over()),
            &mut bot,
            7,
        )
        .expect("chained staggered skips and MatchOver during catch-up must succeed");
        assert_eq!(played.outcomes.len(), 2);
        assert!(!bot.ticks.contains(&10));
        assert!(!bot.ticks.contains(&11));
        assert!(!bot.ticks.contains(&21));
        assert_eq!(bot.ticks.len(), 18);

        // Case 4: Abort arriving on a behind connection during catch-up returns aborted cleanly.
        let info = make_two_seat_info();
        let q0 = VecDeque::from([
            ServerMsg::MatchStart {
                info: Box::new(info.clone()),
            },
            make_tick(1),
            make_tick(2),
            ServerMsg::MatchAborted {
                reason: AbortReason::TimeLimit,
                stats: None,
            },
        ]);
        let q1 = VecDeque::from([
            ServerMsg::MatchStart {
                info: Box::new(info.clone()),
            },
            make_tick(1),
            make_tick(3),
            ServerMsg::MatchAborted {
                reason: AbortReason::TimeLimit,
                stats: None,
            },
        ]);
        let s0 = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Realtime,
            hero: Some(info.picks[0].hero),
            rejoin: None,
        };
        let s1 = Seated {
            player: PlayerId(2),
            slot: SlotId::of::<1>(),
            tick_rate: 30,
            mode: TickMode::Realtime,
            hero: Some(info.picks[1].hero),
            rejoin: None,
        };
        let mut bot = TeamBot {
            seats: [SlotId::of::<0>(), SlotId::of::<1>()],
            memory: crate::memory::Memory::new(),
            ticks: Vec::new(),
        };
        let played = play(
            vec![(QueueTransport(q0), s0), (QueueTransport(q1), s1)],
            &mut bot,
            7,
        )
        .expect("abort during catch-up must return aborted outcome");
        assert_eq!(played.aborted, Some(AbortReason::TimeLimit));

        // Case 5: Perpetual leapfrogging hits the catch-up upper bound and errors cleanly.
        let mut lq0 = VecDeque::new();
        let mut lq1 = VecDeque::new();
        lq0.push_back(ServerMsg::MatchStart {
            info: Box::new(info.clone()),
        });
        lq1.push_back(ServerMsg::MatchStart {
            info: Box::new(info.clone()),
        });
        for round in 0..=(MAX_CATCHUP_ROUNDS as u32 + 2) {
            lq0.push_back(make_tick(round * 2 + 1));
            lq1.push_back(make_tick(round * 2 + 2));
        }
        let ls0 = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Realtime,
            hero: Some(info.picks[0].hero),
            rejoin: None,
        };
        let ls1 = Seated {
            player: PlayerId(2),
            slot: SlotId::of::<1>(),
            tick_rate: 30,
            mode: TickMode::Realtime,
            hero: Some(info.picks[1].hero),
            rejoin: None,
        };
        let mut bot = TeamBot {
            seats: [SlotId::of::<0>(), SlotId::of::<1>()],
            memory: crate::memory::Memory::new(),
            ticks: Vec::new(),
        };
        let err = play(
            vec![(QueueTransport(lq0), ls0), (QueueTransport(lq1), ls1)],
            &mut bot,
            7,
        )
        .expect_err("unbounded leapfrogging must hit the catch-up cap");
        assert!(
            err.to_string().contains("synchronize"),
            "unexpected error: {err}"
        );
    }
}
