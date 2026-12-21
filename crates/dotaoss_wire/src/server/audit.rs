//! What a peer's bytes reach inside this crate, opened to `tools/panic_audit`. Not an API.

use dotaoss_proto::{LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN};

use super::deflate;
use super::outbox::{OutboxCmd, OutboxReader};
use crate::frame;

pub use crate::frame::FrameError;

pub fn frame_length(prefix: &[u8; LEN_PREFIX]) -> Result<usize, FrameError> {
    frame::length::<MAX_CLIENT_PAYLOAD_LEN>(prefix)
}

pub fn frame_payload(frame: &[u8]) -> Result<&[u8], FrameError> {
    frame::payload::<MAX_CLIENT_PAYLOAD_LEN>(frame)
}

pub struct FrameDecoder(frame::Decoder<MAX_CLIENT_PAYLOAD_LEN>);

impl FrameDecoder {
    pub fn next(&mut self, input: &mut &[u8]) -> Result<Option<Vec<u8>>, FrameError> {
        self.0.next(input)
    }
}

pub struct Deflater(deflate::Deflater);

impl Deflater {
    pub fn pack(&mut self, frames: &[u8]) -> Option<Vec<u8>> {
        self.0.pack(frames)
    }
}

pub struct OutboxCommand(OutboxCmd);

pub fn outbox_enqueue(outbox: &mut OutboxReader, command: OutboxCommand) {
    outbox.apply(command.0);
}
