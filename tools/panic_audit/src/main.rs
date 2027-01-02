//! Every entrypoint that takes a peer's bytes, or acts on them, as a function of its own for
//! `tools/panic_audit.py` to follow through the linked program. `entrypoints.toml` lists them.

use std::fmt;
use std::hint::black_box;
use std::io::{self, Cursor};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use dotaoss_delta_stream::quic::h3::{
    PageRequest, origin_allowed, parse_close_capsule, parse_settings, read_page_request,
};
use dotaoss_delta_stream::varint::{Reader, write_u64};
use dotaoss_delta_stream::{
    Action, Codec, ControlFrame, Delta, Frame, FrameLimits, Listener as StreamListener, LogError,
    LogEvent, LogReader, Progress, Publisher, Step, StreamError, Subscriber as StreamSubscriber,
};
use dotaoss_proto::{
    ClientMsg, CodecError, FrameReader, LEN_PREFIX, MatchReport, MatchReportError, PREAMBLE_LEN,
    PreambleAccumulator, PreambleError, PreambleStep, ReplayRecord, SeatKey, ServerMsg,
    check_preamble, decode_match_report, decode_payload, decode_preamble, encode_frame,
    valid_version,
};
use dotaoss_wire::client::{self, Delivery};
use dotaoss_wire::redial::Rejoin;
use dotaoss_wire::server::audit::{
    Deflater, FrameDecoder, FrameError, OutboxCommand, frame_length, frame_payload, outbox_enqueue,
};
use dotaoss_wire::server::{
    Allowance, Conn, ConnEvent, ConnState, Groups, NetEvent, OutboxReader, Places, ReservedGroups,
    groups,
};
use dotaoss_wire::{Inbox, InboxOverflow, MonoTime, Unpacker};
use tracing_core::field::{Field, Visit};
use tracing_core::span::{Attributes, Id, Record};
use tracing_core::{Dispatch, Event, Metadata, Subscriber, dispatcher};

/// Defines the entrypoints and a `main` that hands each to `black_box`: the optimizer can then tell
/// neither who calls it nor with what, and compiles it for anything.
macro_rules! entrypoints {
    ($(fn $name:ident($($argument:ident: $type:ty),*) $(-> $output:ty)? $body:block)*) => {
        $(
            #[inline(never)]
            pub fn $name($($argument: $type),*) $(-> $output)? $body
        )*

        fn main() -> Result<(), dispatcher::SetGlobalDefaultError> {
            $(black_box($name as fn($($type),*) $(-> $output)?);)*
            dispatcher::set_global_default(Dispatch::new(Listener))
        }
    };
}

entrypoints! {
    fn audit_decode_client_message(payload: &[u8]) -> Result<ClientMsg, CodecError> {
        decode_payload(payload)
    }

    fn audit_decode_server_message(payload: &[u8]) -> Result<ServerMsg, CodecError> {
        decode_payload(payload)
    }

    fn audit_decode_replay_record(payload: &[u8]) -> Result<ReplayRecord, CodecError> {
        decode_payload(payload)
    }

    fn audit_decode_match_report(bytes: &[u8]) -> Result<MatchReport, MatchReportError> {
        decode_match_report(bytes)
    }

    fn audit_drop_client_message(message: ClientMsg) {
        drop(message);
    }

    fn audit_drop_server_message(message: ServerMsg) {
        drop(message);
    }

    fn audit_encode_server_message(
        message: &ServerMsg,
        output: &mut Vec<u8>
    ) -> Result<(), CodecError> {
        encode_frame(message, output)
    }

    fn audit_frame_reader_push(reader: &mut FrameReader, bytes: &[u8]) -> Result<(), CodecError> {
        reader.push(bytes)
    }

    fn audit_frame_reader_next_message(
        reader: &mut FrameReader
    ) -> Result<Option<ClientMsg>, CodecError> {
        reader.next_message()
    }

    fn audit_decode_preamble(
        bytes: &[u8; PREAMBLE_LEN],
        magic: [u8; 8]
    ) -> Result<[u8; 32], PreambleError> {
        decode_preamble(bytes, magic)
    }

    fn audit_check_preamble(
        bytes: &[u8; PREAMBLE_LEN],
        magic: [u8; 8],
        build_id: [u8; 32]
    ) -> Result<(), PreambleError> {
        check_preamble(bytes, magic, build_id)
    }

    fn audit_preamble_accumulator_feed(
        preamble: &mut PreambleAccumulator,
        input: &mut &[u8]
    ) -> Result<PreambleStep, PreambleError> {
        preamble.feed(input)
    }

    fn audit_seat_key_from_hex(hex: &str) -> Option<SeatKey> {
        SeatKey::from_hex(hex)
    }

    fn audit_valid_version(name: &str) -> bool {
        valid_version(name)
    }

    fn audit_frame_length(prefix: &[u8; LEN_PREFIX]) -> Result<usize, FrameError> {
        frame_length(prefix)
    }

    fn audit_frame_payload(frame: &[u8]) -> Result<&[u8], FrameError> {
        frame_payload(frame)
    }

    fn audit_frame_decoder_next(
        decoder: &mut FrameDecoder,
        input: &mut &[u8]
    ) -> Result<Option<Vec<u8>>, FrameError> {
        decoder.next(input)
    }

    fn audit_unpacker_take(
        unpacker: &mut Unpacker,
        message: ServerMsg
    ) -> Result<Option<ServerMsg>, CodecError> {
        unpacker.take(message)
    }

    fn audit_unpacker_next_message(
        unpacker: &mut Unpacker
    ) -> Result<Option<ServerMsg>, CodecError> {
        unpacker.next_message()
    }

    fn audit_client_decode(frame: &[u8]) -> io::Result<ServerMsg> {
        client::decode(frame)
    }

    fn audit_client_stream_next(
        stream: &mut client::Stream,
        input: &mut &[u8]
    ) -> io::Result<Option<ServerMsg>> {
        stream.next(input)
    }

    fn audit_client_on_message(
        connection: &mut client::Conn,
        now: Duration,
        message: &ServerMsg
    ) -> Delivery {
        connection.on_message(now, message)
    }

    fn audit_client_rejoin_heard(rejoin: &mut Rejoin, message: &ServerMsg) -> bool {
        rejoin.heard(message)
    }

    fn audit_inbox_push(inbox: &mut Inbox, message: ServerMsg) -> Result<(), InboxOverflow> {
        inbox.push(message)
    }

    fn audit_deflater_pack(deflater: &mut Deflater, frames: &[u8]) -> Option<Vec<u8>> {
        deflater.pack(frames)
    }

    fn audit_allowance_take(allowance: &mut Allowance, now: MonoTime) -> bool {
        allowance.take(now)
    }

    fn audit_source_groups(address: IpAddr) -> Groups {
        groups(address)
    }

    fn audit_places_try_take(places: &mut Places, address: IpAddr) -> Option<ReservedGroups> {
        places.try_take(address)
    }

    fn audit_places_release(places: &mut Places, groups: ReservedGroups) {
        places.release(groups);
    }

    fn audit_outbox_enqueue(outbox: &mut OutboxReader, command: OutboxCommand) {
        outbox_enqueue(outbox, command);
    }

    fn audit_conn_state_receive(
        state: ConnState,
        now: MonoTime,
        input: &mut &[u8]
    ) -> (ConnState, Option<ConnEvent>) {
        state.receive(now, input)
    }

    fn audit_conn_state_receive_ws_binary(
        state: ConnState,
        now: MonoTime,
        message: &[u8]
    ) -> (ConnState, Option<ConnEvent>) {
        state.receive_ws_binary(now, message)
    }

    fn audit_conn_receive(
        connection: &mut Conn,
        now: MonoTime,
        input: &mut &[u8]
    ) -> Option<NetEvent> {
        connection.receive(now, input)
    }

    fn audit_stream_control_decode(bytes: &[u8]) -> Result<ControlFrame, StreamError> {
        ControlFrame::decode(bytes)
    }

    fn audit_stream_listener_hear(
        listener: &mut StreamListener,
        now: Duration,
        frame: &ControlFrame
    ) {
        listener.hear(now, frame);
    }

    fn audit_stream_answer(
        publisher: &mut Publisher<Number>,
        now: Duration,
        listener: &mut StreamListener,
        frame: &ControlFrame
    ) -> Result<Option<Arc<[u8]>>, StreamError> {
        publisher.answer(now, listener, frame)
    }

    fn audit_stream_catch_up(
        publisher: &mut Publisher<Number>,
        incarnation: u32,
        have: u64
    ) -> Result<Option<Arc<[u8]>>, StreamError> {
        publisher.catch_up(incarnation, have)
    }

    fn audit_stream_frame_decode(
        bytes: &'static [u8],
        limits: &FrameLimits,
        unpacked: &'static mut Vec<u8>
    ) -> Result<Frame<'static>, StreamError> {
        Frame::decode(bytes, limits, unpacked)
    }

    fn audit_stream_subscriber_on_bytes(
        subscriber: &mut StreamSubscriber<Number>,
        now: Duration,
        bytes: &[u8],
        out: &mut Vec<Action<u64>>
    ) -> Result<(), StreamError> {
        subscriber.on_bytes(now, bytes, out)
    }

    fn audit_stream_subscriber_poll(
        subscriber: &mut StreamSubscriber<Number>,
        now: Duration,
        out: &mut Vec<Action<u64>>
    ) -> Result<bool, StreamError> {
        subscriber.poll(now, out)
    }

    fn audit_stream_log_open(
        source: Cursor<&'static [u8]>,
        limits: FrameLimits
    ) -> Result<NumberLog, LogError> {
        LogReader::open(Number, source, limits)
    }

    fn audit_stream_log_poll(
        reader: &mut NumberLog,
        out: &mut Vec<LogEvent<u64>>
    ) -> Result<Progress, LogError> {
        reader.poll(out)
    }

    fn audit_stream_log_seek(reader: &mut NumberLog, tick: u32) {
        reader.seek(tick);
    }

    fn audit_stream_page_request(
        input: &mut &[u8],
        settings: &[u8],
        capsule: &[u8],
        allowed: &[String]
    ) -> PageAuditResult {
        let request = read_page_request(input);
        let pairs = parse_settings(settings);
        let close = parse_close_capsule(capsule);
        let permitted = request
            .as_ref()
            .is_some_and(|req| origin_allowed(&req.origin, allowed));
        PageAuditResult {
            request,
            pairs,
            close,
            permitted,
        }
    }
}

pub struct PageAuditResult {
    pub request: Option<PageRequest>,
    pub pairs: Option<Vec<(u64, u64)>>,
    pub close: Option<(u32, Vec<u8>)>,
    pub permitted: bool,
}

pub type NumberLog = LogReader<Number, Cursor<&'static [u8]>>;

/// The smallest codec there is, so that what the audit follows is the stream's own code. A product's codec is audited with the
/// product.
pub struct Number;

impl Codec for Number {
    type State = u64;
    const TWO_STEP: bool = true;

    fn encode_snapshot(&self, state: &u64, out: &mut Vec<u8>) -> Result<(), StreamError> {
        write_u64(out, *state);
        Ok(())
    }

    fn decode_snapshot(&self, bytes: &[u8]) -> Result<u64, StreamError> {
        let mut reader = Reader::new(bytes);
        let state = reader.u64()?;
        reader.end()?;
        Ok(state)
    }

    fn encode_delta(
        &self,
        older: Option<&u64>,
        previous: &u64,
        next: &u64,
        _step: Step,
        out: &mut Vec<u8>,
    ) -> Result<Delta, StreamError> {
        if next == previous {
            return Ok(Delta::Unchanged);
        }
        write_u64(out, next.wrapping_sub(foretold(older, previous)));
        Ok(Delta::Changed)
    }

    fn decode_delta(
        &self,
        older: Option<&u64>,
        previous: &u64,
        _step: Step,
        bytes: &[u8],
    ) -> Result<u64, StreamError> {
        let way = self.decode_snapshot(bytes)?;
        Ok(foretold(older, previous).wrapping_add(way))
    }

    fn advance(&self, state: &u64, _ticks: u32) -> u64 {
        *state
    }
}

fn foretold(older: Option<&u64>, previous: &u64) -> u64 {
    older.map_or(*previous, |older| {
        previous.wrapping_add(previous.wrapping_sub(*older))
    })
}

/// Takes every log line and writes out what is in it, as a server's subscriber does. Without one the
/// optimizer finds that no line is ever taken, and drops the code that makes it from what is audited.
struct Listener;

impl Subscriber for Listener {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        event.record(&mut Fields);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

struct Fields;

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        black_box(format!("{field}={value:?}"));
    }
}
