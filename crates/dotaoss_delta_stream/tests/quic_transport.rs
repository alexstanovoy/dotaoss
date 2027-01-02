//! Deterministic QUIC + HTTP/3 WebTransport integration and hostile-peer tests.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use dotaoss_delta_stream::quic::h3::{
    self, CAPSULE_CLOSE_WEBTRANSPORT_SESSION, FRAME_DATA, FRAME_HEADERS, FRAME_SETTINGS,
    MAX_CLOSE_BYTES, MAX_REQUEST_BYTES, MAX_SETTINGS_BYTES, STREAM_CONTROL, STREAM_WEBTRANSPORT_BI,
    STREAM_WEBTRANSPORT_UNI, encode_close_capsule, write_quic_varint,
};
use dotaoss_delta_stream::quic::{
    AcceptError, AcceptedPeer, ClientConfig, DEFAULT_CLIENT_RECEIVE_WINDOW,
    DEFAULT_CLIENT_STREAM_RECEIVE_WINDOW, DEFAULT_SERVER_RECEIVE_WINDOW,
    DEFAULT_SERVER_STREAM_RECEIVE_WINDOW, MAX_DATAGRAM_PAYLOAD, PeerClose, QuicClient, QuicServer,
    SELF_SIGNED_DAYS, ServerCertificate, ServerConfig, TransportLimits, WEBTRANSPORT_ALPN,
};
use dotaoss_dev_features::hang_guard;

const TEST_ALPN: &[u8] = b"stream-test/1";
const TEST_PATH: &str = "/dotaoss";
const CLIENT_SETTINGS_WITH_DATAGRAMS: &[u8] = &[0x00, 0x04, 0x02, 0x33, 0x01];

fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().expect("loopback address")
}

fn h3_client(cert_der: rustls::pki_types::CertificateDer<'static>, alpn: &[u8]) -> quinn::Endpoint {
    h3_client_with_window(cert_der, alpn, None)
}

fn h3_client_with_window(
    cert_der: rustls::pki_types::CertificateDer<'static>,
    alpn: &[u8],
    receive_window: Option<u32>,
) -> quinn::Endpoint {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert_der).expect("add self-signed cert");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("TLS 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![alpn.to_vec()];
    let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls).expect("quic client tls");
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    if let Some(window) = receive_window {
        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(Duration::from_secs(2)));
        transport.receive_window(window.into());
        config.transport_config(Arc::new(transport));
    } else {
        config.transport_config(
            TransportLimits::client_default()
                .build()
                .expect("transport"),
        );
    }
    let mut endpoint = quinn::Endpoint::client(loopback()).expect("bind client");
    endpoint.set_default_client_config(config);
    endpoint
}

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

fn framed_connect_request_with_ua(
    path: &str,
    origin: Option<&str>,
    user_agent: Option<&str>,
) -> Vec<u8> {
    let mut headers = vec![0, 0, 0xc0 | 15, 0xc0 | 23];
    // Static name ref 0 (:authority) and 1 (:path).
    headers.push(0x50);
    headers.push(9);
    headers.extend_from_slice(b"127.0.0.1");
    headers.push(0x51);
    headers.push(path.len() as u8);
    headers.extend_from_slice(path.as_bytes());
    headers.extend_from_slice(&literal(":protocol", "webtransport"));
    if let Some(origin) = origin {
        headers.extend_from_slice(&literal("origin", origin));
    }
    if let Some(ua) = user_agent {
        headers.extend_from_slice(&literal("user-agent", ua));
    }
    let mut frame = Vec::new();
    write_quic_varint(&mut frame, FRAME_HEADERS);
    write_quic_varint(&mut frame, headers.len() as u64);
    frame.extend_from_slice(&headers);
    frame
}

fn framed_connect_request(path: &str, origin: Option<&str>) -> Vec<u8> {
    framed_connect_request_with_ua(path, origin, None)
}

/// Drives a raw H3 client sending arbitrary uni-streams and an optional request bi-stream
/// against `h3::accept`, asserting the server never panics.
async fn send_raw_page(uni_streams: &[&[u8]], request_frame: Option<&[u8]>) -> bool {
    let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
        .expect("cert");
    let leaf = cert.chain()[0].clone();
    let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
        .expect("bind server");
    let addr = server.local_addr().expect("local addr");
    let accepted = tokio::spawn(async move {
        let incoming = server.accept_incoming().await.expect("incoming");
        let conn = incoming.await.expect("handshake");
        h3::accept(conn, hang_guard()).await.is_some()
    });

    let client = h3_client(leaf, WEBTRANSPORT_ALPN);
    let conn = client
        .connect(addr, "localhost")
        .expect("connect")
        .await
        .expect("connected");
    let mut held_uni = Vec::new();
    for &payload in uni_streams {
        let mut s = conn.open_uni().await.expect("open uni");
        s.write_all(payload).await.expect("write uni");
        held_uni.push(s);
    }
    let mut held_bi = None;
    if let Some(frame) = request_frame {
        let (mut send, recv) = conn.open_bi().await.expect("open bi");
        send.write_all(frame).await.expect("write bi");
        held_bi = Some((send, recv));
    }
    let ok = tokio::time::timeout(hang_guard(), accepted)
        .await
        .expect("server did not hang")
        .expect("no peer bytes may make the server panic");
    drop((held_uni, held_bi, conn, client));
    ok
}

fn run_async<F: std::future::Future<Output = ()>>(future: F) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
        .block_on(future);
}

#[test]
fn hostile_page_valid_settings_and_request_is_heard() {
    run_async(async {
        let req = framed_connect_request(TEST_PATH, Some("http://127.0.0.1:8080"));
        assert!(
            send_raw_page(
                &[CLIENT_SETTINGS_WITH_DATAGRAMS, &[0x02], &[0x03]],
                Some(&req)
            )
            .await
        );
    });
}

#[test]
fn hostile_page_request_before_settings_is_heard() {
    run_async(async {
        let req = framed_connect_request(TEST_PATH, Some("http://127.0.0.1:8080"));
        assert!(
            send_raw_page(
                &[&[0x02], &[0x03], CLIENT_SETTINGS_WITH_DATAGRAMS],
                Some(&req)
            )
            .await
        );
    });
}

#[test]
fn hostile_page_three_non_control_streams_and_request_does_not_panic() {
    run_async(async {
        let req = framed_connect_request(TEST_PATH, Some("http://127.0.0.1:8080"));
        assert!(!send_raw_page(&[&[0x02], &[0x03], &[0x02]], Some(&req)).await);
    });
}

#[test]
fn hostile_page_without_datagrams_setting_is_rejected() {
    run_async(async {
        let req = framed_connect_request(TEST_PATH, Some("http://127.0.0.1:8080"));
        assert!(!send_raw_page(&[&[0x00, 0x04, 0x02, 0x08, 0x01]], Some(&req)).await);
    });
}

#[test]
fn hostile_page_two_control_streams_is_rejected() {
    run_async(async {
        assert!(
            !send_raw_page(
                &[
                    CLIENT_SETTINGS_WITH_DATAGRAMS,
                    CLIENT_SETTINGS_WITH_DATAGRAMS
                ],
                None,
            )
            .await
        );
    });
}

#[test]
fn hostile_page_request_frame_claiming_over_4kib_is_rejected() {
    run_async(async {
        let mut bad = Vec::new();
        write_quic_varint(&mut bad, FRAME_HEADERS);
        write_quic_varint(&mut bad, (MAX_REQUEST_BYTES + 1) as u64);
        assert!(!send_raw_page(&[CLIENT_SETTINGS_WITH_DATAGRAMS], Some(&bad)).await);
    });
}

#[test]
fn hostile_page_settings_frame_claiming_over_1kib_is_rejected() {
    run_async(async {
        let mut bad_settings = Vec::new();
        write_quic_varint(&mut bad_settings, STREAM_CONTROL);
        write_quic_varint(&mut bad_settings, FRAME_SETTINGS);
        write_quic_varint(&mut bad_settings, (MAX_SETTINGS_BYTES + 1) as u64);
        let req = framed_connect_request(TEST_PATH, Some("http://127.0.0.1:8080"));
        assert!(!send_raw_page(&[&bad_settings], Some(&req)).await);
    });
}

#[test]
fn hostile_page_missing_or_duplicate_header_is_rejected() {
    run_async(async {
        // Missing :protocol.
        let mut missing_proto = vec![0, 0, 0xc0 | 15, 0xc0 | 23, 0x50, 1, b'h', 0xc0 | 1];
        let mut frame_missing = Vec::new();
        write_quic_varint(&mut frame_missing, FRAME_HEADERS);
        write_quic_varint(&mut frame_missing, missing_proto.len() as u64);
        frame_missing.append(&mut missing_proto);
        assert!(!send_raw_page(&[CLIENT_SETTINGS_WITH_DATAGRAMS], Some(&frame_missing)).await);

        // Duplicated :path.
        let mut dup_path = vec![
            0,
            0,
            0xc0 | 15,
            0xc0 | 23,
            0x50,
            1,
            b'h',
            0xc0 | 1,
            0xc0 | 1,
        ];
        dup_path.extend_from_slice(&literal(":protocol", "webtransport"));
        let mut frame_dup = Vec::new();
        write_quic_varint(&mut frame_dup, FRAME_HEADERS);
        write_quic_varint(&mut frame_dup, dup_path.len() as u64);
        frame_dup.append(&mut dup_path);
        assert!(!send_raw_page(&[CLIENT_SETTINGS_WITH_DATAGRAMS], Some(&frame_dup)).await);
    });
}

#[test]
fn hostile_page_wrong_path_and_foreign_origin_receive_403() {
    run_async(async {
        for (case, path, origin, allowlist, expected_err) in [
            (
                "wrong path",
                "/elsewhere",
                Some("http://127.0.0.1:8080"),
                vec![],
                "RejectedPath",
            ),
            (
                "foreign origin (loopback fallback)",
                TEST_PATH,
                Some("https://evil.example"),
                vec![],
                "RejectedOrigin",
            ),
            ("missing origin", TEST_PATH, None, vec![], "RejectedOrigin"),
            (
                "unlisted origin (explicit allowlist)",
                TEST_PATH,
                Some("http://127.0.0.1:8080"),
                vec!["https://allowed.example".to_owned()],
                "RejectedOrigin",
            ),
        ] {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut config = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            config.allowed_origins = allowlist;
            let server = QuicServer::bind(loopback(), config).expect("bind server");
            let addr = server.local_addr().expect("local addr");
            let accepted = tokio::spawn(async move { server.accept().await.expect("incoming") });

            let client = h3_client(leaf, WEBTRANSPORT_ALPN);
            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            let mut control = conn.open_uni().await.expect("open uni");
            control
                .write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let (mut send, mut recv) = conn.open_bi().await.expect("open bi");
            send.write_all(&framed_connect_request(path, origin))
                .await
                .expect("request");

            let response = tokio::time::timeout(hang_guard(), recv.read_to_end(64))
                .await
                .expect("403 response did not hang")
                .expect("read response");
            assert_eq!(
                response,
                vec![0x01, 0x04, 0x00, 0x00, 0xff, 0x05],
                "{case}: expected HTTP/3 :status 403"
            );
            conn.close(0u32.into(), b"done");

            let outcome = tokio::time::timeout(hang_guard(), accepted)
                .await
                .expect("server join")
                .expect("no panic");
            match (expected_err, outcome) {
                ("RejectedPath", Err(AcceptError::RejectedPath))
                | ("RejectedOrigin", Err(AcceptError::RejectedOrigin)) => {}
                (_, Err(error)) => panic!("{case}: unexpected error {error}"),
                (_, Ok(_)) => panic!("{case}: unexpectedly accepted"),
            }
            drop((control, send, client));
        }
    });
}

#[test]
fn hostile_page_silent_peer_times_out_cleanly() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("paused tokio runtime")
        .block_on(async {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut config = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            config.handshake_timeout = Duration::from_millis(200);
            let server = QuicServer::bind(loopback(), config).expect("bind server");
            let addr = server.local_addr().expect("local addr");
            let accepted = tokio::spawn(async move { server.accept().await.expect("incoming") });

            let client = h3_client(leaf, WEBTRANSPORT_ALPN);
            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            // Peer opens nothing and sends nothing; paused tokio clock auto-advances past handshake_timeout.
            let outcome = tokio::time::timeout(hang_guard(), accepted)
                .await
                .expect("timeout did not hang")
                .expect("no panic");
            assert!(matches!(outcome, Err(AcceptError::WebHandshakeFailed)));
            drop((conn, client));
        });
}

#[test]
fn hostile_page_oversized_close_stream_is_bounded() {
    run_async(async {
        let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
            .expect("cert");
        let leaf = cert.chain()[0].clone();
        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
            .expect("bind server");
        let addr = server.local_addr().expect("local addr");
        let server_task = tokio::spawn(async move {
            let AcceptedPeer::Web { mut peer, .. } = server
                .accept()
                .await
                .expect("incoming")
                .expect("web accepted")
            else {
                panic!("expected web peer");
            };
            peer.closed().await
        });

        let client = h3_client(leaf, WEBTRANSPORT_ALPN);
        let conn = client
            .connect(addr, "localhost")
            .expect("connect")
            .await
            .expect("connected");
        let mut control = conn.open_uni().await.expect("open uni");
        control
            .write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
            .await
            .expect("settings");
        let (mut send, mut recv) = conn.open_bi().await.expect("open bi");
        send.write_all(&framed_connect_request(
            TEST_PATH,
            Some("http://127.0.0.1:8080"),
        ))
        .await
        .expect("request");
        let mut ok_head = [0u8; 5];
        recv.read_exact(&mut ok_head).await.expect("200 response");
        assert_eq!(ok_head, [0x01, 0x03, 0x00, 0x00, 0xd9]);

        // Flood CONNECT stream with an unknown DATA payload exceeding MAX_CLOSE_BYTES.
        let mut junk = Vec::new();
        write_quic_varint(&mut junk, FRAME_DATA);
        write_quic_varint(&mut junk, (MAX_CLOSE_BYTES + 256) as u64);
        junk.resize(junk.len() + MAX_CLOSE_BYTES + 256, 0xaa);
        send.write_all(&junk).await.expect("write flood");

        let closed = tokio::time::timeout(hang_guard(), server_task)
            .await
            .expect("server close check")
            .expect("no panic");
        assert_eq!(closed, PeerClose::OversizedClose);
        drop((control, send, recv, conn, client));
    });
}

#[test]
fn hostile_peer_unknown_alpn_is_rejected() {
    run_async(async {
        let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
            .expect("cert");
        let leaf = cert.chain()[0].clone();
        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
            .expect("bind server");
        let addr = server.local_addr().expect("local addr");
        let server_task = tokio::spawn(async move { server.accept().await.expect("incoming") });

        let client = h3_client(leaf, b"unknown/99");
        let result = tokio::time::timeout(
            hang_guard(),
            client.connect(addr, "localhost").expect("connect"),
        )
        .await
        .expect("connect did not hang");
        assert!(result.is_err(), "unknown ALPN must fail TLS handshake");

        let outcome = tokio::time::timeout(hang_guard(), server_task)
            .await
            .expect("server did not hang")
            .expect("no panic");
        assert!(matches!(outcome, Err(AcceptError::Handshake(_))));
    });
}

#[test]
fn one_port_server_serves_native_pinned_wrong_hash_and_webtransport() {
    run_async(async {
        let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
            .expect("cert");
        let sha256 = cert.sha256();
        let leaf = cert.chain()[0].clone();
        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
            .expect("bind server");
        let addr = server.local_addr().expect("local addr");

        // 1. Native client with WRONG pinned SHA-256 must fail with certificate mismatch.
        let bad_client = QuicClient::bind(loopback(), ClientConfig::pinned(TEST_ALPN, [0u8; 32]))
            .expect("bind bad client");
        let server_for_bad = server.clone();
        let bad_accept = tokio::spawn(async move { server_for_bad.accept().await });
        let bad_err = tokio::time::timeout(hang_guard(), bad_client.connect(addr, "localhost"))
            .await
            .expect("bad client did not hang")
            .err()
            .expect("wrong hash must be refused");
        assert!(
            bad_err.to_string().contains("certificate hash mismatch"),
            "native client should distinguish cert mismatch: {bad_err}"
        );
        let _bad = tokio::time::timeout(hang_guard(), bad_accept)
            .await
            .expect("bad accept finished");

        // 2. Native client with RIGHT pinned SHA-256: control echo, datagrams, uni-streams, close.
        let server_for_native = server.clone();
        let native_server_task = tokio::spawn(async move {
            let AcceptedPeer::Native(peer) = server_for_native
                .accept()
                .await
                .expect("incoming")
                .expect("native peer")
            else {
                panic!("expected native peer");
            };
            assert!(!peer.is_web());
            assert_eq!(peer.session_id(), None);
            assert!(peer.max_datagram_size() >= MAX_DATAGRAM_PAYLOAD);

            let (mut send, mut recv) = peer.accept_bi().await.expect("control stream");
            let msg = recv.read_to_end(1024).await.expect("read preamble");
            send.write_all(&msg).await.expect("echo preamble");
            send.finish().expect("finish echo");

            for seq in 0..32u32 {
                let mut frame = vec![0x5a; MAX_DATAGRAM_PAYLOAD];
                frame[..4].copy_from_slice(&seq.to_be_bytes());
                peer.send_datagram(&frame).expect("send datagram");
            }
            for idx in 0..4u8 {
                let mut uni = peer.open_uni().await.expect("open uni");
                let mut body = vec![idx; 50_000];
                body[0] = 1;
                uni.write_all(&body).await.expect("write uni");
                uni.finish().expect("finish uni");
            }
            // Wait for client's ack uni-stream before closing so all streams/datagrams settle.
            let mut ack = peer.accept_uni().await.expect("ack stream");
            let _ = ack.read_to_end(16).await.expect("read ack");
            peer.close(7, b"the match is over").await;
        });

        let good_client = QuicClient::bind(loopback(), ClientConfig::pinned(TEST_ALPN, sha256))
            .expect("bind good client");
        let mut native_peer =
            tokio::time::timeout(hang_guard(), good_client.connect(addr, "localhost"))
                .await
                .expect("connect did not hang")
                .expect("native connected");
        let (mut send, mut recv) = native_peer.open_bi().await.expect("open control");
        send.write_all(b"DOTAOSS preamble").await.expect("write");
        send.finish().expect("finish");
        let echo = recv.read_to_end(1024).await.expect("read echo");
        assert_eq!(echo, b"DOTAOSS preamble");

        let mut uni_ok = 0usize;
        for _ in 0..4 {
            let mut stream = tokio::time::timeout(hang_guard(), native_peer.accept_uni())
                .await
                .expect("accept uni")
                .expect("uni stream");
            let data = stream.read_to_end(1 << 20).await.expect("read uni");
            assert_eq!(data.len(), 50_000);
            assert_eq!(data[0], 1);
            uni_ok += 1;
        }
        assert_eq!(uni_ok, 4);

        let first_dg = tokio::time::timeout(hang_guard(), native_peer.read_datagram())
            .await
            .expect("read datagram")
            .expect("datagram");
        assert_eq!(first_dg.len(), MAX_DATAGRAM_PAYLOAD);

        let mut ack = native_peer.open_uni().await.expect("open ack");
        ack.write_all(b"ok").await.expect("write ack");
        ack.finish().expect("finish ack");

        let closed = tokio::time::timeout(hang_guard(), native_peer.closed())
            .await
            .expect("closed did not hang");
        assert_eq!(
            closed,
            PeerClose::Application {
                code: 7,
                reason: b"the match is over".to_vec(),
            }
        );
        tokio::time::timeout(hang_guard(), native_server_task)
            .await
            .expect("native server done")
            .expect("no panic");

        // 3. WebTransport H3 session on the EXACT SAME UDP port: session ID framing on bi/uni/datagram + close capsule.
        let server_for_web = server.clone();
        let web_server_task = tokio::spawn(async move {
            let AcceptedPeer::Web {
                mut peer, request, ..
            } = server_for_web
                .accept()
                .await
                .expect("incoming")
                .expect("web accepted")
            else {
                panic!("expected web peer");
            };
            assert!(peer.is_web());
            assert_eq!(request.path, b"/dotaoss");
            let session_id = peer.session_id().expect("session id");
            assert!(peer.max_datagram_size() >= MAX_DATAGRAM_PAYLOAD);

            let (mut send, mut recv) = peer.accept_bi().await.expect("web bidi");
            let mut buf = [0u8; 4];
            recv.read_exact(&mut buf).await.expect("read bidi");
            send.write_all(&buf).await.expect("echo bidi");
            send.finish().expect("finish bidi");

            peer.send_datagram(b"dg-payload").expect("send web dg");

            let mut uni = peer.open_uni().await.expect("open web uni");
            uni.write_all(b"\x01snapshot").await.expect("write web uni");
            uni.finish().expect("finish web uni");

            let closed = peer.closed().await;
            (session_id, closed)
        });

        let wt_client = h3_client(leaf, WEBTRANSPORT_ALPN);
        let wt_conn = wt_client
            .connect(addr, "localhost")
            .expect("wt connect")
            .await
            .expect("wt connected");
        let mut ctrl = wt_conn.open_uni().await.expect("ctrl");
        ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
            .await
            .expect("settings");
        let (mut req_send, mut req_recv) = wt_conn.open_bi().await.expect("connect stream");
        let expected_session_id = req_send.id().index() * 4;
        req_send
            .write_all(&framed_connect_request(
                TEST_PATH,
                Some("http://localhost:3000"),
            ))
            .await
            .expect("connect req");
        let mut status = [0u8; 5];
        req_recv.read_exact(&mut status).await.expect("200 ok");
        assert_eq!(status, [0x01, 0x03, 0x00, 0x00, 0xd9]);

        // Open WebTransport bidi stream (prefix: 0x41, session_id).
        let (mut bi_send, mut bi_recv) = wt_conn.open_bi().await.expect("wt bi");
        let mut bi_head = Vec::new();
        write_quic_varint(&mut bi_head, STREAM_WEBTRANSPORT_BI);
        write_quic_varint(&mut bi_head, expected_session_id);
        bi_head.extend_from_slice(b"ping");
        bi_send.write_all(&bi_head).await.expect("write wt bi");
        let mut echoed = [0u8; 4];
        bi_recv.read_exact(&mut echoed).await.expect("read wt echo");
        assert_eq!(&echoed, b"ping");

        // Read WebTransport datagram (prefix: quarter stream ID = session_id / 4).
        let raw_dg = tokio::time::timeout(hang_guard(), wt_conn.read_datagram())
            .await
            .expect("wt dg")
            .expect("dg");
        let mut dg_slice: &[u8] = &raw_dg;
        assert_eq!(
            h3::read_quic_varint(&mut dg_slice),
            Some(expected_session_id / 4)
        );
        assert_eq!(dg_slice, b"dg-payload");

        // Accept server uni-stream (skip server's control stream 0x00, find 0x54 + session_id).
        let mut got_wt_uni = false;
        for _ in 0..2 {
            let mut uni = tokio::time::timeout(hang_guard(), wt_conn.accept_uni())
                .await
                .expect("uni")
                .expect("uni stream");
            let mut first = [0u8; 1];
            uni.read_exact(&mut first).await.expect("stream kind");
            if first[0] == 0x00 {
                continue;
            }
            let mut rest = vec![first[0]];
            rest.extend_from_slice(&uni.read_to_end(1024).await.expect("read wt uni"));
            let mut slice: &[u8] = &rest;
            assert_eq!(
                h3::read_quic_varint(&mut slice),
                Some(STREAM_WEBTRANSPORT_UNI)
            );
            assert_eq!(h3::read_quic_varint(&mut slice), Some(expected_session_id));
            assert_eq!(slice, b"\x01snapshot");
            got_wt_uni = true;
            break;
        }
        assert!(got_wt_uni, "expected WebTransport uni-stream from server");

        // Send CLOSE_WEBTRANSPORT_SESSION capsule from client.
        let close_frame = encode_close_capsule(4, b"reload");
        assert_eq!(
            h3::parse_close_capsule(&close_frame),
            Some((4, b"reload".to_vec()))
        );
        let _ = CAPSULE_CLOSE_WEBTRANSPORT_SESSION;
        req_send
            .write_all(&close_frame)
            .await
            .expect("write close capsule");
        req_send.finish().expect("finish connect");

        let (server_sid, server_close) = tokio::time::timeout(hang_guard(), web_server_task)
            .await
            .expect("web server finished")
            .expect("no panic");
        assert_eq!(server_sid, expected_session_id);
        assert_eq!(
            server_close,
            PeerClose::Application {
                code: 4,
                reason: b"reload".to_vec(),
            }
        );
        drop((ctrl, bi_send, bi_recv, req_recv, wt_conn, wt_client));
    });
}

#[test]
fn server_certificate_self_signed_and_pem_loading() {
    run_async(async {
        let fixed_now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("ts");
        let cert = ServerCertificate::self_signed_at(
            &["localhost", "127.0.0.1"],
            fixed_now,
            SELF_SIGNED_DAYS,
        )
        .expect("self signed");
        assert!(cert.is_self_signed());
        let expected_not_after = 1_800_000_000 + i64::from(SELF_SIGNED_DAYS) * 86_400;
        assert_eq!(cert.not_after_unix(), Some(expected_not_after));
        let line = cert.cert_line().expect("cert line");
        assert_eq!(
            line,
            format!(
                "CERT sha256={} not_after={expected_not_after}",
                cert.sha256_hex()
            )
        );

        // Encode leaf DER + PKCS#8 key as PEM files and reload via `ServerCertificate::from_pem_files`.
        let cert_pem = der_to_pem("CERTIFICATE", cert.chain()[0].as_ref());
        let key_pem = der_to_pem("PRIVATE KEY", cert.clone_key().secret_der());

        let dir = std::env::temp_dir().join(format!(
            "dotaoss-delta-stream-pem-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let cert_path = dir.join("cert.pem");
        let key_path = dir.join("key.pem");
        std::fs::write(&cert_path, cert_pem).expect("write cert pem");
        std::fs::write(&key_path, key_pem).expect("write key pem");

        let loaded = ServerCertificate::from_pem_files(&cert_path, &key_path).expect("load pem");
        let _removed = std::fs::remove_dir_all(&dir);

        assert!(!loaded.is_self_signed());
        assert_eq!(loaded.cert_line(), None);
        assert_eq!(loaded.sha256(), cert.sha256());

        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, loaded))
            .expect("bind pem server");
        let addr = server.local_addr().expect("addr");
        let accept = tokio::spawn(async move { server.accept().await.expect("incoming") });

        let client = QuicClient::bind(loopback(), ClientConfig::pinned(TEST_ALPN, cert.sha256()))
            .expect("client");
        let peer = tokio::time::timeout(hang_guard(), client.connect(addr, "localhost"))
            .await
            .expect("connect")
            .expect("connected to PEM server");
        peer.close(0, b"ok").await;
        assert!(matches!(
            tokio::time::timeout(hang_guard(), accept)
                .await
                .expect("accept")
                .expect("join"),
            Ok(AcceptedPeer::Native(_))
        ));
    });
}

fn der_to_pem(label: &str, der: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for chunk in der.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        b64.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        b64.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        b64.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        b64.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    let mut pem = format!("-----BEGIN {label}-----\n");
    for line in b64.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line).expect("ascii"));
        pem.push('\n');
    }
    pem.push_str(&format!("-----END {label}-----\n"));
    pem
}

fn run_paused<F: std::future::Future<Output = ()>>(future: F) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("paused tokio runtime")
        .block_on(future);
}

#[test]
fn hostile_page_tiny_receive_window_cannot_stall_accept_or_close() {
    run_paused(async {
        // 1. 21-byte window (just enough for server SETTINGS, blocks 200 OK welcome write).
        {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut cfg = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            cfg.handshake_timeout = Duration::from_millis(300);
            let server = QuicServer::bind(loopback(), cfg).expect("bind server");
            let addr = server.local_addr().expect("addr");

            let client = h3_client_with_window(leaf, WEBTRANSPORT_ALPN, Some(21));
            let accept_task = tokio::spawn(async move { server.accept().await });

            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            let mut ctrl = conn.open_uni().await.expect("open uni");
            ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let (mut send, _recv) = conn.open_bi().await.expect("open bi");
            send.write_all(&framed_connect_request(
                TEST_PATH,
                Some("http://127.0.0.1:8080"),
            ))
            .await
            .expect("request");

            let outcome = tokio::time::timeout(Duration::from_secs(5), accept_task)
                .await
                .expect("welcome with 21-byte window must not hang accept()")
                .expect("no panic")
                .expect("incoming");
            assert!(
                matches!(outcome, Err(AcceptError::WelcomeFailed)),
                "expected WelcomeFailed, got {:?}",
                outcome.err()
            );
            drop((ctrl, send, conn, client));
        }

        // 2. 21-byte window with wrong path (blocks 403 refuse write).
        {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut cfg = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            cfg.handshake_timeout = Duration::from_millis(300);
            let server = QuicServer::bind(loopback(), cfg).expect("bind server");
            let addr = server.local_addr().expect("addr");

            let client = h3_client_with_window(leaf, WEBTRANSPORT_ALPN, Some(21));
            let accept_task = tokio::spawn(async move { server.accept().await });

            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            let mut ctrl = conn.open_uni().await.expect("open uni");
            ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let (mut send, _recv) = conn.open_bi().await.expect("open bi");
            send.write_all(&framed_connect_request(
                "/elsewhere",
                Some("http://127.0.0.1:8080"),
            ))
            .await
            .expect("request");

            let outcome = tokio::time::timeout(Duration::from_secs(5), accept_task)
                .await
                .expect("refuse with 21-byte window must not hang accept()")
                .expect("no panic")
                .expect("incoming");
            assert!(
                matches!(outcome, Err(AcceptError::RejectedPath)),
                "expected RejectedPath, got {:?}",
                outcome.err()
            );
            drop((ctrl, send, conn, client));
        }

        // 3. 26-byte window (21 settings + 5 bytes 200 OK; blocks close capsule write).
        {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut cfg = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            cfg.handshake_timeout = Duration::from_millis(300);
            let server = QuicServer::bind(loopback(), cfg).expect("bind server");
            let addr = server.local_addr().expect("addr");

            let client = h3_client_with_window(leaf, WEBTRANSPORT_ALPN, Some(26));
            let server_task = tokio::spawn(async move {
                let peer = server
                    .accept()
                    .await
                    .expect("incoming")
                    .expect("accepted with 26-byte window")
                    .into_peer();
                peer.close(7, b"bye").await;
            });

            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            let mut ctrl = conn.open_uni().await.expect("open uni");
            ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let (mut send, _recv) = conn.open_bi().await.expect("open bi");
            send.write_all(&framed_connect_request(
                TEST_PATH,
                Some("http://127.0.0.1:8080"),
            ))
            .await
            .expect("request");

            tokio::time::timeout(Duration::from_secs(5), server_task)
                .await
                .expect("close() with 26-byte window must not hang")
                .expect("no panic");
            // Server must have closed the underlying QUIC connection when CLOSE_GRACE expired.
            let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed())
                .await
                .expect("client must observe QUIC connection close");
            drop((ctrl, send, conn, client));
        }

        // 4. 21-byte window with malformed request (missing :protocol) must not stall on 403 write.
        {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut cfg = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            cfg.handshake_timeout = Duration::from_millis(300);
            let server = QuicServer::bind(loopback(), cfg).expect("bind server");
            let addr = server.local_addr().expect("addr");

            let client = h3_client_with_window(leaf, WEBTRANSPORT_ALPN, Some(21));
            let accept_task = tokio::spawn(async move { server.accept().await });

            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            let mut ctrl = conn.open_uni().await.expect("open uni");
            ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let (mut send, _recv) = conn.open_bi().await.expect("open bi");
            let mut missing_proto = vec![0, 0, 0xc0 | 15, 0xc0 | 23, 0x50, 1, b'h', 0xc0 | 1];
            let mut frame = Vec::new();
            write_quic_varint(&mut frame, FRAME_HEADERS);
            write_quic_varint(&mut frame, missing_proto.len() as u64);
            frame.append(&mut missing_proto);
            send.write_all(&frame).await.expect("request");

            let outcome = tokio::time::timeout(Duration::from_secs(5), accept_task)
                .await
                .expect("malformed request with 21-byte window must not hang accept()")
                .expect("no panic")
                .expect("incoming");
            assert!(
                matches!(outcome, Err(AcceptError::WebHandshakeFailed)),
                "expected WebHandshakeFailed, got {:?}",
                outcome.err()
            );
            drop((ctrl, send, conn, client));
        }

        // 5. Stalled QUIC handshake (only initial packet arrives): bounded by handshake_timeout.
        {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let mut cfg = ServerConfig::new(TEST_ALPN, TEST_PATH, cert);
            cfg.handshake_timeout = Duration::from_millis(200);
            let server = QuicServer::bind(loopback(), cfg).expect("bind server");
            let server_addr = server.local_addr().expect("addr");

            // One-packet UDP relay: forwards only the first client Initial packet, drops the rest.
            let relay = tokio::net::UdpSocket::bind(loopback())
                .await
                .expect("bind relay");
            let relay_addr = relay.local_addr().expect("relay addr");
            let relay_task = tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                if let Ok((n, _from)) = relay.recv_from(&mut buf).await {
                    let _sent = relay.send_to(&buf[..n], server_addr).await;
                }
                // Hold socket open without forwarding any reply/handshake packets.
                tokio::time::sleep(Duration::from_secs(60)).await;
            });

            let client = h3_client(leaf, WEBTRANSPORT_ALPN);
            let _dialing = client
                .connect(relay_addr, "localhost")
                .expect("start connect");

            let incoming = tokio::time::timeout(Duration::from_secs(2), server.accept_incoming())
                .await
                .expect("incoming arrived")
                .expect("some incoming");
            let outcome =
                tokio::time::timeout(Duration::from_secs(2), server.complete_handshake(incoming))
                    .await
                    .expect("complete_handshake must enforce handshake_timeout on incoming.await");
            assert!(
                matches!(
                    outcome,
                    Err(AcceptError::Handshake(quinn::ConnectionError::TimedOut))
                ),
                "expected Handshake(TimedOut), got {:?}",
                outcome.err()
            );
            relay_task.abort();
            drop(client);
        }
    });
}

#[test]
fn hostile_page_malformed_request_receives_403() {
    run_async(async {
        let mut missing_proto = vec![0, 0, 0xc0 | 15, 0xc0 | 23, 0x50, 1, b'h', 0xc0 | 1];
        let mut frame_missing = Vec::new();
        write_quic_varint(&mut frame_missing, FRAME_HEADERS);
        write_quic_varint(&mut frame_missing, missing_proto.len() as u64);
        frame_missing.append(&mut missing_proto);

        let mut dup_path = vec![
            0,
            0,
            0xc0 | 15,
            0xc0 | 23,
            0x50,
            1,
            b'h',
            0xc0 | 1,
            0xc0 | 1,
        ];
        dup_path.extend_from_slice(&literal(":protocol", "webtransport"));
        let mut frame_dup_path = Vec::new();
        write_quic_varint(&mut frame_dup_path, FRAME_HEADERS);
        write_quic_varint(&mut frame_dup_path, dup_path.len() as u64);
        frame_dup_path.append(&mut dup_path);

        let mut dup_ua = vec![0, 0, 0xc0 | 15, 0xc0 | 23, 0x50, 1, b'h', 0xc0 | 1];
        dup_ua.extend_from_slice(&literal(":protocol", "webtransport"));
        dup_ua.extend_from_slice(&literal("origin", "http://127.0.0.1:8080"));
        dup_ua.extend_from_slice(&literal("user-agent", "Firefox/120"));
        dup_ua.extend_from_slice(&literal("user-agent", "Chrome/120"));
        let mut frame_dup_ua = Vec::new();
        write_quic_varint(&mut frame_dup_ua, FRAME_HEADERS);
        write_quic_varint(&mut frame_dup_ua, dup_ua.len() as u64);
        frame_dup_ua.append(&mut dup_ua);

        for (case, frame) in [
            ("missing :protocol", frame_missing),
            ("duplicate :path", frame_dup_path),
            ("duplicate user-agent", frame_dup_ua),
        ] {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let server =
                QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
                    .expect("bind server");
            let addr = server.local_addr().expect("addr");
            let accepted = tokio::spawn(async move { server.accept().await.expect("incoming") });

            let client = h3_client(leaf, WEBTRANSPORT_ALPN);
            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            let mut ctrl = conn.open_uni().await.expect("open uni");
            ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let (mut send, mut recv) = conn.open_bi().await.expect("open bi");
            send.write_all(&frame).await.expect("request");

            let response = tokio::time::timeout(hang_guard(), recv.read_to_end(64))
                .await
                .expect("403 response did not hang")
                .expect("read response");
            assert_eq!(
                response,
                vec![0x01, 0x04, 0x00, 0x00, 0xff, 0x05],
                "{case}: expected HTTP/3 :status 403"
            );
            conn.close(0u32.into(), b"done");

            let outcome = tokio::time::timeout(hang_guard(), accepted)
                .await
                .expect("server join")
                .expect("no panic");
            assert!(
                matches!(outcome, Err(AcceptError::WebHandshakeFailed)),
                "{case}: expected WebHandshakeFailed"
            );
            drop((ctrl, send, client));
        }
    });
}

#[test]
fn unauthorized_peer_does_not_consume_first_browser_settings_log() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountSettingsLogs {
        count: Arc<AtomicUsize>,
    }

    impl tracing::Subscriber for CountSettingsLogs {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            struct Check(bool);
            impl tracing::field::Visit for Check {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "message"
                        && format!("{value:?}")
                            .contains("first WebTransport draft settings negotiated")
                    {
                        self.0 = true;
                    }
                }
            }
            let mut check = Check(false);
            event.record(&mut check);
            if check.0 {
                self.count.fetch_add(1, Ordering::SeqCst);
            }
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    run_async(async {
        let count = Arc::new(AtomicUsize::new(0));
        let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
            .expect("cert");
        let leaf = cert.chain()[0].clone();
        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
            .expect("bind server");
        let addr = server.local_addr().expect("addr");
        let client = h3_client(leaf, WEBTRANSPORT_ALPN);

        let drive = |path: &'static str, origin: &'static str, expect_ok: bool| {
            let server = server.clone();
            let client = client.clone();
            let subscriber = CountSettingsLogs {
                count: Arc::clone(&count),
            };
            async move {
                let client_task = tokio::spawn(async move {
                    let conn = client
                        .connect(addr, "localhost")
                        .expect("connect")
                        .await
                        .expect("connected");
                    let mut ctrl = conn.open_uni().await.expect("open uni");
                    ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                        .await
                        .expect("settings");
                    let (mut send, mut recv) = conn.open_bi().await.expect("open bi");
                    send.write_all(&framed_connect_request_with_ua(
                        path,
                        Some(origin),
                        Some("Mozilla/5.0 Chrome/120.0.0.0"),
                    ))
                    .await
                    .expect("request");
                    if expect_ok {
                        let mut head = [0u8; 5];
                        recv.read_exact(&mut head).await.expect("200 ok");
                    } else {
                        let _resp = recv.read_to_end(64).await;
                    }
                    conn.close(0u32.into(), b"done");
                    drop((ctrl, send));
                });

                let incoming = server.accept_incoming().await.expect("incoming");
                let dispatch = tracing::Dispatch::new(subscriber);
                let _guard = tracing::dispatcher::set_default(&dispatch);
                let outcome = server.complete_handshake(incoming).await;
                client_task.await.expect("client task");
                outcome
            }
        };

        // 1. Wrong path with forged Chrome UA must NOT consume the log slot.
        let r1 = tokio::time::timeout(
            hang_guard(),
            drive("/elsewhere", "http://127.0.0.1:8080", false),
        )
        .await
        .expect("r1");
        assert!(matches!(r1, Err(AcceptError::RejectedPath)));
        assert_eq!(count.load(Ordering::SeqCst), 0);

        // 2. Foreign origin with forged Chrome UA must NOT consume the log slot.
        let r2 = tokio::time::timeout(
            hang_guard(),
            drive(TEST_PATH, "https://evil.example", false),
        )
        .await
        .expect("r2");
        assert!(matches!(r2, Err(AcceptError::RejectedOrigin)));
        assert_eq!(count.load(Ordering::SeqCst), 0);

        // 3. First authorized Chrome peer DOES consume the log slot.
        let r3 = tokio::time::timeout(
            hang_guard(),
            drive(TEST_PATH, "http://127.0.0.1:8080", true),
        )
        .await
        .expect("r3");
        assert!(matches!(r3, Ok(AcceptedPeer::Web { .. })));
        assert_eq!(count.load(Ordering::SeqCst), 1);

        // 4. Second authorized Chrome peer does not log again.
        let r4 = tokio::time::timeout(
            hang_guard(),
            drive(TEST_PATH, "http://127.0.0.1:8080", true),
        )
        .await
        .expect("r4");
        assert!(matches!(r4, Ok(AcceptedPeer::Web { .. })));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn hostile_page_unread_streams_are_capped_by_server_receive_windows() {
    run_paused(async {
        let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
            .expect("cert");
        let leaf = cert.chain()[0].clone();
        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
            .expect("bind server");
        let addr = server.local_addr().expect("addr");

        // Server accepts the peer and holds it open without reading any extra streams.
        let server_task = tokio::spawn(async move {
            let mut peer = server
                .accept()
                .await
                .expect("incoming")
                .expect("accepted")
                .into_peer();
            peer.closed().await
        });

        let client = h3_client(leaf, WEBTRANSPORT_ALPN);
        let conn = client
            .connect(addr, "localhost")
            .expect("connect")
            .await
            .expect("connected");
        let mut ctrl = conn.open_uni().await.expect("ctrl");
        ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
            .await
            .expect("settings");
        let (mut req_send, mut req_recv) = conn.open_bi().await.expect("req");
        req_send
            .write_all(&framed_connect_request(
                TEST_PATH,
                Some("http://127.0.0.1:8080"),
            ))
            .await
            .expect("request");
        let mut ok_head = [0u8; 5];
        req_recv.read_exact(&mut ok_head).await.expect("200 ok");
        assert_eq!(ok_head, [0x01, 0x03, 0x00, 0x00, 0xd9]);

        let junk = vec![0x7au8; 64 * 1024];
        let mut streams = Vec::new();
        for _ in 0..15 {
            streams.push(conn.open_uni().await.expect("open uni"));
        }
        for _ in 0..3 {
            streams.push(conn.open_bi().await.expect("open bi").0);
        }

        let mut total_sent = 0usize;
        let mut max_single_stream = 0usize;
        for stream in &mut streams {
            let mut stream_sent = 0usize;
            while let Ok(Ok(written)) =
                tokio::time::timeout(Duration::from_millis(200), stream.write(&junk)).await
            {
                stream_sent += written;
                total_sent += written;
            }
            max_single_stream = max_single_stream.max(stream_sent);
        }

        assert!(
            total_sent > 0,
            "peer should be able to write up to the receive window before blocking"
        );
        assert!(
            max_single_stream <= 64 * 1024,
            "single unread stream accepted {max_single_stream} bytes (> 64 KiB cap)"
        );
        assert!(
            total_sent <= 256 * 1024 + 4_096,
            "all unread streams accepted {total_sent} bytes (> 256 KiB connection cap)"
        );

        conn.close(0u32.into(), b"done");
        let _closed = tokio::time::timeout(Duration::from_secs(5), server_task)
            .await
            .expect("server done")
            .expect("no panic");
        drop((ctrl, req_send, req_recv, streams, conn, client));
    });

    // Verify separate server vs client defaults and that a default native client receives a 4 MiB stream.
    let server_limits = TransportLimits::server_default();
    let client_limits = TransportLimits::client_default();
    assert_eq!(
        server_limits.stream_receive_window,
        DEFAULT_SERVER_STREAM_RECEIVE_WINDOW
    );
    assert_eq!(server_limits.receive_window, DEFAULT_SERVER_RECEIVE_WINDOW);
    assert_eq!(
        client_limits.stream_receive_window,
        DEFAULT_CLIENT_STREAM_RECEIVE_WINDOW
    );
    assert_eq!(client_limits.receive_window, DEFAULT_CLIENT_RECEIVE_WINDOW);
    assert!(client_limits.stream_receive_window >= 4 * 1024 * 1024);

    run_async(async {
        let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
            .expect("cert");
        let sha256 = cert.sha256();
        let server = QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
            .expect("bind server");
        let addr = server.local_addr().expect("addr");

        let server_task = tokio::spawn(async move {
            let AcceptedPeer::Native(peer) = server
                .accept()
                .await
                .expect("incoming")
                .expect("native accepted")
            else {
                panic!("expected native peer");
            };
            let mut uni = peer.open_uni().await.expect("open uni");
            let snapshot = vec![0x42u8; 4 * 1024 * 1024];
            uni.write_all(&snapshot).await.expect("write 4 MiB");
            uni.finish().expect("finish");
            let mut ack = peer.accept_uni().await.expect("ack");
            let _ack = ack.read_to_end(16).await.expect("read ack");
            peer.close(0, b"ok").await;
        });

        let client = QuicClient::bind(loopback(), ClientConfig::pinned(TEST_ALPN, sha256))
            .expect("bind client");
        let peer = tokio::time::timeout(hang_guard(), client.connect(addr, "localhost"))
            .await
            .expect("connect")
            .expect("connected");
        let mut uni = tokio::time::timeout(hang_guard(), peer.accept_uni())
            .await
            .expect("accept uni")
            .expect("some uni");
        let data = tokio::time::timeout(hang_guard(), uni.read_to_end(5 * 1024 * 1024))
            .await
            .expect("read 4 MiB")
            .expect("4 MiB payload");
        assert_eq!(data.len(), 4 * 1024 * 1024);
        let mut ack = peer.open_uni().await.expect("open ack");
        ack.write_all(b"ok").await.expect("write ack");
        ack.finish().expect("finish ack");
        tokio::time::timeout(hang_guard(), server_task)
            .await
            .expect("server done")
            .expect("no panic");
    });
}

#[test]
fn web_peer_accept_uni_skips_qpack_and_stray_streams_without_hanging() {
    run_paused(async {
        for round in 0..40u32 {
            let cert =
                ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)
                    .expect("cert");
            let leaf = cert.chain()[0].clone();
            let server =
                QuicServer::bind(loopback(), ServerConfig::new(TEST_ALPN, TEST_PATH, cert))
                    .expect("bind server");
            let addr = server.local_addr().expect("addr");

            let server_task = tokio::spawn(async move {
                let peer = server
                    .accept()
                    .await
                    .expect("incoming")
                    .expect("accepted")
                    .into_peer();
                let mut stream = tokio::time::timeout(Duration::from_secs(2), peer.accept_uni())
                    .await
                    .expect("accept_uni must not hang on silent QPACK streams")
                    .expect("accept_uni must not return None on stray streams");
                let payload = stream.read_to_end(64).await.expect("read payload");
                assert_eq!(payload, b"hello");
                // After receiving the WebTransport stream, wait for connection close and ensure
                // accept_uni returns None once the connection truly closes.
                let end = tokio::time::timeout(Duration::from_secs(5), peer.accept_uni())
                    .await
                    .expect("accept_uni must finish when peer closes");
                assert!(end.is_none());
            });

            let client = h3_client(leaf, WEBTRANSPORT_ALPN);
            let conn = client
                .connect(addr, "localhost")
                .expect("connect")
                .await
                .expect("connected");
            // Open control + two silent QPACK streams, matching browser startup behavior.
            let mut ctrl = conn.open_uni().await.expect("ctrl");
            ctrl.write_all(CLIENT_SETTINGS_WITH_DATAGRAMS)
                .await
                .expect("settings");
            let mut qpack_enc = conn.open_uni().await.expect("qpack enc");
            qpack_enc.write_all(&[0x02]).await.expect("write 0x02");
            let mut qpack_dec = conn.open_uni().await.expect("qpack dec");
            qpack_dec.write_all(&[0x03]).await.expect("write 0x03");

            let (mut req_send, mut req_recv) = conn.open_bi().await.expect("req");
            let session_id = req_send.id().index() * 4;
            req_send
                .write_all(&framed_connect_request(
                    TEST_PATH,
                    Some("http://127.0.0.1:8080"),
                ))
                .await
                .expect("request");
            let mut ok_head = [0u8; 5];
            req_recv.read_exact(&mut ok_head).await.expect("200 ok");
            assert_eq!(ok_head, [0x01, 0x03, 0x00, 0x00, 0xd9]);

            // On even rounds, also send a GREASE uni stream and a wrong-session WT uni stream.
            let mut extra = Vec::new();
            if round.is_multiple_of(2) {
                let mut grease = conn.open_uni().await.expect("grease");
                let mut g = Vec::new();
                write_quic_varint(&mut g, 0x21);
                g.extend_from_slice(b"ignore");
                grease.write_all(&g).await.expect("write grease");
                grease.finish().expect("finish grease");
                extra.push(grease);

                let mut wrong_sid = conn.open_uni().await.expect("wrong sid");
                let mut ws = Vec::new();
                write_quic_varint(&mut ws, STREAM_WEBTRANSPORT_UNI);
                write_quic_varint(&mut ws, session_id + 4);
                ws.extend_from_slice(b"wrong");
                wrong_sid.write_all(&ws).await.expect("write wrong sid");
                wrong_sid.finish().expect("finish wrong sid");
                extra.push(wrong_sid);
            }

            let mut wt_uni = conn.open_uni().await.expect("wt uni");
            let mut body = Vec::new();
            write_quic_varint(&mut body, STREAM_WEBTRANSPORT_UNI);
            write_quic_varint(&mut body, session_id);
            body.extend_from_slice(b"hello");
            wt_uni.write_all(&body).await.expect("write wt uni");
            wt_uni.finish().expect("finish wt uni");

            // Critical QPACK streams must NOT receive STOP_SENDING from the server.
            assert!(
                tokio::time::timeout(Duration::from_millis(50), qpack_enc.stopped())
                    .await
                    .is_err(),
                "round {round}: server must not STOP_SENDING QPACK encoder stream"
            );
            assert!(
                tokio::time::timeout(Duration::from_millis(50), qpack_dec.stopped())
                    .await
                    .is_err(),
                "round {round}: server must not STOP_SENDING QPACK decoder stream"
            );

            conn.close(0u32.into(), b"done");
            tokio::time::timeout(Duration::from_secs(5), server_task)
                .await
                .expect("server task finished")
                .expect("no panic");
            drop((
                ctrl, qpack_enc, qpack_dec, req_send, req_recv, extra, wt_uni, conn, client,
            ));
        }
    });
}
