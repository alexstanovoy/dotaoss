//! Reassembling messages from a stream that arrives in arbitrary pieces.

use super::fixtures::*;
use crate::*;

fn wire(msgs: &[ClientMsg]) -> Vec<u8> {
    let mut out = Vec::new();
    for msg in msgs {
        encode_frame(msg, &mut out).expect("encode");
    }
    out
}

#[test]
fn nothing_is_yielded_before_a_whole_frame_arrives() {
    let mut reader = FrameReader::new();
    assert_eq!(reader.next_message::<ClientMsg>().unwrap(), None);

    let bytes = wire(&all_client_msgs()[..1]);
    reader.push(&bytes[..LEN_PREFIX]).unwrap();
    assert_eq!(reader.next_message::<ClientMsg>().unwrap(), None);
}

#[test]
fn one_byte_at_a_time() {
    let msgs = all_client_msgs();
    let bytes = wire(&msgs);

    let mut reader = FrameReader::new();
    let mut got = Vec::new();
    for byte in &bytes {
        reader.push(std::slice::from_ref(byte)).unwrap();
        while let Some(msg) = reader.next_message::<ClientMsg>().unwrap() {
            got.push(msg);
        }
    }

    assert_eq!(got, msgs);
}

#[test]
fn many_frames_in_one_push() {
    let msgs = all_client_msgs();
    let bytes = wire(&msgs);

    let mut reader = FrameReader::new();
    reader.push(&bytes).unwrap();

    let mut got = Vec::new();
    while let Some(msg) = reader.next_message::<ClientMsg>().unwrap() {
        got.push(msg);
    }

    assert_eq!(got, msgs);
}

#[test]
fn a_trailing_partial_frame_is_kept() {
    let msgs = all_client_msgs();
    let bytes = wire(&msgs);
    let cut = bytes.len() - 1;

    let mut reader = FrameReader::new();
    reader.push(&bytes[..cut]).unwrap();

    let mut got = 0;
    while reader.next_message::<ClientMsg>().unwrap().is_some() {
        got += 1;
    }
    assert_eq!(got, msgs.len() - 1, "the last frame is incomplete");

    reader.push(&bytes[cut..]).unwrap();
    assert_eq!(
        reader.next_message::<ClientMsg>().unwrap(),
        Some(msgs[msgs.len() - 1].clone()),
        "the partial frame's bytes were held, not dropped"
    );
}

#[test]
fn an_oversized_length_is_rejected_before_any_payload_arrives() {
    let claimed = MAX_PAYLOAD_LEN + 1;
    let mut bytes = (claimed as u32).to_le_bytes().to_vec();
    bytes.push(0);

    let mut reader = FrameReader::new();
    reader.push(&bytes).unwrap();

    assert_eq!(
        reader.next_message::<ClientMsg>(),
        Err(CodecError::TooLarge { len: claimed }),
        "the reader must refuse on the prefix alone, not wait for the payload"
    );
}

#[test]
fn a_garbage_payload_is_malformed() {
    let payload = [0xffu8; 8];
    let mut bytes = (payload.len() as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&payload);

    let mut reader = FrameReader::new();
    reader.push(&bytes).unwrap();

    assert_eq!(
        reader.next_message::<ClientMsg>(),
        Err(CodecError::Malformed)
    );
}

#[test]
fn a_truncated_payload_is_malformed_not_a_wait() {
    let msg = ClientMsg::Hello {
        role: Role::Player,
        name: "a fairly long message body".to_string(),
        key: None,
        agent: None,
    };
    let frame = encode_frame_to_vec(&msg).unwrap();
    let payload_len = frame.len() - LEN_PREFIX;

    let mut bytes = ((payload_len - 4) as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&frame[LEN_PREFIX..LEN_PREFIX + payload_len - 4]);

    let mut reader = FrameReader::new();
    reader.push(&bytes).unwrap();
    assert_eq!(
        reader.next_message::<ClientMsg>(),
        Err(CodecError::Malformed)
    );
}

#[test]
fn decoding_as_the_wrong_message_type_fails() {
    let frame = encode_frame_to_vec(&ServerMsg::ParticipantLeft {
        player_id: PlayerId(3),
        slot: Some(SlotId::of::<0>()),
    })
    .unwrap();

    let mut reader = FrameReader::new();
    reader.push(&frame).unwrap();
    assert!(reader.next_message::<ClientMsg>().is_err());
}

#[test]
fn a_frame_is_a_prefix_plus_its_payload() {
    let msg = ClientMsg::Ack {
        tick: Tick::new(5400),
    };
    let frame = encode_frame_to_vec(&msg).unwrap();

    let mut prefix = [0u8; LEN_PREFIX];
    prefix.copy_from_slice(&frame[..LEN_PREFIX]);
    let declared = u32::from_le_bytes(prefix) as usize;

    assert_eq!(declared, frame.len() - LEN_PREFIX);
    assert_eq!(
        decode_payload::<ClientMsg>(&frame[LEN_PREFIX..]).unwrap(),
        msg
    );
}

#[test]
fn frames_are_handed_out_whole_and_an_oversized_one_refused() {
    let mut reader = FrameReader::new();
    let small = encode_frame_to_vec(&1u16).unwrap();
    reader.push(&small).unwrap();
    assert_eq!(reader.next_frame(), Ok(Some(small)));
    assert_eq!(reader.next_frame(), Ok(None));
    let claimed = MAX_PAYLOAD_LEN + 1;
    reader.push(&(claimed as u32).to_le_bytes()).unwrap();
    assert_eq!(
        reader.next_frame(),
        Err(CodecError::TooLarge { len: claimed })
    );
}

/// Hostile input costs what its bytes do: the bytes a reader moves are held
/// to the bytes pushed. A reader that moved its whole buffer for every frame
/// moved some 1.6 TB for these four megabytes of pings (it took thirteen
/// seconds before it was fixed). Counted, not timed: the tests run at any load.
#[test]
fn a_push_of_tiny_frames_is_read_with_work_linear_in_its_bytes() {
    let ping = encode_frame_to_vec(&ServerMsg::Ping).unwrap();
    let wire: Vec<u8> = ping
        .iter()
        .copied()
        .cycle()
        .take(ping.len() * 800_000)
        .collect();
    let mut reader = FrameReader::new();
    reader.push(&wire).unwrap();
    let mut pings = 0;
    while let Some(ServerMsg::Ping) = reader.next_message().unwrap() {
        pings += 1;
    }
    assert_eq!(pings, 800_000);
    assert!(reader.is_empty());
    assert!(
        reader.moved <= wire.len(),
        "{} bytes moved for {} pushed",
        reader.moved,
        wire.len()
    );
}

/// The same when the pings arrive in pieces that split frames, taken as
/// they come: what is kept is moved, never more often than bytes are taken.
#[test]
fn pieces_of_tiny_frames_are_read_with_work_linear_in_their_bytes() {
    let ping = encode_frame_to_vec(&ServerMsg::Ping).unwrap();
    let wire: Vec<u8> = ping
        .iter()
        .copied()
        .cycle()
        .take(ping.len() * 200_000)
        .collect();
    let mut reader = FrameReader::new();
    let mut pings = 0;
    for piece in wire.chunks(ping.len() * 3 + 2) {
        reader.push(piece).unwrap();
        while let Some(ServerMsg::Ping) = reader.next_message().unwrap() {
            pings += 1;
        }
    }
    assert_eq!(pings, 200_000);
    assert!(reader.is_empty());
    assert!(
        reader.moved <= wire.len(),
        "{} bytes moved for {} pushed",
        reader.moved,
        wire.len()
    );
}

/// The frame reader counts compaction only in its own test build. Replay
/// the maximum part in the inflater's 16 KiB batches and keep its work bound.
#[test]
fn a_full_part_of_pings_has_linear_frame_reader_cost() {
    let ping = encode_frame_to_vec(&ServerMsg::Ping).unwrap();
    let plain = ping.repeat(MAX_UNPACKED_PART_LEN / ping.len());
    let mut reader = FrameReader::new();
    let mut pings = 0;
    for bytes in plain.chunks(16 * 1024) {
        reader.push(bytes).unwrap();
        while let Some(ServerMsg::Ping) = reader.next_message().unwrap() {
            pings += 1;
        }
    }
    assert!(reader.is_empty());
    assert_eq!(pings, plain.len() / ping.len());
    let moved = reader.moved;
    assert!(
        moved <= plain.len(),
        "{moved} bytes moved for {} unpacked",
        plain.len()
    );
}

#[test]
fn frames_taken_in_between_pushes_come_out_whole_and_in_order() {
    let frames: Vec<Vec<u8>> = (0..300u16)
        .map(|n| encode_frame_to_vec(&vec![n as u8; usize::from(n % 40)]).unwrap())
        .collect();
    let wire = frames.concat();
    let mut reader = FrameReader::new();
    let mut got = Vec::new();
    for chunk in wire.chunks(97) {
        reader.push(chunk).unwrap();
        // Take only some, so the taken prefix and the kept tail both grow.
        for _ in 0..2 {
            got.extend(reader.next_frame().unwrap());
        }
    }
    while let Some(frame) = reader.next_frame().unwrap() {
        got.push(frame);
    }
    assert_eq!(got, frames);
    assert!(reader.is_empty());
}

#[test]
fn frame_reader_with_limit_caps_push_before_reserving_and_caps_frame_length() {
    let mut reader = FrameReader::with_limit(32);
    assert_eq!(reader.max_buffered(), LEN_PREFIX + 32);
    assert_eq!(reader.remaining_room(), LEN_PREFIX + 32);

    // Oversized single push is refused before reserving any buffer memory.
    let too_big = vec![0u8; LEN_PREFIX + 33];
    assert_eq!(reader.push(&too_big), Err(CodecError::TooLarge { len: 33 }));
    assert!(reader.is_empty());
    assert_eq!(reader.buffered_len(), 0);
    assert_eq!(reader.remaining_room(), LEN_PREFIX + 32);

    // Pushing up to the limit succeeds; pushing 1 byte more without draining fails cleanly.
    let exact = [0u8; LEN_PREFIX + 32];
    let mut partial = FrameReader::with_limit(32);
    assert_eq!(partial.push(&exact[..20]), Ok(()));
    assert_eq!(partial.remaining_room(), LEN_PREFIX + 12);
    assert_eq!(partial.push(&exact[20..36]), Ok(()));
    assert_eq!(partial.remaining_room(), 0);
    assert_eq!(partial.push(&[0u8]), Err(CodecError::TooLarge { len: 33 }));
    assert_eq!(partial.buffered_len(), LEN_PREFIX + 32);

    // A frame prefix claiming more than the custom limit is rejected on next_message/next_frame.
    let mut prefix_reader = FrameReader::with_limit(16);
    prefix_reader.push(&(17u32).to_le_bytes()).unwrap();
    assert_eq!(
        prefix_reader.next_message::<ClientMsg>(),
        Err(CodecError::TooLarge { len: 17 })
    );

    // After draining a valid frame, space is reclaimed so back-to-back max-limit frames work.
    let frame = encode_frame_to_vec(&vec![7u8; 24]).unwrap();
    assert!(frame.len() <= LEN_PREFIX + 32);
    let mut streaming = FrameReader::with_limit(32);
    for _ in 0..8 {
        streaming.push(&frame).unwrap();
        assert_eq!(
            streaming.next_message::<Vec<u8>>().unwrap(),
            Some(vec![7u8; 24])
        );
    }
    assert!(streaming.is_empty());
}
