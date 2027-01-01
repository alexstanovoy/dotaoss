//! Arbitrary bytes as a frame of a delta stream, and as what a subscriber of one sends. Whatever is read is
//! what would have been written, so that nothing has two forms, and nothing unpacks to more than its limit.
#![no_main]

use dotaoss_delta_stream::{ControlFrame, Frame, FrameLimits};
use libfuzzer_sys::fuzz_target;

const LIMITS: FrameLimits = FrameLimits {
    max_snapshot_bytes: 32 * 1024,
    max_delta_bytes: 4 * 1024,
};
/// The lead byte's flag of a packed body.
const PACKED: u8 = 1 << 6;

fuzz_target!(|data: &[u8]| {
    if let Ok(frame) = ControlFrame::decode(data) {
        let mut written = Vec::new();
        frame.encode(&mut written);
        assert_eq!(written, data);
    }
    let mut unpacked = Vec::new();
    let Ok(frame) = Frame::decode(data, &LIMITS, &mut unpacked) else {
        return;
    };
    let mut written = Vec::new();
    frame.encode(&mut written);
    assert!(written.len() <= 128 * 1024);
    if data[0] & PACKED == 0 {
        assert_eq!(written, data);
    } else {
        assert_eq!(written[0], data[0] & !PACKED);
        let mut again = Vec::new();
        assert_eq!(
            Frame::decode(&written, &LIMITS, &mut again).as_ref(),
            Ok(&frame)
        );
    }
});
