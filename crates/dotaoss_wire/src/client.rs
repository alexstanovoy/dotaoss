//! Connection control shared by native, browser and in-process clients.
//! All times are elapsed since this driver started, never remote timestamps.

use std::io;
use std::time::Duration;

use crate::Unpacker;
use dotaoss_proto::{
    ClientMsg, CodecError, LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN, MAX_PAYLOAD_LEN,
    PreambleAccumulator, PreambleError, PreambleStep, ServerMsg, WIRE_PREAMBLE_MAGIC,
    decode_payload, encode_frame_to_vec,
};

use crate::frame::payload;
use crate::{OrderReceipts, PingMeter, build_mismatch_io};

/// Disposition of an unpacked server message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Application,
    Pong,
    Consumed,
}

/// The control plane for a polling client. Does not read the clock or write
/// to a link. The caller delivers application messages and sends any reply.
#[derive(Default)]
pub struct Conn {
    meter: PingMeter,
    receipts: OrderReceipts,
}

impl Conn {
    pub fn on_message(&mut self, now: Duration, msg: &ServerMsg) -> Delivery {
        match *msg {
            ServerMsg::Ping => return Delivery::Pong,
            ServerMsg::OrderReceived { seq, tick, .. } => self.receipts.received(seq, tick, now),
            ServerMsg::Echo { id } => self.meter.echoed(id, now),
            _ => return Delivery::Application,
        }
        Delivery::Consumed
    }

    pub fn sent(&mut self, now: Duration, msg: &ClientMsg) {
        if let ClientMsg::Order { seq, .. }
        | ClientMsg::SeatOrder { seq, .. }
        | ClientMsg::Cheat { seq, .. } = msg
        {
            self.receipts.sent(*seq, now);
        }
    }

    pub fn probe(&mut self, now: Duration) -> Option<ClientMsg> {
        self.meter.probe(now)
    }

    pub fn ping(&self) -> Option<Duration> {
        self.meter.ping()
    }

    pub fn receipts(&self) -> &OrderReceipts {
        &self.receipts
    }
}

/// Bounds apply to every client carrier, including retransmissions.
pub fn encode(message: &ClientMsg) -> io::Result<Vec<u8>> {
    let frame = encode_frame_to_vec(message)
        .map_err(|error| io::Error::other(format!("failed to encode client message: {error}")))?;
    if frame.len() > LEN_PREFIX.saturating_add(MAX_CLIENT_PAYLOAD_LEN) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "client message of {} bytes is over the limit",
                frame.len().saturating_sub(LEN_PREFIX)
            ),
        ));
    }
    Ok(frame)
}

pub(crate) fn undecodable(error: CodecError) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "failed to decode server message: {error}; likely a protocol mismatch, build client \
and server from matching commits"
        ),
    )
}

/// A WebSocket message must hold exactly one complete frame.
pub fn decode(frame: &[u8]) -> io::Result<ServerMsg> {
    let bytes = payload::<MAX_PAYLOAD_LEN>(frame).map_err(|_| {
        let reason = match frame.split_first_chunk::<LEN_PREFIX>() {
            Some((prefix, bytes)) => format!(
                "a frame prefix says {} bytes but the message holds {}",
                u32::from_le_bytes(*prefix),
                bytes.len()
            ),
            None => "a WebSocket message shorter than a frame prefix".to_owned(),
        };
        io::Error::new(io::ErrorKind::InvalidData, reason)
    })?;
    decode_payload(bytes).map_err(undecodable)
}

pub(crate) fn preamble_error_to_io(error: PreambleError) -> io::Error {
    const BAD_PREAMBLE: &str =
        "invalid server build preamble (pre-preamble DotaOSS build, or not a DotaOSS server)";
    match error {
        PreambleError::BuildMismatch { ours, theirs } => build_mismatch_io(ours, theirs),
        PreambleError::BadMagic(_) => io::Error::new(io::ErrorKind::InvalidData, BAD_PREAMBLE),
    }
}

/// Validates a raw 40-byte server build preamble against `expected_build_id`.
#[cfg(any(
    all(feature = "websocket", not(target_arch = "wasm32")),
    all(feature = "web", target_arch = "wasm32"),
))]
pub(crate) fn verify_server_preamble(raw: &[u8], expected_build_id: [u8; 32]) -> io::Result<()> {
    let Ok(bytes): Result<&[u8; dotaoss_proto::PREAMBLE_LEN], _> = raw.try_into() else {
        return Err(preamble_error_to_io(PreambleError::BadMagic([0; 8])));
    };
    dotaoss_proto::check_preamble(bytes, WIRE_PREAMBLE_MAGIC, expected_build_id)
        .map_err(preamble_error_to_io)
}

/// A byte-stream adapter. One decoder per connection, including a fresh
/// preamble check and compression window after reconnect. Drain until None
/// even with empty input.
pub struct Stream {
    preamble: PreambleAccumulator,
    decoder: dotaoss_proto::FrameReader,
    unpacker: Unpacker,
}

impl Stream {
    pub fn new(expected_build_id: [u8; 32]) -> Self {
        Self {
            preamble: PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, expected_build_id),
            decoder: dotaoss_proto::FrameReader::new(),
            unpacker: Unpacker::new(),
        }
    }

    #[cfg(all(feature = "tokio", not(target_arch = "wasm32")))]
    pub(crate) fn has_partial_preamble(&self) -> bool {
        self.preamble.has_partial()
    }

    pub fn next(&mut self, input: &mut &[u8]) -> io::Result<Option<ServerMsg>> {
        if !self.preamble.is_complete() {
            match self.preamble.feed(input).map_err(preamble_error_to_io)? {
                PreambleStep::NeedMore => return Ok(None),
                PreambleStep::Complete => {}
            }
        }
        unpack(&mut self.unpacker, || {
            loop {
                let next = self.decoder.next_message().map_err(undecodable)?;
                if next.is_some() || input.is_empty() {
                    return Ok(next);
                }
                let n = input
                    .len()
                    .min(64 * 1024)
                    .min(self.decoder.remaining_room());
                let Some((chunk, rest)) = input.split_at_checked(n) else {
                    return Ok(None);
                };
                self.decoder.push(chunk).map_err(undecodable)?;
                *input = rest;
            }
        })
    }
}

/// All carriers drain the inner frames before accepting another part.
/// In particular, a part may contain a snapshot and several follow-ups.
pub(crate) fn unpack(
    unpacker: &mut Unpacker,
    mut read: impl FnMut() -> io::Result<Option<ServerMsg>>,
) -> io::Result<Option<ServerMsg>> {
    loop {
        if let Some(message) = unpacker.next_message().map_err(undecodable)? {
            return Ok(Some(message));
        }
        let Some(message) = read()? else {
            return Ok(None);
        };
        if let Some(message) = unpacker.take(message).map_err(undecodable)? {
            return Ok(Some(message));
        }
    }
}
