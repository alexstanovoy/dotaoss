//! Arbitrary bytes through the raw 40-byte build preamble decoder, matcher,
//! encoder, and formatting helpers. Never panics; roundtrips cleanly for every
//! 40-byte input.
#![no_main]

use dotaoss_proto::{
    PREAMBLE_LEN, PreambleError, REPLAY_PREAMBLE_MAGIC, WIRE_PREAMBLE_MAGIC, build_fingerprint,
    build_id_short_hex, check_preamble, decode_preamble, encode_preamble,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let mut preamble = [0u8; PREAMBLE_LEN];
    match mode & 0x03 {
        // Mode 1: splice current BUILD_ID with wire magic so match seeds never go stale.
        1 => preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID),
        // Mode 2: splice current BUILD_ID with replay magic so match seeds never go stale.
        2 => preamble = encode_preamble(REPLAY_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID),
        // Mode 3: near-miss build mismatch derived from current BUILD_ID.
        3 => {
            let mut other = dotaoss_core::BUILD_ID;
            let flip = rest.first().copied().unwrap_or(1).max(1);
            other[usize::from(mode >> 2) % 32] ^= flip;
            let magic = if mode & 0x80 != 0 {
                REPLAY_PREAMBLE_MAGIC
            } else {
                WIRE_PREAMBLE_MAGIC
            };
            preamble = encode_preamble(magic, other);
        }
        // Mode 0: arbitrary raw bytes (bad magic, truncated, random build IDs).
        _ => {
            let take = rest.len().min(PREAMBLE_LEN);
            preamble[..take].copy_from_slice(&rest[..take]);
        }
    }
    for magic in [WIRE_PREAMBLE_MAGIC, REPLAY_PREAMBLE_MAGIC] {
        match decode_preamble(&preamble, magic) {
            Ok(id) => {
                assert_eq!(encode_preamble(magic, id), preamble);
                assert_eq!(build_id_short_hex(&id).len(), 12);
                let _ = build_fingerprint(id);
                let checked = check_preamble(&preamble, magic, dotaoss_core::BUILD_ID);
                if id == dotaoss_core::BUILD_ID {
                    assert_eq!(checked, Ok(()));
                } else {
                    assert_eq!(
                        checked,
                        Err(PreambleError::BuildMismatch {
                            ours: dotaoss_core::BUILD_ID,
                            theirs: id,
                        })
                    );
                }
            }
            Err(PreambleError::BadMagic(found)) => {
                assert_ne!(found, magic);
                assert_eq!(
                    check_preamble(&preamble, magic, dotaoss_core::BUILD_ID),
                    Err(PreambleError::BadMagic(found))
                );
            }
            Err(PreambleError::BuildMismatch { .. }) => {
                unreachable!("decode_preamble only validates magic")
            }
        }
    }
});
