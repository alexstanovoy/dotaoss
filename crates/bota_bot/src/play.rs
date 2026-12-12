//! Joined-seat driver for one team. Only this feature performs wire I/O.
pub mod lobby;
use crate::{Bot, BotRng, Commands, Turn, orders::{Delivery, delivery}};
use bota_client_core::IssuedOrder;
use bota_client_core::{ClientSession, Ingested, Outcome, Seat, Seated, SessionOptions, Transport};
use bota_proto::{AbortReason, ClientMsg, Order, ServerMsg, Target};
use std::io;

#[derive(Debug, Default)]
pub struct Played {
    pub outcomes: Vec<Outcome>,
    pub orders_sent: u64,
    pub aborted: Option<AbortReason>,
    pub last_tick: Option<u32>,
}
struct Connection<T> {
    transport: T,
    seat: Seat,
    seated: Seated,
    outcome: Option<Outcome>,
    rejections: u32,
    unsent: u32,
}


/// Play a lossless stream with one connection per controlled seat.
pub fn play<T: Transport>(connections: Vec<(T, Seated)>, bot: &mut dyn Bot, seed: u64) -> io::Result<Played> {
    let mut rng = BotRng::new(seed);
    let mut expected = None;
    drive(connections, &[], None, |sessions, commands| {
        let tick = sessions[0].current().expect("completed tick").tick;
        if expected.is_some_and(|next| next != tick) {
            return Err(io::Error::other("repeated or missing bot turn"));
        }
        expected = tick.checked_add(1);
        let turn = Turn { tick, sessions, rng: &mut rng };
        turn.validate(bot.seats(), commands).map_err(io::Error::other)?;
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
    recording: Option<&mut dyn io::Write>,
    mut decide: impl FnMut(&[&ClientSession], &mut Commands) -> io::Result<bool>,
) -> io::Result<Played> {
    let mut seats: Vec<_> = connections.iter().map(|(_, seat)| seat.slot).collect();
    seats.sort_unstable();
    let mut commands = Commands::for_seats(&seats).map_err(io::Error::other)?;
    let mut recording = recording.map(Recording::new);
    if let Some(writer) = recording.as_mut() {
        writer.record(&bota_proto::ReplayRecord::Header(
            bota_proto::ReplayHeader::new(bota_core::WIRE_FINGERPRINT),
        ))?;
        for frame in draft_frames {
            writer.record(&bota_proto::ReplayRecord::Msg(frame.clone()))?;
        }
    }
    let mut connections: Vec<_> = connections.into_iter().map(|(transport, seated)| Connection {
            transport,
            seat: Seat::new(seated, SessionOptions::default()),
            seated,
            outcome: None,
            rejections: 0,
            unsent: 0,
        }).collect();
    let mut result = Played::default();
    let mut last = None;
    let mut retired = false;
    for _ in 0..u32::MAX {
        for (index, connection) in connections.iter_mut().enumerate() {
            if connection.outcome.is_none() {
                let aborted = if index == 0 {
                    collect_tick(connection, &mut recording)?
                } else {
                    collect_tick(connection, &mut None)?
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
                .map(|connection| connection.outcome.expect("all seats ended"))
                .collect();
            return Ok(result);
        }
        if connections
            .iter()
            .any(|connection| connection.outcome.is_some())
        {
            continue;
        }
        let mut sessions = connections.iter().map(|connection| connection.seat.session()
            .ok_or_else(|| io::Error::other("tick without a session"))).collect::<io::Result<Vec<_>>>()?;
        let first = sessions[0];
        if sessions.iter().any(|session| session.team() != first.team() || session.statics() != first.statics()) {
            return Err(io::Error::other("connections belong to different teams or matches"));
        }
        let tick = sessions.iter().filter_map(|session| session.current().map(|view| view.tick))
            .max().ok_or_else(|| io::Error::other("missing bot snapshot"))?;
        result.last_tick = Some(tick);
        commands.clear();
        if last.is_none_or(|last| tick > last) {
            last = Some(tick);
            sessions.sort_unstable_by_key(|session| session.slot());
            retired = decide(&sessions, &mut commands)?;
            if commands.seats() != seats {
                return Err(io::Error::other("bot changed its seats"));
            }
        }
        for connection in &mut connections {
            send_turn(connection, &commands, &mut result, retired)?;
        }
    }
    Err(io::Error::other("match exceeded the protocol tick range"))
}

fn send_turn<T: Transport>(
    connection: &mut Connection<T>,
    commands: &Commands,
    result: &mut Played,
    retired: bool,
) -> io::Result<()> {
    let session = connection.seat.session_mut().expect("a complete tick");
    if retired {
        stand(&mut connection.transport, session, result)?;
    }
    let slot = connection.seated.slot;
    for (_, line) in commands.lines().filter(|(seat, _)| *seat == slot) {
        connection.transport.send(&ClientMsg::Say(line.clone()))?;
    }
    for (_, &order) in commands.iter().filter(|(seat, _)| *seat == slot) {
            match delivery(session, order) {
                Delivery::Send => {}
                Delivery::Bodiless => {
                    connection.unsent = connection.unsent.saturating_add(1);
                    continue;
                }
                Delivery::Repeat => continue,
            }
            let outgoing = session
                .issue(order)
                .map_err(|error| io::Error::other(error.to_string()))?;
            connection.transport.send(&outgoing.message())?;
            result.orders_sent += 1;
    }
    if let Some(tick) = session.end_turn() {
        connection.transport.send(&ClientMsg::Ack { tick })?;
    }
    Ok(())
}

fn collect_tick<T: Transport>(
    connection: &mut Connection<T>,
    recording: &mut Option<Recording<'_>>,
) -> io::Result<Option<AbortReason>> {
    for _ in 0..65536 {
        let message = connection
            .transport
            .recv()?
            .ok_or_else(|| io::Error::other("server closed before match end"))?;
        if (connection.seat.session().is_some() || matches!(message, ServerMsg::MatchStart { .. }))
            && let Some(writer) = recording.as_mut()
        {
            writer.record(&bota_proto::ReplayRecord::Msg(message.clone()))?;
        }
        match connection
            .seat
            .ingest(message, &mut ())
            .map_err(|error| io::Error::other(error.to_string()))?
        {
            Ingested::TickComplete { .. } => return Ok(None),
            Ingested::Aborted { reason, .. } => return Ok(Some(reason)),
            Ingested::Rejected { .. } => {
                connection.rejections = connection.rejections.saturating_add(1)
            }
            Ingested::Passed(message) if matches!(*message, ServerMsg::Ping) => {
                connection.transport.send(&ClientMsg::Pong)?
            }
            Ingested::Resumed { resend } => {
                for order in resend {
                    connection.transport.send(&order.message())?;
                }
            }
            Ingested::Over { winner, .. } => {
                let session = connection.seat.session().expect("end after start");
                connection.outcome = Some(Outcome {
                    slot: connection.seated.slot,
                    team: session.team(),
                    winner,
                    ticks: session.current().map_or(0, |view| view.tick),
                    rejections: connection.rejections,
                    unsent_while_dead: connection.unsent,
                });
                return Ok(None);
            }
            _ => {}
        }
    }
    Err(io::Error::other(
        "server sent too many messages without a complete tick",
    ))
}

// Retirement is a host decision, so it uses only ordinary stop orders for the controlled bodies.
fn stand(
    transport: &mut impl Transport,
    session: &mut ClientSession,
    result: &mut Played,
) -> io::Result<()> {
    let stop = Order::Move {
        target: Target::None,
    };
    let hero = session.own_hero().map(|_| IssuedOrder::hero(stop));
    let courier = session
        .own_courier()
        .map(|unit| IssuedOrder::courier(unit.id, stop));
    for order in [hero, courier].into_iter().flatten() {
        if session.ledger().repeats(order) {
            continue;
        }
        let outgoing = session
            .issue(order)
            .map_err(|error| io::Error::other(error.to_string()))?;
        transport.send(&outgoing.message())?;
        result.orders_sent += 1;
    }
    Ok(())
}

const MAX_RECORDING_BYTES: u64 = 1 << 30;
const MAX_RECORDING_FRAMES: u64 = 1 << 20;
struct Recording<'a> {
    writer: &'a mut dyn io::Write,
    bytes: u64,
    frames: u64,
    max_bytes: u64,
    max_frames: u64,
}
impl<'a> Recording<'a> {
    fn new(writer: &'a mut dyn io::Write) -> Self {
        Self {
            writer,
            bytes: 0,
            frames: 0,
            max_bytes: MAX_RECORDING_BYTES,
            max_frames: MAX_RECORDING_FRAMES,
        }
    }
    fn record(&mut self, record: &bota_proto::ReplayRecord) -> io::Result<()> {
        if self.frames >= self.max_frames {
            return Err(io::Error::other(
                "recording frame cap reached; recording was not published",
            ));
        }
        let frame = bota_proto::encode_frame_to_vec(record).map_err(io::Error::other)?;
        let bytes = self
            .bytes
            .checked_add(frame.len() as u64)
            .filter(|&bytes| bytes <= self.max_bytes)
            .ok_or_else(|| {
                io::Error::other("recording byte cap reached; recording was not published")
            })?;
        self.writer.write_all(&frame)?;
        self.bytes = bytes;
        self.frames += 1;
        Ok(())
    }
}
#[cfg(test)]
mod recording_tests {
    use super::*;
    #[test]
    fn recording_limits_stop_before_writing_an_excess_frame_or_byte() {
        let record = bota_proto::ReplayRecord::Header(bota_proto::ReplayHeader::new(
            bota_core::WIRE_FINGERPRINT,
        ));
        for byte_cap in [false, true] {
            let mut bytes = Vec::new();
            let size = {
                let mut writer = Recording::new(&mut bytes);
                if byte_cap {
                    writer.max_bytes =
                        bota_proto::encode_frame_to_vec(&record).unwrap().len() as u64;
                } else {
                    writer.max_frames = 1;
                }
                writer.record(&record).unwrap();
                let size = writer.bytes;
                let error = writer.record(&record).unwrap_err();
                assert!(error.to_string().contains(if byte_cap {
                    "byte cap"
                } else {
                    "frame cap"
                }));
                assert_eq!(writer.frames, 1);
                assert_eq!(writer.bytes, size);
                size
            };
            assert_eq!(bytes.len() as u64, size);
        }
    }
}
