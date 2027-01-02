//! Arbitrary bytes fed into the HTTP/3 WebTransport page request, settings, Huffman, origin,
//! and close-capsule parsers. No input may panic or consume more than its slice length.
#![no_main]

use dotaoss_delta_stream::quic::h3::{
    classify_browser, decode_huffman, encode_close_capsule, format_settings, is_loopback_origin,
    origin_allowed, parse_close_capsule, parse_page_request, parse_settings, read_page_request,
    read_quic_varint, supports_datagrams,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut slice = data;
    if let Some(request) = read_page_request(&mut slice) {
        assert!(slice.len() <= data.len());
        assert!(!request.path.is_empty());
        let _ = origin_allowed(&request.origin, &[]);
    }
    assert!(slice.len() <= data.len());

    if let Some(request) = parse_page_request(data) {
        assert!(!request.path.is_empty());
        let _ = classify_browser(&request.user_agent, &[]);
    }

    if let Some(settings) = parse_settings(data) {
        let _ = supports_datagrams(&settings);
        let _ = format_settings(&settings);
        let _ = classify_browser(&[], &settings);
    }

    if let Some((code, reason)) = parse_close_capsule(data) {
        let reencoded = encode_close_capsule(code, &reason);
        if reencoded.len() <= dotaoss_delta_stream::quic::h3::MAX_CLOSE_BYTES {
            assert_eq!(parse_close_capsule(&reencoded), Some((code, reason)));
        }
    }

    let _ = decode_huffman(data);
    let _ = is_loopback_origin(data);
    let mut varint_slice = data;
    let _ = read_quic_varint(&mut varint_slice);
    assert!(varint_slice.len() <= data.len());
});
