//! Server-side HTTP/3 and WebTransport handshake over `quinn`.
//!
//! Pure byte parsing and request validation live at the top of this module with zero I/O
//! dependencies so they can be audited for panic-freedom, proved with Kani, and fuzzed directly.

use std::fmt::Write as _;

/// Maximum bytes accepted in an HTTP/3 `HEADERS` frame for a WebTransport request.
pub const MAX_REQUEST_BYTES: usize = 4_096;
/// Maximum bytes accepted in an HTTP/3 `SETTINGS` frame.
pub const MAX_SETTINGS_BYTES: usize = 1_024;
/// Maximum bytes buffered on a WebTransport CONNECT stream while waiting for its close capsule.
pub const MAX_CLOSE_BYTES: usize = 2_048;
/// Maximum HTTP/3 frames read on the request stream before finding `HEADERS`.
pub const MAX_LEADING_FRAMES: usize = 4;

/// HTTP/3 frame types.
pub const FRAME_DATA: u64 = 0x00;
pub const FRAME_HEADERS: u64 = 0x01;
pub const FRAME_SETTINGS: u64 = 0x04;

/// HTTP/3 and WebTransport unidirectional / bidirectional stream prefixes.
pub const STREAM_CONTROL: u64 = 0x00;
pub const STREAM_QPACK_ENCODER: u64 = 0x02;
pub const STREAM_QPACK_DECODER: u64 = 0x03;
pub const STREAM_WEBTRANSPORT_BI: u64 = 0x41;
pub const STREAM_WEBTRANSPORT_UNI: u64 = 0x54;

/// HTTP/3 settings identifiers relevant to WebTransport negotiation.
pub const SETTING_ENABLE_CONNECT_PROTOCOL: u64 = 0x08;
pub const SETTING_H3_DATAGRAM: u64 = 0x33;
pub const SETTING_H3_DATAGRAM_DRAFT: u64 = 0xff_d277;
pub const SETTING_WEBTRANSPORT_MAX_SESSIONS_DRAFT02: u64 = 0x2b60_3742;
pub const SETTING_WEBTRANSPORT_MAX_SESSIONS_DRAFT07: u64 = 0xc671_706a;

/// WebTransport capsule type that closes a session with an application code and reason.
pub const CAPSULE_CLOSE_WEBTRANSPORT_SESSION: u64 = 0x2843;

/// Settings advertised by the server: extended CONNECT, H3 datagrams, and WebTransport drafts.
/// No dynamic QPACK table capacity is advertised (default zero).
pub const SERVER_SETTINGS: [u64; 4] = [
    SETTING_ENABLE_CONNECT_PROTOCOL,
    SETTING_H3_DATAGRAM,
    SETTING_WEBTRANSPORT_MAX_SESSIONS_DRAFT07,
    SETTING_WEBTRANSPORT_MAX_SESSIONS_DRAFT02,
];

/// HTTP/3 `HEADERS` response carrying static-indexed `:status 200`.
#[cfg(feature = "quic-server")]
const RESPONSE_OK: [u8; 5] = [0x01, 0x03, 0x00, 0x00, 0xd9];
/// HTTP/3 `HEADERS` response carrying static-indexed `:status 403`.
#[cfg(feature = "quic-server")]
const RESPONSE_FORBIDDEN: [u8; 6] = [0x01, 0x04, 0x00, 0x00, 0xff, 0x05];
/// HTTP/3 `H3_NO_ERROR` connection close code.
#[cfg(feature = "quic-server")]
const H3_NO_ERROR: u32 = 0x100;

/// Canonical Huffman code bit lengths (RFC 7541 Appendix B).
#[rustfmt::skip]
const HUFFMAN_BITS: [u8; 256] = [
    13,23,28,28,28,28,28,28,28,24,30,28,28,30,28,28,28,28,28,28,28,28,30,28,28,28,28,28,28,28,28,28,
     6,10,10,12,13, 6, 8,11,10,10, 8,11, 8, 6, 6, 6, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 7, 8,15, 6,12,10,
    13, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 8, 7, 8,13,19,13,14, 6,
    15, 5, 6, 5, 6, 5, 6, 6, 6, 5, 7, 7, 6, 6, 6, 5, 6, 7, 6, 5, 5, 6, 7, 7, 7, 7, 7,15,11,14,13,28,
    20,22,20,20,22,22,22,23,22,23,23,23,23,23,24,23,24,24,22,23,24,23,23,23,23,21,22,23,22,23,23,24,
    22,21,20,22,22,23,23,21,23,22,22,24,21,22,23,23,21,21,22,21,23,22,23,23,20,22,22,22,23,22,22,23,
    26,26,20,19,22,23,22,25,26,26,26,27,27,26,24,25,19,21,26,27,27,26,27,24,21,21,26,26,28,27,27,27,
    20,24,20,21,22,21,21,23,22,22,25,25,24,24,26,23,26,27,26,26,27,27,27,27,27,28,27,27,27,27,27,26,
];

const HUFFMAN_LONGEST: usize = 30;
static HUFFMAN_CODES: HuffmanCodes = build_huffman_codes();

struct HuffmanCodes {
    first: [u32; HUFFMAN_LONGEST + 1],
    start: [usize; HUFFMAN_LONGEST + 2],
    byte: [u8; 256],
}

#[allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "const-evaluated RFC 7541 Huffman table over fixed 1..=30 and 0..256 bounds"
)]
const fn build_huffman_codes() -> HuffmanCodes {
    let mut table = HuffmanCodes {
        first: [0; HUFFMAN_LONGEST + 1],
        start: [0; HUFFMAN_LONGEST + 2],
        byte: [0; 256],
    };
    let mut len = 1usize;
    let mut at = 0usize;
    let mut code = 0u32;
    while len <= HUFFMAN_LONGEST {
        code <<= 1;
        table.first[len] = code;
        table.start[len] = at;
        let mut b = 0usize;
        while b < 256 {
            if HUFFMAN_BITS[b] as usize == len {
                table.byte[at] = b as u8;
                at += 1;
                code += 1;
            }
            b += 1;
        }
        len += 1;
    }
    table.start[HUFFMAN_LONGEST + 1] = at;
    table
}

/// Feeds one MSB-first bit into the canonical RFC 7541 Huffman decoder.
fn decode_huffman_bit(
    bit: u32,
    code: &mut u32,
    len: &mut usize,
    out: &mut [u8],
    written: &mut usize,
) -> Option<()> {
    *code = (*code << 1) | bit;
    *len = len.wrapping_add(1);
    let first = *HUFFMAN_CODES.first.get(*len)?;
    let start = *HUFFMAN_CODES.start.get(*len)?;
    let end = *HUFFMAN_CODES.start.get(len.wrapping_add(1))?;
    if let Some(offset) = code.checked_sub(first)
        && let Ok(offset) = usize::try_from(offset)
        && let Some(at) = offset.checked_add(start)
        && at < end
    {
        *out.get_mut(*written)? = *HUFFMAN_CODES.byte.get(at)?;
        *written = written.wrapping_add(1);
        *code = 0;
        *len = 0;
    } else if *len == HUFFMAN_LONGEST {
        return None;
    }
    Some(())
}

/// Decodes an RFC 7541 canonical Huffman-encoded byte string into `out`, returning the number of
/// bytes written (always at most `raw.len() * 2`).
pub fn decode_huffman_into(raw: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut written = 0usize;
    let mut code = 0u32;
    let mut len = 0usize;
    for &byte in raw {
        decode_huffman_bit(
            u32::from(byte & 0x80 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x40 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x20 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x10 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x08 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x04 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x02 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
        decode_huffman_bit(
            u32::from(byte & 0x01 != 0),
            &mut code,
            &mut len,
            out,
            &mut written,
        )?;
    }
    // RFC 7541 §5.2: trailing padding must be at most 7 bits of all ones.
    if len < 8 && code == (1u32 << len).wrapping_sub(1) {
        Some(written)
    } else {
        None
    }
}

/// Decodes an RFC 7541 canonical Huffman-encoded byte string.
pub fn decode_huffman(raw: &[u8]) -> Option<Vec<u8>> {
    // Shortest RFC 7541 Huffman code is 5 bits, so decoded length is at most floor(8/5 * len) <= 2 * len.
    let mut out = vec![0u8; raw.len().saturating_mul(2)];
    let written = decode_huffman_into(raw, &mut out)?;
    out.truncate(written);
    Some(out)
}

/// Reads a QPACK prefix integer (RFC 9204 §4.1.1) where `prefix` is in `1..=8`.
fn qpack_int(input: &mut &[u8], prefix: u32) -> Option<usize> {
    let most = (1usize << prefix).wrapping_sub(1);
    let (&first, rest) = input.split_first()?;
    *input = rest;
    let mut value = usize::from(first) & most;
    if value < most {
        return Some(value);
    }
    let (&b0, rest) = input.split_first()?;
    *input = rest;
    value = value.checked_add(usize::from(b0 & 0x7f))?;
    if b0 < 0x80 {
        return Some(value);
    }
    let (&b1, rest) = input.split_first()?;
    *input = rest;
    value = value.checked_add(usize::from(b1 & 0x7f) << 7)?;
    if b1 < 0x80 {
        return Some(value);
    }
    let (&b2, rest) = input.split_first()?;
    *input = rest;
    value = value.checked_add(usize::from(b2 & 0x7f) << 14)?;
    (b2 < 0x80).then_some(value)
}

#[derive(Clone, Copy)]
pub(crate) enum RawField<'a> {
    Plain(&'a [u8]),
    Packed(&'a [u8]),
}

impl<'a> RawField<'a> {
    #[cfg(kani)]
    pub(crate) const fn tag_and_len(self) -> (bool, usize) {
        match self {
            Self::Plain(raw) => (false, raw.len()),
            Self::Packed(raw) => (true, raw.len()),
        }
    }

    fn materialize(self, scratch: &mut [u8]) -> Option<Vec<u8>> {
        match self {
            Self::Plain(raw) => Some(raw.to_vec()),
            Self::Packed(raw) => {
                let written = decode_huffman_into(raw, scratch)?;
                Some(scratch.get(..written)?.to_vec())
            }
        }
    }
}

fn read_qpack_field<'a>(input: &mut &'a [u8], prefix: u32) -> Option<RawField<'a>> {
    let packed = (*input.first()? >> prefix) & 1 == 1;
    let length = qpack_int(input, prefix)?;
    let (raw, rest) = input.split_at_checked(length)?;
    *input = rest;
    Some(if packed {
        RawField::Packed(raw)
    } else {
        RawField::Plain(raw)
    })
}

fn decode_qpack_field<'a>(field: RawField<'a>, scratch: &'a mut [u8]) -> Option<&'a [u8]> {
    match field {
        RawField::Plain(raw) => Some(raw),
        RawField::Packed(raw) => {
            let written = decode_huffman_into(raw, scratch)?;
            scratch.get(..written)
        }
    }
}

/// Tracked HTTP/3 header names for WebTransport `CONNECT` requests.
#[derive(Clone, Copy)]
enum HeaderName {
    Method,
    Scheme,
    Protocol,
    Authority,
    Path,
    Origin,
    UserAgent,
    UnknownPseudo,
    Other,
}

impl HeaderName {
    fn from_bytes(bytes: &[u8]) -> Self {
        match bytes {
            [b':', b'm', b'e', b't', b'h', b'o', b'd'] => Self::Method,
            [b':', b's', b'c', b'h', b'e', b'm', b'e'] => Self::Scheme,
            [b':', b'p', b'r', b'o', b't', b'o', b'c', b'o', b'l'] => Self::Protocol,
            [b':', b'a', b'u', b't', b'h', b'o', b'r', b'i', b't', b'y'] => Self::Authority,
            [b':', b'p', b'a', b't', b'h'] => Self::Path,
            [b'o', b'r', b'i', b'g', b'i', b'n'] => Self::Origin,
            [b'u', b's', b'e', b'r', b'-', b'a', b'g', b'e', b'n', b't'] => Self::UserAgent,
            [b':', ..] => Self::UnknownPseudo,
            _ => Self::Other,
        }
    }
}

/// QPACK static table entries relevant to WebTransport CONNECT requests (RFC 9204 Appendix A).
fn static_table(index: usize) -> Option<(HeaderName, &'static [u8])> {
    Some(match index {
        0 => (HeaderName::Authority, b""),
        1 => (HeaderName::Path, b"/"),
        15 => (HeaderName::Method, b"CONNECT"),
        16..=21 => (HeaderName::Method, b"?"),
        22 => (HeaderName::Scheme, b"http"),
        23 => (HeaderName::Scheme, b"https"),
        24..=28 | 63..=71 => (HeaderName::UnknownPseudo, b""),
        90 => (HeaderName::Origin, b""),
        95 => (HeaderName::UserAgent, b""),
        2..=98 => (HeaderName::Other, b""),
        _ => return None,
    })
}

/// Validated fields from a browser's HTTP/3 WebTransport `CONNECT` request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageRequest {
    pub path: Vec<u8>,
    pub origin: Vec<u8>,
    pub user_agent: Vec<u8>,
}

/// Accumulated header fields while scanning a WebTransport `CONNECT` `HEADERS` block.
#[derive(Default)]
pub(crate) struct HeaderState<'a> {
    pub(crate) method: Option<bool>,
    pub(crate) scheme: Option<bool>,
    pub(crate) protocol: Option<bool>,
    pub(crate) authority: Option<bool>,
    pub(crate) path: Option<RawField<'a>>,
    pub(crate) origin: Option<RawField<'a>>,
    pub(crate) user_agent: Option<RawField<'a>>,
}

impl<'a> HeaderState<'a> {
    /// Reads and validates one QPACK field line from `rest`, refusing duplicates of any tracked
    /// header and rejecting unknown pseudo-headers.
    pub(crate) fn parse_one_field(
        &mut self,
        rest: &mut &'a [u8],
        scratch: &mut [u8],
    ) -> Option<()> {
        let first = *rest.first()?;
        let (name, static_val) = match first {
            0xc0..=0xff => {
                let (n, v) = static_table(qpack_int(rest, 6)?)?;
                (n, Some(RawField::Plain(v)))
            }
            0x50..=0x5f | 0x70..=0x7f => {
                let (n, _) = static_table(qpack_int(rest, 4)?)?;
                (n, None)
            }
            0x20..=0x3f => {
                let raw_name = read_qpack_field(rest, 3)?;
                let name_slice = decode_qpack_field(raw_name, scratch)?;
                (HeaderName::from_bytes(name_slice), None)
            }
            _ => return None,
        };
        let raw_value = match static_val {
            Some(v) => v,
            None => read_qpack_field(rest, 7)?,
        };
        let value_slice = decode_qpack_field(raw_value, scratch)?;
        match name {
            HeaderName::Method => {
                let is_connect = matches!(value_slice, [b'C', b'O', b'N', b'N', b'E', b'C', b'T']);
                if self.method.replace(is_connect).is_some() {
                    return None;
                }
            }
            HeaderName::Scheme => {
                let is_https = matches!(value_slice, [b'h', b't', b't', b'p', b's']);
                if self.scheme.replace(is_https).is_some() {
                    return None;
                }
            }
            HeaderName::Protocol => {
                let is_wt = matches!(
                    value_slice,
                    [
                        b'w', b'e', b'b', b't', b'r', b'a', b'n', b's', b'p', b'o', b'r', b't',
                    ]
                );
                if self.protocol.replace(is_wt).is_some() {
                    return None;
                }
            }
            HeaderName::Authority => {
                if self.authority.replace(!value_slice.is_empty()).is_some() {
                    return None;
                }
            }
            HeaderName::Path => {
                if value_slice.is_empty() || self.path.replace(raw_value).is_some() {
                    return None;
                }
            }
            HeaderName::Origin => {
                if self.origin.replace(raw_value).is_some() {
                    return None;
                }
            }
            HeaderName::UserAgent => {
                if self.user_agent.replace(raw_value).is_some() {
                    return None;
                }
            }
            HeaderName::UnknownPseudo => return None,
            HeaderName::Other => {}
        }
        Some(())
    }

    pub(crate) fn finish(self, scratch: &mut [u8]) -> Option<PageRequest> {
        let path_field = self.path?;
        if self.method != Some(true)
            || self.scheme != Some(true)
            || self.protocol != Some(true)
            || self.authority != Some(true)
        {
            return None;
        }
        let path = path_field.materialize(scratch)?;
        if path.is_empty() {
            return None;
        }
        let origin = match self.origin {
            Some(field) => field.materialize(scratch)?,
            None => Vec::new(),
        };
        let user_agent = match self.user_agent {
            Some(field) => field.materialize(scratch)?,
            None => Vec::new(),
        };
        Some(PageRequest {
            path,
            origin,
            user_agent,
        })
    }
}

/// Parses a QPACK header block of an HTTP/3 `HEADERS` frame.
///
/// Only a well-formed `CONNECT` request for `webtransport` over `https` using zero dynamic QPACK
/// table state is accepted. Every tracked pseudo-header or field (`:method`, `:scheme`,
/// `:protocol`, `:authority`, `:path`, `origin`, `user-agent`) may appear at most once, and all
/// required pseudo-headers must be present. Unknown pseudo-headers are rejected.
pub fn parse_page_request(bytes: &[u8]) -> Option<PageRequest> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return None;
    }
    // We offer no dynamic QPACK table: Required Insert Count == 0, Sign == 0, Delta Base == 0.
    let [0, 0, body @ ..] = bytes else {
        return None;
    };
    let mut rest = body;
    let mut scratch = vec![0u8; rest.len().saturating_mul(2)];
    let mut state = HeaderState::default();
    while !rest.is_empty() {
        state.parse_one_field(&mut rest, &mut scratch)?;
    }
    state.finish(&mut scratch)
}

/// Writes a QUIC variable-length integer (RFC 9000 §16).
pub fn write_quic_varint(out: &mut Vec<u8>, value: u64) {
    match value {
        0..=0x3f => out.push(value as u8),
        0x40..=0x3fff => out.extend_from_slice(&((value as u16) | 0x4000).to_be_bytes()),
        0x4000..=0x3fff_ffff => {
            out.extend_from_slice(&((value as u32) | 0x8000_0000).to_be_bytes());
        }
        _ => out.extend_from_slice(&(value | 0xc000_0000_0000_0000).to_be_bytes()),
    }
}

/// Reads a QUIC variable-length integer (RFC 9000 §16) from a byte slice.
pub fn read_quic_varint(input: &mut &[u8]) -> Option<u64> {
    let first = *input.first()?;
    let length = 1usize << (first >> 6);
    let (raw, rest) = input.split_at_checked(length)?;
    *input = rest;
    let value = match *raw {
        [a] => u64::from(a & 0x3f),
        [a, b] => u64::from(u16::from_be_bytes([a & 0x3f, b])),
        [a, b, c, d] => u64::from(u32::from_be_bytes([a & 0x3f, b, c, d])),
        [a, b, c, d, e, f, g, h] => u64::from_be_bytes([a & 0x3f, b, c, d, e, f, g, h]),
        _ => return None,
    };
    Some(value)
}

/// Reads up to [`MAX_LEADING_FRAMES`] HTTP/3 frames from `input` until a `HEADERS` frame is found
/// and returns its raw payload (at most [`MAX_REQUEST_BYTES`]).
///
/// Advances `input` only over the frames consumed and never reads past the slice length.
pub fn read_headers_frame<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    for _ in 0..MAX_LEADING_FRAMES {
        let kind = read_quic_varint(input)?;
        let length = usize::try_from(read_quic_varint(input)?).ok()?;
        if length > MAX_REQUEST_BYTES {
            return None;
        }
        let (body, rest) = input.split_at_checked(length)?;
        *input = rest;
        if kind == FRAME_HEADERS {
            return Some(body);
        }
    }
    None
}

/// Reads up to [`MAX_LEADING_FRAMES`] HTTP/3 frames from `input` until a `HEADERS` frame is found
/// and parsed as a WebTransport request.
///
/// Advances `input` only over the frames consumed and never reads past the slice length.
pub fn read_page_request(input: &mut &[u8]) -> Option<PageRequest> {
    parse_page_request(read_headers_frame(input)?)
}

/// Parses an HTTP/3 `SETTINGS` frame payload into `(identifier, value)` pairs.
pub fn parse_settings(bytes: &[u8]) -> Option<Vec<(u64, u64)>> {
    if bytes.len() > MAX_SETTINGS_BYTES {
        return None;
    }
    let mut rest = bytes;
    let mut pairs = vec![(0u64, 0u64); bytes.len() >> 1];
    let mut count = 0usize;
    while !rest.is_empty() {
        let entry = (read_quic_varint(&mut rest)?, read_quic_varint(&mut rest)?);
        *pairs.get_mut(count)? = entry;
        count = count.wrapping_add(1);
    }
    pairs.truncate(count);
    Some(pairs)
}

/// Returns whether peer `SETTINGS` advertise HTTP/3 datagram support.
pub fn supports_datagrams(settings: &[(u64, u64)]) -> bool {
    settings.iter().any(|&(id, value)| {
        matches!(id, SETTING_H3_DATAGRAM | SETTING_H3_DATAGRAM_DRAFT) && value == 1
    })
}

/// Returns whether an HTTP/3 setting identifier is a GREASE value (`0x1f * N + 0x21`).
pub const fn is_grease_setting(id: u64) -> bool {
    id >= 0x21 && id.wrapping_sub(0x21).is_multiple_of(31)
}

/// Scans capsules inside one HTTP/3 `DATA` frame payload for `CLOSE_WEBTRANSPORT_SESSION`.
pub fn parse_close_capsule_in_data(mut frame: &[u8]) -> Option<(u32, Vec<u8>)> {
    while !frame.is_empty() {
        let capsule = read_quic_varint(&mut frame)?;
        let cap_len = usize::try_from(read_quic_varint(&mut frame)?).ok()?;
        let (body, after_cap) = frame.split_at_checked(cap_len)?;
        frame = after_cap;
        if capsule == CAPSULE_CLOSE_WEBTRANSPORT_SESSION {
            let (code_bytes, reason) = body.split_first_chunk::<4>()?;
            return Some((u32::from_be_bytes(*code_bytes), reason.to_vec()));
        }
    }
    None
}

/// Parses a `CLOSE_WEBTRANSPORT_SESSION` capsule carried inside an HTTP/3 `DATA` frame.
pub fn parse_close_capsule(bytes: &[u8]) -> Option<(u32, Vec<u8>)> {
    if bytes.len() > MAX_CLOSE_BYTES {
        return None;
    }
    let mut rest = bytes;
    while !rest.is_empty() {
        let kind = read_quic_varint(&mut rest)?;
        let length = usize::try_from(read_quic_varint(&mut rest)?).ok()?;
        let (frame, after) = rest.split_at_checked(length)?;
        rest = after;
        if kind != FRAME_DATA {
            continue;
        }
        if let Some(found) = parse_close_capsule_in_data(frame) {
            return Some(found);
        }
    }
    None
}

/// Checks whether a requested `:path` matches the configured path exactly.
pub fn path_matches(requested: &[u8], expected: &[u8]) -> bool {
    requested == expected
}

/// Checks whether a page's `Origin` header is permitted.
///
/// When `allowed` is empty, only loopback origins (`http`/`https` on `localhost`, `127.0.0.1`, or
/// `[::1]`, with an optional valid port) pass.
pub fn origin_allowed(origin: &[u8], allowed: &[String]) -> bool {
    if origin.is_empty() {
        return false;
    }
    if allowed.is_empty() {
        return is_loopback_origin(origin);
    }
    allowed.iter().any(|entry| entry.as_bytes() == origin)
}

/// Returns whether `origin` is a well-formed loopback origin (`http` or `https` on `localhost`,
/// `127.0.0.1`, or `[::1]`, with no userinfo, path, or trailing junk).
pub fn is_loopback_origin(origin: &[u8]) -> bool {
    let host_port = match origin {
        [b'h', b't', b't', b'p', b':', b'/', b'/', rest @ ..] => rest,
        [b'h', b't', b't', b'p', b's', b':', b'/', b'/', rest @ ..] => rest,
        _ => return false,
    };
    let tail = match host_port {
        [
            b'l',
            b'o',
            b'c',
            b'a',
            b'l',
            b'h',
            b'o',
            b's',
            b't',
            rest @ ..,
        ] => rest,
        [
            b'1',
            b'2',
            b'7',
            b'.',
            b'0',
            b'.',
            b'0',
            b'.',
            b'1',
            rest @ ..,
        ] => rest,
        [b'[', b':', b':', b'1', b']', rest @ ..] => rest,
        _ => return false,
    };
    if tail.is_empty() {
        return true;
    }
    let [b':', port_bytes @ ..] = tail else {
        return false;
    };
    let Some(port) = parse_port(port_bytes) else {
        return false;
    };
    port >= 1
}

fn parse_port(bytes: &[u8]) -> Option<u16> {
    if bytes.is_empty() || bytes.len() > 5 || bytes.first() == Some(&b'0') {
        return None;
    }
    let digit = |byte: u8| {
        byte.is_ascii_digit()
            .then(|| u32::from(byte.wrapping_sub(b'0')))
    };
    let port = match *bytes {
        [a] => digit(a)?,
        [a, b] => digit(a)?.wrapping_mul(10).wrapping_add(digit(b)?),
        [a, b, c] => digit(a)?
            .wrapping_mul(100)
            .wrapping_add(digit(b)?.wrapping_mul(10))
            .wrapping_add(digit(c)?),
        [a, b, c, d] => digit(a)?
            .wrapping_mul(1_000)
            .wrapping_add(digit(b)?.wrapping_mul(100))
            .wrapping_add(digit(c)?.wrapping_mul(10))
            .wrapping_add(digit(d)?),
        [a, b, c, d, e] => digit(a)?
            .wrapping_mul(10_000)
            .wrapping_add(digit(b)?.wrapping_mul(1_000))
            .wrapping_add(digit(c)?.wrapping_mul(100))
            .wrapping_add(digit(d)?.wrapping_mul(10))
            .wrapping_add(digit(e)?),
        _ => return None,
    };
    u16::try_from(port).ok()
}

/// Broad browser family identified for once-per-family draft-settings logging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserKind {
    Chromium,
    Firefox,
    Other,
}

impl BrowserKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chromium => "chromium",
            Self::Firefox => "firefox",
            Self::Other => "other",
        }
    }

    #[cfg(feature = "quic-server")]
    pub(crate) const fn bit(self) -> u8 {
        match self {
            Self::Chromium => 1 << 0,
            Self::Firefox => 1 << 1,
            Self::Other => 1 << 2,
        }
    }
}

/// Classifies the browser kind from its `user-agent` header and HTTP/3 settings.
pub fn classify_browser(user_agent: &[u8], settings: &[(u64, u64)]) -> BrowserKind {
    if contains_subslice(user_agent, b"Firefox/") {
        return BrowserKind::Firefox;
    }
    if contains_subslice(user_agent, b"Chrome/") || contains_subslice(user_agent, b"Chromium/") {
        return BrowserKind::Chromium;
    }
    let has_connect = settings
        .iter()
        .any(|&(id, value)| id == SETTING_ENABLE_CONNECT_PROTOCOL && value == 1);
    let has_draft02 = settings
        .iter()
        .any(|&(id, value)| id == SETTING_WEBTRANSPORT_MAX_SESSIONS_DRAFT02 && value == 1);
    if has_draft02 && has_connect {
        BrowserKind::Firefox
    } else if has_draft02 {
        BrowserKind::Chromium
    } else {
        BrowserKind::Other
    }
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// Formats non-GREASE HTTP/3 settings pairs as `0x<id>=<value>` tokens for structured logs.
pub fn format_settings(settings: &[(u64, u64)]) -> String {
    let mut out = String::new();
    for &(id, value) in settings {
        if is_grease_setting(id) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        if write!(out, "{id:#x}={value}").is_err() {
            break;
        }
    }
    out
}

/// Encodes the server's HTTP/3 control stream preface (`0x00`, `SETTINGS` frame).
pub fn encode_server_settings_stream() -> Vec<u8> {
    let mut body = Vec::new();
    for id in SERVER_SETTINGS {
        write_quic_varint(&mut body, id);
        write_quic_varint(&mut body, 1);
    }
    let mut stream = Vec::new();
    write_quic_varint(&mut stream, STREAM_CONTROL);
    write_quic_varint(&mut stream, FRAME_SETTINGS);
    write_quic_varint(&mut stream, body.len() as u64);
    stream.extend_from_slice(&body);
    stream
}

/// Encodes a `CLOSE_WEBTRANSPORT_SESSION` capsule wrapped in an HTTP/3 `DATA` frame.
pub fn encode_close_capsule(code: u32, reason: &[u8]) -> Vec<u8> {
    let mut capsule = Vec::new();
    write_quic_varint(&mut capsule, CAPSULE_CLOSE_WEBTRANSPORT_SESSION);
    let reason_len = reason.len() as u64;
    write_quic_varint(&mut capsule, reason_len.saturating_add(4));
    capsule.extend_from_slice(&code.to_be_bytes());
    capsule.extend_from_slice(reason);

    let mut frame = Vec::new();
    write_quic_varint(&mut frame, FRAME_DATA);
    write_quic_varint(&mut frame, capsule.len() as u64);
    frame.extend_from_slice(&capsule);
    frame
}

// ---------------------------------------------------------------------------
// Async quinn server-side HTTP/3 + WebTransport session driver (`quic-server`)
// ---------------------------------------------------------------------------

#[cfg(feature = "quic-server")]
mod server_io {
    use std::sync::Mutex;
    use std::time::Duration;

    use bytes::Bytes;
    use quinn::{Connection, RecvStream, SendStream};

    use super::{
        FRAME_HEADERS, FRAME_SETTINGS, MAX_CLOSE_BYTES, MAX_LEADING_FRAMES, MAX_REQUEST_BYTES,
        MAX_SETTINGS_BYTES, PageRequest, RESPONSE_FORBIDDEN, RESPONSE_OK, STREAM_CONTROL,
        STREAM_QPACK_DECODER, STREAM_QPACK_ENCODER, STREAM_WEBTRANSPORT_BI,
        STREAM_WEBTRANSPORT_UNI, encode_close_capsule, encode_server_settings_stream,
        parse_close_capsule, parse_page_request, parse_settings, supports_datagrams,
        write_quic_varint,
    };
    use crate::quic::PeerClose;

    const CLOSE_GRACE: Duration = Duration::from_secs(1);

    pub(crate) fn deadline_after(timeout: Duration) -> tokio::time::Instant {
        let now = tokio::time::Instant::now();
        now.checked_add(timeout)
            .or_else(|| now.checked_add(Duration::from_secs(86_400)))
            .unwrap_or(now)
    }

    async fn refuse_stream(conn: &Connection, mut send: SendStream, grace: Duration) {
        let _grace = tokio::time::timeout(grace, async {
            let _write = send.write_all(&RESPONSE_FORBIDDEN).await;
            let _finish = send.finish();
            let _closed = conn.closed().await;
        })
        .await;
        conn.close(super::H3_NO_ERROR.into(), b"");
    }

    async fn read_varint(stream: &mut RecvStream) -> Option<u64> {
        let mut buf = [0u8; 8];
        let first = buf.get_mut(..1)?;
        stream.read_exact(first).await.ok()?;
        let lead = *buf.first()?;
        let length = 1usize << (lead >> 6);
        if let Some(slot) = buf.first_mut() {
            *slot &= 0x3f;
        }
        if length > 1 {
            let tail = buf.get_mut(1..length)?;
            stream.read_exact(tail).await.ok()?;
        }
        let used = buf.get(..length)?;
        let mut value = 0u64;
        for &byte in used {
            value = (value << 8) | u64::from(byte);
        }
        Some(value)
    }

    async fn read_settings(stream: &mut RecvStream) -> Option<Vec<(u64, u64)>> {
        if read_varint(stream).await? != FRAME_SETTINGS {
            return None;
        }
        let length = usize::try_from(read_varint(stream).await?).ok()?;
        if length > MAX_SETTINGS_BYTES {
            return None;
        }
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).await.ok()?;
        parse_settings(&body)
    }

    async fn read_request(recv: &mut RecvStream) -> Option<PageRequest> {
        for _ in 0..MAX_LEADING_FRAMES {
            let kind = read_varint(recv).await?;
            let length = usize::try_from(read_varint(recv).await?).ok()?;
            if length > MAX_REQUEST_BYTES {
                return None;
            }
            let mut body = vec![0u8; length];
            recv.read_exact(&mut body).await.ok()?;
            if kind == FRAME_HEADERS {
                return parse_page_request(&body);
            }
        }
        None
    }

    /// A page that completed HTTP/3 `SETTINGS` and sent a well-formed WebTransport `CONNECT`
    /// request, awaiting path/origin validation. Critical H3 streams stay open while this lives.
    pub struct Asked {
        pub request: PageRequest,
        pub settings: Vec<(u64, u64)>,
        conn: Connection,
        send: SendStream,
        recv: RecvStream,
        deadline: tokio::time::Instant,
        _held: (SendStream, Vec<RecvStream>),
    }

    impl Asked {
        /// Replies with HTTP/3 `:status 403`, waits briefly for the peer to close, and
        /// unconditionally closes the QUIC connection when the grace period expires.
        pub async fn refuse(self) {
            let remaining = self
                .deadline
                .saturating_duration_since(tokio::time::Instant::now());
            let grace = CLOSE_GRACE.min(remaining);
            refuse_stream(&self.conn, self.send, grace).await;
        }

        /// Replies with HTTP/3 `:status 200` within the handshake deadline and upgrades into a
        /// live WebTransport session.
        pub async fn welcome(mut self) -> Option<WebSession> {
            match tokio::time::timeout_at(self.deadline, self.send.write_all(&RESPONSE_OK)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) | Err(_) => {
                    self.conn.close(super::H3_NO_ERROR.into(), b"");
                    return None;
                }
            }
            let Some(session_id) = self.send.id().index().checked_mul(4) else {
                self.conn.close(super::H3_NO_ERROR.into(), b"");
                return None;
            };
            Some(WebSession {
                session_id,
                asked: self,
                buffered: Vec::new(),
                kept_critical: Mutex::new([None, None]),
            })
        }

        pub fn connection(&self) -> &Connection {
            &self.conn
        }
    }

    /// Negotiates server-side HTTP/3 `SETTINGS` and accepts one WebTransport `CONNECT` request
    /// within `timeout`.
    pub async fn accept(conn: Connection, timeout: Duration) -> Option<Asked> {
        accept_until(conn, deadline_after(timeout)).await
    }

    pub(crate) async fn accept_until(
        conn: Connection,
        deadline: tokio::time::Instant,
    ) -> Option<Asked> {
        match tokio::time::timeout_at(deadline, greet(conn.clone(), deadline)).await {
            Ok(Some(asked)) => Some(asked),
            Ok(None) | Err(_) => {
                conn.close(super::H3_NO_ERROR.into(), b"");
                None
            }
        }
    }

    async fn greet(conn: Connection, deadline: tokio::time::Instant) -> Option<Asked> {
        let mut control = conn.open_uni().await.ok()?;
        let hello = encode_server_settings_stream();
        control.write_all(&hello).await.ok()?;

        // The browser's control stream and two empty QPACK streams arrive alongside the CONNECT
        // request in arbitrary order. The `else` arm prevents panicking if a hostile peer opens
        // three non-control uni-streams plus a bi-stream without ever announcing settings.
        let mut held = Vec::new();
        let mut settings = None;
        let mut request_stream = None;
        while settings.is_none() || request_stream.is_none() {
            tokio::select! {
                stream = conn.accept_uni(), if held.len() < 3 => {
                    let mut stream = stream.ok()?;
                    if read_varint(&mut stream).await? == STREAM_CONTROL
                        && settings.replace(read_settings(&mut stream).await?).is_some()
                    {
                        return None;
                    }
                    held.push(stream);
                }
                stream = conn.accept_bi(), if request_stream.is_none() => {
                    request_stream = Some(stream.ok()?);
                }
                else => return None,
            }
        }
        let settings = settings?;
        let (send, mut recv) = request_stream?;
        if !supports_datagrams(&settings) {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            refuse_stream(&conn, send, CLOSE_GRACE.min(remaining)).await;
            return None;
        }
        let Some(request) = read_request(&mut recv).await else {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            refuse_stream(&conn, send, CLOSE_GRACE.min(remaining)).await;
            return None;
        };
        Some(Asked {
            request,
            settings,
            conn,
            send,
            recv,
            deadline,
            _held: (control, held),
        })
    }

    /// An accepted WebTransport session over HTTP/3.
    pub struct WebSession {
        session_id: u64,
        asked: Asked,
        buffered: Vec<u8>,
        /// Critical HTTP/3 QPACK encoder (`0x02`) and decoder (`0x03`) streams that arrived after
        /// the initial handshake, kept open so dropping them never sends `STOP_SENDING`.
        kept_critical: Mutex<[Option<RecvStream>; 2]>,
    }

    impl WebSession {
        pub const fn session_id(&self) -> u64 {
            self.session_id
        }

        pub fn connection(&self) -> &Connection {
            &self.asked.conn
        }

        fn datagram_prefix(&self) -> Vec<u8> {
            let mut out = Vec::new();
            write_quic_varint(&mut out, self.session_id >> 2);
            out
        }

        fn stream_prefix(&self, kind: u64) -> Vec<u8> {
            let mut out = Vec::new();
            write_quic_varint(&mut out, kind);
            write_quic_varint(&mut out, self.session_id);
            out
        }

        pub fn max_datagram_size(&self) -> usize {
            self.connection()
                .max_datagram_size()
                .unwrap_or(0)
                .saturating_sub(self.datagram_prefix().len())
        }

        pub fn send_datagram(&self, body: &[u8]) -> Result<(), quinn::SendDatagramError> {
            let prefix = self.datagram_prefix();
            let mut out = Vec::with_capacity(prefix.len().saturating_add(body.len()));
            out.extend_from_slice(&prefix);
            out.extend_from_slice(body);
            self.connection().send_datagram(Bytes::from(out))
        }

        pub async fn read_datagram(&self) -> Result<Bytes, quinn::ConnectionError> {
            let expected_quarter = self.session_id >> 2;
            loop {
                let raw = self.connection().read_datagram().await?;
                let mut slice: &[u8] = &raw;
                if let Some(quarter) = super::read_quic_varint(&mut slice)
                    && quarter == expected_quarter
                {
                    let offset = raw.len().saturating_sub(slice.len());
                    return Ok(raw.slice(offset..));
                }
            }
        }

        pub async fn open_uni(&self) -> Result<SendStream, quinn::ConnectionError> {
            let mut stream = self.connection().open_uni().await?;
            let prefix = self.stream_prefix(STREAM_WEBTRANSPORT_UNI);
            stream
                .write_all(&prefix)
                .await
                .map_err(|_| quinn::ConnectionError::LocallyClosed)?;
            Ok(stream)
        }

        fn keep_critical_uni(&self, slot: usize, stream: RecvStream) {
            if let Ok(mut guard) = self.kept_critical.lock()
                && let Some(entry) = guard.get_mut(slot)
                && entry.is_none()
            {
                *entry = Some(stream);
            }
        }

        pub async fn accept_uni(&self) -> Option<RecvStream> {
            loop {
                let mut stream = self.connection().accept_uni().await.ok()?;
                let Some(kind) = read_varint(&mut stream).await else {
                    if self.connection().close_reason().is_some() {
                        return None;
                    }
                    continue;
                };
                match kind {
                    STREAM_WEBTRANSPORT_UNI => {
                        let Some(id) = read_varint(&mut stream).await else {
                            if self.connection().close_reason().is_some() {
                                return None;
                            }
                            continue;
                        };
                        if id == self.session_id {
                            return Some(stream);
                        }
                    }
                    STREAM_QPACK_ENCODER => {
                        self.keep_critical_uni(0, stream);
                    }
                    STREAM_QPACK_DECODER => {
                        self.keep_critical_uni(1, stream);
                    }
                    _ => {}
                }
            }
        }

        pub async fn open_bi(&self) -> Result<(SendStream, RecvStream), quinn::ConnectionError> {
            let (mut send, recv) = self.connection().open_bi().await?;
            let prefix = self.stream_prefix(STREAM_WEBTRANSPORT_BI);
            send.write_all(&prefix)
                .await
                .map_err(|_| quinn::ConnectionError::LocallyClosed)?;
            Ok((send, recv))
        }

        pub async fn accept_bi(&self) -> Option<(SendStream, RecvStream)> {
            loop {
                let (send, mut recv) = self.connection().accept_bi().await.ok()?;
                let Some(kind) = read_varint(&mut recv).await else {
                    if self.connection().close_reason().is_some() {
                        return None;
                    }
                    continue;
                };
                if kind != STREAM_WEBTRANSPORT_BI {
                    continue;
                }
                let Some(id) = read_varint(&mut recv).await else {
                    if self.connection().close_reason().is_some() {
                        return None;
                    }
                    continue;
                };
                if id == self.session_id {
                    return Some((send, recv));
                }
            }
        }

        /// Waits until the page closes the session or the QUIC connection ends.
        /// Cancel-safe: buffered bytes on the CONNECT stream are preserved across polls.
        pub async fn closed(&mut self) -> PeerClose {
            let mut chunk = [0u8; 512];
            loop {
                if let Some((code, reason)) = parse_close_capsule(&self.buffered) {
                    return PeerClose::Application { code, reason };
                }
                if self.buffered.len() > MAX_CLOSE_BYTES {
                    return PeerClose::OversizedClose;
                }
                match self.asked.recv.read(&mut chunk).await {
                    Ok(Some(count)) => {
                        if let Some(slice) = chunk.get(..count) {
                            self.buffered.extend_from_slice(slice);
                        }
                    }
                    Ok(None) => return PeerClose::StreamClosed,
                    Err(_) => {
                        return self
                            .connection()
                            .close_reason()
                            .map_or(PeerClose::StreamClosed, PeerClose::ConnectionLost);
                    }
                }
            }
        }

        /// Sends a `CLOSE_WEBTRANSPORT_SESSION` capsule, waits briefly for peer acknowledgment,
        /// and unconditionally closes the underlying QUIC connection with `H3_NO_ERROR`.
        pub async fn close(mut self, code: u32, reason: &[u8]) {
            let frame = encode_close_capsule(code, reason);
            let _grace = tokio::time::timeout(CLOSE_GRACE, async {
                let _write = self.asked.send.write_all(&frame).await;
                let _finish = self.asked.send.finish();
                let _closed = self.asked.conn.closed().await;
            })
            .await;
            self.asked.conn.close(super::H3_NO_ERROR.into(), b"");
        }
    }
}

#[cfg(feature = "quic-server")]
pub use server_io::{Asked, WebSession, accept};
#[cfg(feature = "quic-server")]
pub(crate) use server_io::{accept_until, deadline_after};

#[cfg(test)]
mod tests {
    use super::*;

    fn literal(name: &str, value: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let n = name.len();
        if n < 7 {
            out.push(0x20 | n as u8);
        } else {
            out.push(0x27);
            out.push((n - 7) as u8);
        }
        out.extend_from_slice(name.as_bytes());
        out.push(value.len() as u8);
        out.extend_from_slice(value.as_bytes());
        out
    }

    fn request_headers(fields: &[(&str, &str)]) -> Vec<u8> {
        let mut out = vec![0, 0];
        for (name, value) in fields {
            out.extend_from_slice(&literal(name, value));
        }
        out
    }

    fn framed_headers(headers: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        write_quic_varint(&mut out, FRAME_HEADERS);
        write_quic_varint(&mut out, headers.len() as u64);
        out.extend_from_slice(headers);
        out
    }

    const GOOD: [(&str, &str); 6] = [
        (":method", "CONNECT"),
        (":scheme", "https"),
        (":authority", "127.0.0.1:4455"),
        (":path", "/dotaoss"),
        (":protocol", "webtransport"),
        ("origin", "http://127.0.0.1:8080"),
    ];

    #[test]
    fn valid_webtransport_request_is_parsed() {
        let bytes = request_headers(&GOOD);
        assert_eq!(
            parse_page_request(&bytes),
            Some(PageRequest {
                path: b"/dotaoss".to_vec(),
                origin: b"http://127.0.0.1:8080".to_vec(),
                user_agent: Vec::new(),
            })
        );
    }

    #[test]
    fn missing_or_duplicate_fields_are_refused() {
        for skip in 0..5 {
            let fields: Vec<_> = GOOD
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != skip)
                .map(|(_, field)| *field)
                .collect();
            assert_eq!(
                parse_page_request(&request_headers(&fields)),
                None,
                "accepted without field {skip}"
            );
        }
        for &field in &GOOD {
            let mut doubled = GOOD.to_vec();
            doubled.push(field);
            assert_eq!(parse_page_request(&request_headers(&doubled)), None);
        }
        let mut with_ua = GOOD.to_vec();
        with_ua.push(("user-agent", "Mozilla/5.0"));
        let parsed = parse_page_request(&request_headers(&with_ua)).expect("single user-agent");
        assert_eq!(parsed.user_agent, b"Mozilla/5.0");
        with_ua.push(("user-agent", "Chrome/120"));
        assert_eq!(parse_page_request(&request_headers(&with_ua)), None);
    }

    #[test]
    fn unknown_pseudo_header_and_dynamic_table_and_overlong_request_are_refused() {
        let mut unknown = GOOD.to_vec();
        unknown.push((":status", "200"));
        assert_eq!(parse_page_request(&request_headers(&unknown)), None);

        let mut dynamic = request_headers(&GOOD);
        dynamic[0] = 1;
        assert_eq!(parse_page_request(&dynamic), None);

        let mut sign_bit = request_headers(&GOOD);
        sign_bit[1] = 0x80;
        assert_eq!(parse_page_request(&sign_bit), None);

        let oversized = vec![0u8; MAX_REQUEST_BYTES + 1];
        assert_eq!(parse_page_request(&oversized), None);
    }

    #[test]
    fn rfc_7541_huffman_examples_unpack_and_bad_padding_is_refused() {
        assert_eq!(
            decode_huffman(&[
                0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90, 0xf4, 0xff
            ])
            .as_deref(),
            Some(&b"www.example.com"[..])
        );
        assert_eq!(
            decode_huffman(&[0xa8, 0xeb, 0x10, 0x64, 0x9c, 0xbf]).as_deref(),
            Some(&b"no-cache"[..])
        );
        assert_eq!(decode_huffman(&[0xff, 0xff, 0xff, 0xff]), None);
    }

    #[test]
    fn framed_request_skips_unknown_frames_and_bounds_consumption() {
        let headers = request_headers(&GOOD);
        let mut wire = Vec::new();
        // Unknown frame type 0x21 (GREASE) of length 3 before HEADERS.
        write_quic_varint(&mut wire, 0x21);
        write_quic_varint(&mut wire, 3);
        wire.extend_from_slice(b"abc");
        wire.extend_from_slice(&framed_headers(&headers));
        wire.extend_from_slice(b"tail");

        let mut slice = wire.as_slice();
        let req = read_page_request(&mut slice).expect("valid request after unknown frame");
        assert_eq!(req.path, b"/dotaoss");
        assert_eq!(slice, b"tail");
    }

    #[test]
    fn close_capsule_roundtrips_and_truncations_return_none() {
        let whole = encode_close_capsule(7, b"ok");
        assert_eq!(parse_close_capsule(&whole), Some((7, b"ok".to_vec())));
        for prefix in 0..whole.len() {
            assert_eq!(parse_close_capsule(&whole[..prefix]), None);
        }
    }

    #[test]
    fn origin_policy_enforces_allowlist_and_strict_loopback_fallback() {
        for good in [
            "http://localhost",
            "https://localhost",
            "http://localhost:8080",
            "https://localhost:65535",
            "http://127.0.0.1",
            "https://127.0.0.1:4455",
            "http://[::1]",
            "https://[::1]:1234",
        ] {
            assert!(origin_allowed(good.as_bytes(), &[]), "refused {good}");
        }
        for bad in [
            "",
            "null",
            "http://localhost/",
            "http://localhost:0",
            "http://localhost:080",
            "http://localhost:65536",
            "http://localhost:abc",
            "http://localhost.evil.com",
            "http://localhost@evil.com",
            "http://127.0.0.1.evil.com",
            "http://127.0.0.2:8080",
            "http://192.168.1.5:8080",
            "https://example.com",
            "ws://localhost:8080",
        ] {
            assert!(!origin_allowed(bad.as_bytes(), &[]), "accepted {bad}");
        }
        let allowlist = vec!["https://play.example.org".to_owned()];
        assert!(origin_allowed(b"https://play.example.org", &allowlist));
        assert!(!origin_allowed(b"http://127.0.0.1:8080", &allowlist));
    }

    #[test]
    fn arbitrary_mutated_bytes_never_panic() {
        let mut dice = 0x9e37_79b9_7f4a_7c15u64;
        let good = framed_headers(&request_headers(&GOOD));
        for round in 0..200_000u32 {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            let mut bytes = if round.is_multiple_of(2) {
                good.clone()
            } else {
                dice.to_le_bytes()
                    .iter()
                    .cycle()
                    .take((dice as usize) % 64)
                    .copied()
                    .collect()
            };
            if !bytes.is_empty() {
                let at = ((dice >> 20) as usize) % bytes.len();
                bytes[at] = (dice >> 40) as u8;
                if dice.is_multiple_of(3) {
                    bytes.truncate(at);
                }
            }
            let mut slice = bytes.as_slice();
            let _ = read_page_request(&mut slice);
            assert!(slice.len() <= bytes.len());
            let _ = parse_page_request(&bytes);
            let _ = parse_close_capsule(&bytes);
            let _ = parse_settings(&bytes);
        }
    }
}
