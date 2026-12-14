//! Joined-seat driver for one team. Only this feature performs wire I/O.
pub mod lobby;
use crate::{
    Bot, BotRng, Commands, Turn,
    orders::{Delivery, delivery},
};
use dotaoss_client::IssuedOrder;
use dotaoss_client::{
    ClientSession, Outcome, PauseResponse, PlayError, Seated, Transport, TurnStream,
};
use dotaoss_proto::{AbortReason, ClientMsg, Order, ServerMsg, Target};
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
    stream: TurnStream,
    outcome: Option<Outcome>,
}

/// Play a lossless stream with one connection per controlled seat.
pub fn play<T: Transport>(
    connections: Vec<(T, Seated)>,
    bot: &mut dyn Bot,
    seed: u64,
) -> io::Result<Played> {
    let mut rng = BotRng::new(seed);
    let mut expected = None;
    drive(connections, &[], None, |sessions, commands| {
        let tick = sessions[0].current().expect("completed tick").tick;
        if expected.is_some_and(|next| next != tick) {
            return Err(io::Error::other("repeated or missing bot turn"));
        }
        expected = tick.checked_add(1);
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
    recording: Option<&mut dyn io::Write>,
    mut decide: impl FnMut(&[&ClientSession], &mut Commands) -> io::Result<bool>,
) -> io::Result<Played> {
    if connections.is_empty() || connections.len() > dotaoss_proto::limits::MAX_SEATS / 2 {
        return Err(io::Error::other(crate::CommandError::InvalidSeatSet));
    }
    let mut seats: Vec<_> = connections.iter().map(|(_, seat)| seat.slot).collect();
    seats.sort_unstable();
    let mut commands = Commands::for_seats(&seats).map_err(io::Error::other)?;
    let mut recording = recording.map(Recording::new);
    if let Some(writer) = recording.as_mut() {
        writer.record(&dotaoss_proto::ReplayRecord::Header(
            dotaoss_proto::ReplayHeader::new(dotaoss_core::WIRE_FINGERPRINT),
        ))?;
        for frame in draft_frames {
            writer.record(&dotaoss_proto::ReplayRecord::Msg(frame.clone()))?;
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
    let session = connection.stream.session_mut().expect("a complete tick");
    if retired {
        stand(&mut connection.transport, session, result)?;
    }
    let slot = session.slot().expect("joined seat");
    let mut unsent = 0;
    for (_, line) in commands.lines().filter(|(seat, _)| *seat == slot) {
        connection.transport.send(&ClientMsg::Say(line.clone()))?;
    }
    for (_, &order) in commands.iter().filter(|(seat, _)| *seat == slot) {
        match delivery(session, order) {
            Delivery::Send => {}
            Delivery::Bodiless => {
                unsent += 1;
                continue;
            }
            Delivery::Repeat => continue,
        }
        let mut seat = session
            .seated()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let seen = seat.latest();
        seat.issue(order, seen, |outgoing| {
            connection.transport.send(&outgoing.message())
        })
        .map_err(|error| match error {
            dotaoss_client::SubmitError::Enqueue(err) => err,
            dotaoss_client::SubmitError::Issue(err) => io::Error::other(err.to_string()),
        })?;
        result.orders_sent += 1;
    }
    if let Some(tick) = session.end_turn() {
        connection.transport.send(&ClientMsg::Ack { tick })?;
    }
    connection.stream.withheld(unsent);
    Ok(())
}

fn collect_tick<T: Transport>(
    connection: &mut Connection<T>,
    recording: &mut Option<Recording<'_>>,
) -> io::Result<Option<AbortReason>> {
    let next = connection.stream.receive(
        &mut connection.transport,
        &mut (),
        PauseResponse::Wait,
        |message| {
            if let Some(writer) = recording.as_mut() {
                writer.record(&dotaoss_proto::ReplayRecord::Msg(message.clone()))?;
            }
            Ok(())
        },
    );
    match next {
        Ok(outcome) => {
            connection.outcome = outcome;
            Ok(None)
        }
        Err(PlayError::Aborted(reason)) => Ok(Some(reason)),
        Err(PlayError::Closed) => Err(io::Error::other("server closed before match end")),
        Err(PlayError::Io(error)) => Err(error),
        Err(PlayError::Session(error)) => Err(io::Error::other(error.to_string())),
        Err(PlayError::Observer(never)) => match never {},
    }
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
        let mut seat = session
            .seated()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let seen = seat.latest();
        seat.issue(order, seen, |outgoing| transport.send(&outgoing.message()))
            .map_err(|error| match error {
                dotaoss_client::SubmitError::Enqueue(err) => err,
                dotaoss_client::SubmitError::Issue(err) => io::Error::other(err.to_string()),
            })?;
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
    fn record(&mut self, record: &dotaoss_proto::ReplayRecord) -> io::Result<()> {
        if self.frames >= self.max_frames {
            return Err(io::Error::other(
                "recording frame cap reached; recording was not published",
            ));
        }
        let frame = dotaoss_proto::encode_frame_to_vec(record).map_err(io::Error::other)?;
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
        let record = dotaoss_proto::ReplayRecord::Header(dotaoss_proto::ReplayHeader::new(
            dotaoss_core::WIRE_FINGERPRINT,
        ));
        for byte_cap in [false, true] {
            let mut bytes = Vec::new();
            let size = {
                let mut writer = Recording::new(&mut bytes);
                if byte_cap {
                    writer.max_bytes =
                        dotaoss_proto::encode_frame_to_vec(&record).unwrap().len() as u64;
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
