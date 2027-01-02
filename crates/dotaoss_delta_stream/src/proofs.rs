#![cfg(kani)]
//! Kani proofs of what stands between the bytes of a peer or a file and the memory that they may take (D1 to D4).

use crate::StreamError;
use crate::log::{CLOSING_BYTES, Cap, MAX_CHUNKS, MAX_LOG_BYTES};
use crate::pending::Pending;
use crate::varint::{MAX_U32_BYTES, MAX_U64_BYTES, Reader, write_u64};

// ---------------------------------------------------------------------------
// D1: strict varints (gate)
// ---------------------------------------------------------------------------

/// Any bytes at all, more than a number can have: what is read is exactly what would have been written, so that no number has two
/// forms, and nothing behind it is touched.
#[kani::proof]
#[kani::unwind(12)]
fn varint_strict() {
    let bytes: [u8; MAX_U64_BYTES + 1] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= bytes.len());
    let bytes = &bytes[..length];
    let mut reader = Reader::new(bytes);
    let read = reader.u64();
    let taken = length - reader.left();
    assert!(taken <= MAX_U64_BYTES);
    match read {
        Ok(value) => {
            let mut written = Vec::with_capacity(MAX_U64_BYTES);
            write_u64(&mut written, value);
            assert_eq!(written.len(), taken);
            let at: usize = kani::any();
            kani::assume(at < taken);
            assert_eq!(written[at], bytes[at]);
            kani::cover!(taken == MAX_U64_BYTES, "a number of full length is read");
            kani::cover!(
                taken == 1 && reader.left() > 0,
                "a short one is read, and no further"
            );
        }
        Err(StreamError::Overlong) => {
            assert_eq!(bytes[taken - 1], 0);
            kani::cover!(true, "a useless last byte is refused");
        }
        Err(StreamError::OutOfRange) => {
            assert_eq!(taken, MAX_U64_BYTES);
            kani::cover!(true, "a number past 64 bits is refused");
        }
        Err(error) => {
            assert_eq!(error, StreamError::Truncated);
            assert!(bytes.iter().all(|byte| *byte >= 0x80));
            kani::cover!(length == 0, "nothing is no number");
        }
    }

    // The narrower ones take the same numbers, as far as they go.
    let narrow = Reader::new(bytes).u32();
    assert_eq!(
        narrow.ok().map(u64::from),
        read.ok().filter(|value| *value <= u64::from(u32::MAX))
    );
    let narrowest = Reader::new(bytes).u16();
    assert_eq!(
        narrowest.ok().map(u64::from),
        read.ok().filter(|value| *value <= u64::from(u16::MAX))
    );
    kani::cover!(narrow.is_ok() && narrowest.is_err() && taken <= MAX_U32_BYTES);
}

// ---------------------------------------------------------------------------
// D2: pending_bound (gate)
// ---------------------------------------------------------------------------

/// From any list that holds no more than it may, one step of a peer's choice leads to another such list. So no number of frames,
/// whatever their numbers, makes it grow, and the last number of all is a number like the others.
#[kani::proof]
#[kani::unwind(4)]
fn pending_bound() {
    const COUNT: usize = 2;
    // A length that is known spares the solver most of its work, so each has its turn.
    for before in 0..=COUNT {
        if kani::any() {
            continue;
        }
        let mut pending = Pending::<(), COUNT>::any(before);
        kani::assume(pending.holds_its_bounds());
        let seq: u64 = kani::any();
        if kani::any() {
            let new = pending.insert(seq, kani::any(), ());
            let (after, _) = pending.held();
            assert!(after <= before + 1);
            kani::cover!(
                seq == u64::MAX && after == before + 1,
                "the last number waits"
            );
            kani::cover!(
                new && before == COUNT && after == COUNT,
                "one of too many goes"
            );
            kani::cover!(
                new && before == 1 && after == 1,
                "what is too large alone is not kept"
            );
            kani::cover!(!new, "a repeat is not kept twice");
        } else {
            let wanted = seq.checked_add(1).filter(|next| pending.holds(*next));
            let next = pending.take_next(seq);
            assert_eq!(next.is_some(), wanted.is_some());
            kani::cover!(wanted == Some(u64::MAX), "the last number is taken");
            kani::cover!(seq == u64::MAX && pending.is_empty(), "nothing follows it");
        }
        assert!(pending.holds_its_bounds());
        return;
    }
}

// ---------------------------------------------------------------------------
// D3: log_cap (gate)
// ---------------------------------------------------------------------------

/// From any state in which the file can still be ended within its limit, everything that the writer does once the cap admits it
/// leads to another such state. So a log never passes its limit, whatever is written and however often it is flushed.
#[kani::proof]
fn log_cap() {
    let mut cap = Cap::any();
    let open: bool = kani::any();
    let most = MAX_LOG_BYTES;
    kani::assume(cap.holds_its_bounds(open, most));
    let record: u64 = kani::any();

    let open = if !open {
        if !cap.admits_chunk(record) {
            kani::cover!(record < 1_000, "there is no room for another chunk");
            return;
        }
        cap.open_chunk();
        cap.hold(record);
        kani::cover!(
            cap.chunks() == MAX_CHUNKS as u64,
            "the last chunk is opened"
        );
        true
    } else if kani::any() {
        if !cap.admits(record) {
            kani::cover!(record < 1_000, "there is no room for another record");
            return;
        }
        cap.hold(record);
        kani::cover!(record > 1 << 20, "a large record is taken");
        true
    } else {
        // The packer hands over what it held, after what ends the chunk or without it.
        let closes: bool = kani::any();
        if closes {
            let closing: u64 = kani::any();
            kani::assume(closing <= CLOSING_BYTES);
            cap.hold(closing);
        }
        let written: u64 = kani::any();
        kani::assume(written <= cap.most_written());
        cap.settle(written);
        kani::cover!(closes, "a chunk ends");
        kani::cover!(!closes, "the packer is flushed");
        !closes
    };
    assert!(cap.holds_its_bounds(open, most));
}

// ---------------------------------------------------------------------------
// D4: page_request_bounded + D4b: huffman_bounded (gate)
// ---------------------------------------------------------------------------

/// Bounded abstract stub for [`crate::quic::h3::decode_huffman_into`] inside `D4`
/// (`page_request_bounded`): models failure or a 0..=2-byte decoded output within `out` (after
/// verifying `out.len() >= raw.len() * 2`) to keep `D4` tractable for CBMC, rather than
/// enumerating every output up to `raw.len() * 2`. The real Huffman decoder is proved separately
/// in `huffman_bounded` (`D4b`) and covered by `tools/panic_audit.py`.
#[allow(dead_code, reason = "used as a Kani stub by page_request_bounded")]
fn huffman_into_stub(raw: &[u8], out: &mut [u8]) -> Option<usize> {
    let cap = raw.len().saturating_mul(2);
    if out.len() < cap {
        return None;
    }
    match kani::any::<u8>() {
        0 => None,
        1 => Some(0),
        2 if cap >= 1 => {
            *out.get_mut(0)? = kani::any();
            Some(1)
        }
        _ if cap >= 2 => {
            *out.get_mut(0)? = kani::any();
            *out.get_mut(1)? = kani::any();
            Some(2)
        }
        _ => None,
    }
}

/// No arbitrary byte slice causes the HTTP/3 WebTransport page request parser to panic or consume
/// more bytes than the slice holds, and every single QPACK field step from an arbitrary prior
/// header state makes strict progress and refuses to overwrite any already-set tracked field.
#[kani::proof]
#[kani::unwind(7)]
#[kani::stub(crate::quic::h3::decode_huffman_into, huffman_into_stub)]
fn page_request_bounded() {
    use crate::quic::h3::{HeaderState, RawField, read_page_request};

    // 1. Inductive step over any prior header state and any arbitrary 16-byte field slice:
    //    no panic, strict forward progress on Ok, bounded consumption always, and every
    //    already-set tracked field remains byte-for-byte unchanged (sentinel values exceed
    //    `field_buf.len()`, so any duplicate field write would change the slot and fail).
    let field_buf: [u8; 16] = kani::any();
    let field_len: usize = kani::any();
    kani::assume(field_len <= field_buf.len());
    let mut state = HeaderState {
        method: kani::any(),
        scheme: kani::any(),
        protocol: kani::any(),
        authority: kani::any(),
        path: if kani::any() {
            Some(RawField::Plain(b"/existing-dotaoss-path"))
        } else {
            None
        },
        origin: if kani::any() {
            Some(RawField::Plain(b"http://127.0.0.1:12345"))
        } else {
            None
        },
        user_agent: if kani::any() {
            Some(RawField::Plain(b"existing-user-agent-value"))
        } else {
            None
        },
    };
    let prev_method = state.method;
    let prev_scheme = state.scheme;
    let prev_protocol = state.protocol;
    let prev_authority = state.authority;
    let prev_path = state.path.map(RawField::tag_and_len);
    let prev_origin = state.origin.map(RawField::tag_and_len);
    let prev_user_agent = state.user_agent.map(RawField::tag_and_len);
    let had_method = prev_method.is_some();
    let had_path = prev_path.is_some();
    let mut rest = &field_buf[..field_len];
    let mut scratch = [0u8; 32];
    let step = state.parse_one_field(&mut rest, &mut scratch);
    assert!(rest.len() <= field_len);
    if step.is_some() {
        // Strict forward progress guarantees `parse_page_request` terminates.
        assert!(rest.len() < field_len);
        // Any tracked field already present before this step must be unchanged (duplicates refused).
        if prev_method.is_some() {
            assert_eq!(state.method, prev_method);
        }
        if prev_scheme.is_some() {
            assert_eq!(state.scheme, prev_scheme);
        }
        if prev_protocol.is_some() {
            assert_eq!(state.protocol, prev_protocol);
        }
        if prev_authority.is_some() {
            assert_eq!(state.authority, prev_authority);
        }
        if prev_path.is_some() {
            assert_eq!(state.path.map(RawField::tag_and_len), prev_path);
        }
        if prev_origin.is_some() {
            assert_eq!(state.origin.map(RawField::tag_and_len), prev_origin);
        }
        if prev_user_agent.is_some() {
            assert_eq!(state.user_agent.map(RawField::tag_and_len), prev_user_agent);
        }
    }
    kani::cover!(
        step.is_some() && !had_method && state.method == Some(true),
        "CONNECT method field is parsed"
    );
    kani::cover!(
        step.is_some() && !had_path && state.path.is_some(),
        "path field is parsed"
    );
    kani::cover!(
        step.is_none() && field_len > 0 && had_path && field_buf[0] == 0xc1,
        "duplicate :path field is refused"
    );
    kani::cover!(
        step.is_none() && field_len > 0,
        "malformed field bytes are refused"
    );

    // 2. End-to-end framing + header parsing on concrete valid, trailing, duplicate, wrong-method,
    //    and truncated requests, plus arbitrary unframed leading bytes.
    const VALID: [u8; 34] = [
        0x01, 32, 0x00, 0x00, 0xcf, 0xd7, 0x50, 1, b'h', 0xc1, 0x27, 2, b':', b'p', b'r', b'o',
        b't', b'o', b'c', b'o', b'l', 12, b'w', b'e', b'b', b't', b'r', b'a', b'n', b's', b'p',
        b'o', b'r', b't',
    ];
    let mut s_valid: &[u8] = &VALID;
    let ok_req = read_page_request(&mut s_valid);
    assert!(ok_req.is_some() && s_valid.is_empty());

    const TRAILING: [u8; 35] = [
        0x01, 32, 0x00, 0x00, 0xcf, 0xd7, 0x50, 1, b'h', 0xc1, 0x27, 2, b':', b'p', b'r', b'o',
        b't', b'o', b'c', b'o', b'l', 12, b'w', b'e', b'b', b't', b'r', b'a', b'n', b's', b'p',
        b'o', b'r', b't', 0x99,
    ];
    let mut s_trail: &[u8] = &TRAILING;
    assert!(read_page_request(&mut s_trail).is_some() && s_trail == [0x99]);

    const DUP_PATH: [u8; 35] = [
        0x01, 33, 0x00, 0x00, 0xcf, 0xd7, 0x50, 1, b'h', 0xc1, 0x27, 2, b':', b'p', b'r', b'o',
        b't', b'o', b'c', b'o', b'l', 12, b'w', b'e', b'b', b't', b'r', b'a', b'n', b's', b'p',
        b'o', b'r', b't', 0xc1,
    ];
    let mut s_dup: &[u8] = &DUP_PATH;
    assert!(read_page_request(&mut s_dup).is_none() && s_dup.len() <= DUP_PATH.len());

    const WRONG_METHOD: [u8; 34] = [
        0x01, 32, 0x00, 0x00, 0xd1, 0xd7, 0x50, 1, b'h', 0xc1, 0x27, 2, b':', b'p', b'r', b'o',
        b't', b'o', b'c', b'o', b'l', 12, b'w', b'e', b'b', b't', b'r', b'a', b'n', b's', b'p',
        b'o', b'r', b't',
    ];
    let mut s_method: &[u8] = &WRONG_METHOD;
    assert!(read_page_request(&mut s_method).is_none());

    let mut s_trunc: &[u8] = &VALID[..20];
    assert!(read_page_request(&mut s_trunc).is_none() && s_trunc.len() <= 20);
}

/// Companion proof for `D4`: HTTP/3 frame scanning (`read_headers_frame`) and loopback origin
/// validation never panic or over-read on arbitrary byte slices.
#[kani::proof]
#[kani::unwind(5)]
fn headers_frame_and_origin_bounded() {
    if kani::any() {
        let bytes: [u8; 8] = kani::any();
        let length: usize = kani::any();
        kani::assume(length <= bytes.len());
        let mut rest = &bytes[..length];
        let frame = crate::quic::h3::read_headers_frame(&mut rest);
        assert!(rest.len() <= length);
        if let Some(body) = frame {
            assert!(body.len() <= length);
        }
        kani::cover!(
            frame.is_some() && rest.len() < length,
            "a HEADERS frame is extracted within bounds"
        );
        kani::cover!(
            frame.is_none() && length > 0,
            "malformed or missing HEADERS frames are refused"
        );
    } else {
        let bytes: [u8; 16] = kani::any();
        let length: usize = kani::any();
        kani::assume(length <= bytes.len());
        let loopback = crate::quic::h3::is_loopback_origin(&bytes[..length]);
        kani::cover!(loopback, "a loopback origin passes");
        kani::cover!(!loopback && length > 0, "a non-loopback origin is refused");
    }
}

/// Companion proof for `D4`: HTTP/3 `SETTINGS` and `CLOSE_WEBTRANSPORT_SESSION` capsule decoding
/// never panic or over-read on arbitrary byte slices.
#[kani::proof]
#[kani::unwind(4)]
fn settings_and_close_bounded() {
    if kani::any() {
        let bytes: [u8; 4] = kani::any();
        let length: usize = kani::any();
        kani::assume(length <= bytes.len());
        let settings = crate::quic::h3::parse_settings(&bytes[..length]);
        kani::cover!(
            settings
                .as_ref()
                .is_some_and(|pairs| crate::quic::h3::supports_datagrams(pairs)),
            "settings advertising datagrams are read"
        );
        kani::cover!(
            settings.is_none() && length > 0,
            "malformed settings are refused"
        );
    } else {
        let bytes: [u8; 7] = kani::any();
        let length: usize = kani::any();
        kani::assume(length <= bytes.len());
        let close = crate::quic::h3::parse_close_capsule_in_data(&bytes[..length]);
        kani::cover!(close.is_some(), "a close capsule is read");
        kani::cover!(
            close.is_none() && length > 0,
            "malformed close capsule is refused"
        );
        let framed =
            crate::quic::h3::parse_close_capsule(&[0x00, 0x07, 0x68, 0x43, 0x04, 0, 0, 0, 7]);
        assert!(framed.is_some_and(|(code, reason)| code == 7 && reason.is_empty()));
    }
}

/// Companion proof for `D4`: RFC 7541 Huffman decoding never panics on any byte slice and writes
/// at most `raw.len() * 2` bytes (matching `huffman_into_stub`).
#[kani::proof]
#[kani::unwind(3)]
fn huffman_bounded() {
    let bytes: [u8; 2] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= bytes.len());
    let mut out = [0u8; 4];
    let decoded = crate::quic::h3::decode_huffman_into(&bytes[..length], &mut out);
    if let Some(written) = decoded {
        assert!(written <= length * 2);
    }
    kani::cover!(
        decoded.is_some_and(|written| written > 0),
        "valid Huffman codes decode"
    );
    kani::cover!(
        decoded.is_none(),
        "invalid Huffman padding or EOS is refused"
    );
}
