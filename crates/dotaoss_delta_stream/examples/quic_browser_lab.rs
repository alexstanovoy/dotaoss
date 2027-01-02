#![forbid(unsafe_code)]
//! Live native QUIC + real browser WebTransport verification server used by `tools/quic_browser.py`.
//!
//! Subcommands:
//!   - `core <wanted>`: single-port dual-ALPN server + native pinned client + 15-day cert server +
//!     2%-loss UDP relay + local/foreign origin HTML pages.
//!   - `faults <wanted> <limit_secs>`: dead/mute/cut/rebind/loss relays + pagehide/reload/freeze/
//!     hidden/throttle-brake verification pages + native dead/mute idle timeout checks.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use dotaoss_delta_stream::quic::{
    AcceptedPeer, ClientConfig, DEFAULT_HANDSHAKE_TIMEOUT, MAX_DATAGRAM_PAYLOAD, Peer, PeerClose,
    QuicClient, QuicServer, SELF_SIGNED_DAYS, ServerCertificate, ServerConfig, TransportLimits, h3,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc;
use tokio::time::Instant;

const NATIVE_ALPN: &[u8] = b"dotaoss/1";
const WEB_PATH: &str = "/dotaoss";
const DATAGRAMS: u32 = 300;
const STREAMS: u32 = 20;
const STREAM_BYTES: usize = 50_000;

const CORE_PAGE_HTML: &str = r#"<!doctype html><meta charset="utf-8"><title>quic core lab</title><script>
const bytes = hex => Uint8Array.from(hex.match(/../g).map(b => parseInt(b, 16)));
const pin = hex => ({ serverCertificateHashes: [{ algorithm: "sha-256", value: bytes(hex) }] });
const wait = ms => new Promise(r => setTimeout(r, ms));
const late = (p, ms, what) => Promise.race([p, wait(ms).then(() => { throw new Error("no answer: " + what) })]);
const base = "https://127.0.0.1:@UDP@";
async function opens(url, options) {
  let wt;
  try {
    wt = new WebTransport(url, options);
    wt.closed.catch(() => {});
    await late(wt.ready, 5000, "ready");
    wt.close();
    return "opened";
  } catch (e) {
    return "refused: " + (e.name || "") + " " + String(e.message || e).slice(0, 90);
  }
}
async function session(url, enlarge) {
  const out = {};
  const t0 = performance.now();
  const wt = new WebTransport(url, pin("@HASH@"));
  wt.closed.catch(() => {});
  const d = wt.datagrams;
  if (enlarge) {
    try {
      if ("incomingMaxBufferedDatagrams" in d) d.incomingMaxBufferedDatagrams = 256;
      else if ("incomingHighWaterMark" in d) d.incomingHighWaterMark = 256;
    } catch (e) {
      out.buffer_error = String(e);
    }
  }
  await late(wt.ready, 8000, "ready");
  out.ready_ms = Math.round(performance.now() - t0);
  out.names = ["incomingMaxBufferedDatagrams", "incomingHighWaterMark", "outgoingMaxBufferedDatagrams", "incomingMaxAge", "createWritable", "writable", "maxDatagramSize"].filter(n => n in d);
  out.set_buffer = d.incomingMaxBufferedDatagrams ?? d.incomingHighWaterMark;
  let seen = new Set(), sizes = new Set(), order = 0, last = -1, napped = 0;
  const datagrams = (async () => {
    const r = d.readable.getReader();
    for (;;) {
      const { value, done } = await r.read();
      if (done) break;
      const seq = new DataView(value.buffer, value.byteOffset).getUint32(0);
      seen.add(seq);
      sizes.add(value.byteLength);
      if (seq < last) order++;
      last = seq;
      if (seen.size === 50) {
        const t = performance.now();
        await wait(400);
        napped = Math.round(performance.now() - t);
      }
    }
  })().catch(e => { out.datagram_error = String(e).slice(0, 120); });
  let whole = 0, kinds = new Set();
  const streams = (async () => {
    const r = wt.incomingUnidirectionalStreams.getReader();
    for (;;) {
      const { value, done } = await r.read();
      if (done) break;
      let n = 0, first = null;
      const s = value.getReader();
      for (;;) {
        const c = await s.read();
        if (c.done) break;
        if (first === null) first = c.value[0];
        n += c.value.length;
      }
      kinds.add(first);
      if (n === 50000) whole++;
    }
  })().catch(e => { out.stream_error = String(e).slice(0, 120); });
  const bidi = await wt.createBidirectionalStream();
  const w = bidi.writable.getWriter();
  const r = bidi.readable.getReader();
  const t1 = performance.now();
  await w.write(new TextEncoder().encode("DOTAOSS preamble"));
  const back = await late(r.read(), 4000, "echo");
  out.echo = new TextDecoder().decode(back.value);
  out.echo_ms = Math.round(performance.now() - t1);
  await w.close();
  const end = await late(
    wt.closed.then(c => ({ code: c.closeCode, reason: c.reason }), e => "closed with an error: " + String(e).slice(0, 120)),
    15000,
    "close"
  );
  out.closed = end;
  await Promise.race([Promise.all([datagrams, streams]), wait(800)]);
  out.datagrams = seen.size;
  out.sizes = [...sizes];
  out.out_of_order = order;
  out.nap_ms = napped;
  out.streams = whole;
  out.kinds = [...kinds];
  return out;
}
async function main() {
  const out = { agent: navigator.userAgent, secure: isSecureContext, foreign: location.search.includes("foreign") };
  if (out.foreign) {
    out.session = await opens(base + "/dotaoss", pin("@HASH@"));
    return out;
  }
  out.wrong_hash = await opens(base + "/dotaoss", pin("00".repeat(32)));
  out.no_hash = await opens(base + "/dotaoss", {});
  out.wrong_path = await opens(base + "/elsewhere", pin("@HASH@"));
  out.fifteen_days = await opens("https://127.0.0.1:@OLD@/dotaoss", pin("@OLDHASH@"));
  out.plain = await session(base + "/dotaoss", true).catch(e => String(e));
  out.forgot_the_buffer = await session(base + "/dotaoss", false).catch(e => String(e));
  out.two_percent_loss = await session("https://127.0.0.1:@RELAY@/dotaoss", true).catch(e => String(e));
  return out;
}
main().catch(e => ({ error: String(e && e.stack || e) })).then(out => fetch("/report", { method: "POST", body: JSON.stringify(out) }));
</script>"#;

const FAULTS_PAGE_HTML: &str = r#"<!doctype html><meta charset="utf-8"><title>quic faults lab</title><script>
const bytes = hex => Uint8Array.from(hex.match(/../g).map(b => parseInt(b, 16)));
const pin = hex => ({ serverCertificateHashes: [{ algorithm: "sha-256", value: bytes(hex) }] });
const wait = ms => new Promise(r => setTimeout(r, ms));
const late = (p, ms) => Promise.race([p, wait(ms).then(() => { throw new Error("gave up waiting"); })]);
const part = location.search.slice(1);
const at = (port, what) => `https://127.0.0.1:${port}/dotaoss?${what}`;
const GOOD = () => one(at("@UDP@", part), pin("@HASH@"), 30000);
async function one(url, options, limit) {
  const t = performance.now();
  let wt, how;
  try {
    wt = new WebTransport(url, options);
    wt.closed.catch(() => {});
    await late(wt.ready, limit);
    how = "opened";
  } catch (e) {
    how = String(e.message || e).slice(0, 60);
  }
  const ms = Math.round(performance.now() - t);
  try { wt.close(); } catch {}
  return [ms, how];
}
async function watch(port, seconds) {
  const wt = new WebTransport(at(port, part), pin("@HASH@"));
  wt.closed.catch(() => {});
  const d = wt.datagrams;
  try {
    if ("incomingMaxBufferedDatagrams" in d) d.incomingMaxBufferedDatagrams = 256;
    else if ("incomingHighWaterMark" in d) d.incomingHighWaterMark = 256;
  } catch {}
  await late(wt.ready, 9000);
  const out = { datagrams: 0, longest_gap_ms: 0, after_gap_at_once: 0, numbers_skipped: 0 };
  let last = performance.now(), gapEnd = 0, first = last, ended = null, lastSeq = -1;
  (async () => {
    const r = d.readable.getReader();
    for (;;) {
      const { done, value } = await r.read();
      if (done) break;
      const now = performance.now();
      const seq = new DataView(value.buffer, value.byteOffset).getUint32(0);
      out.datagrams++;
      if (now - last > out.longest_gap_ms) {
        out.longest_gap_ms = Math.round(now - last);
        out.after_gap_at_once = 0;
        out.numbers_skipped = lastSeq >= 0 ? seq - lastSeq - 1 : 0;
        gapEnd = now;
      }
      if (now - gapEnd < 30) out.after_gap_at_once++;
      last = now;
      lastSeq = seq;
    }
  })().catch(() => {});
  const end = wt.closed
    .then(c => "closed: " + c.closeCode + " " + c.reason, e => "error: " + String(e.message || e).slice(0, 90))
    .then(how => { ended = [Math.round(performance.now() - last), how]; });
  await Promise.race([end, wait(seconds * 1000)]);
  out.ended = ended
    ? { ms_after_the_last_datagram: ended[0], how: ended[1] }
    : "still open after " + Math.round((performance.now() - first) / 1000) + " s";
  if (!ended) wt.close({ closeCode: 3, reason: "enough" });
  return out;
}
async function fail(n) {
  const ms = [];
  while (ms.length < n) ms.push((await one(at("@DEAD@", part), pin("@HASH@"), 90000))[0]);
  return ms;
}
const parts = {
  forget: async () => {
    if (!sessionStorage.failed) {
      sessionStorage.failed = JSON.stringify(await fail(10));
      location.reload();
      await wait(20000);
    }
    return { ten_failures: JSON.parse(sessionStorage.failed), after_a_reload: await GOOD() };
  },
  dead: async () => ({ nobody_listens: await one(at("@DEAD@", part), pin("@HASH@"), 60000) }),
  mute: async () => ({ nobody_answers: await one(at("@MUTE@", part), pin("@HASH@"), 60000) }),
  cut: () => watch("@CUT@", 40),
  rebind: () => watch("@REBIND@", 7),
  sleep: () => watch("@UDP@", 18),
  hidden: () => watch("@UDP@", 10),
  reload_bye: async () => {
    if (!sessionStorage.again) {
      sessionStorage.again = 1;
      const wt = new WebTransport(at("@UDP@", "before-reload-bye-" + navigator.userAgent.match(/Firefox|Chrome/)[0]), pin("@HASH@"));
      wt.closed.catch(() => {});
      addEventListener("pagehide", () => wt.close({ closeCode: 4, reason: "reload" }));
      await late(wt.ready, 9000);
      await wait(700);
      location.reload();
      await wait(20000);
    }
    return { after_reload: await GOOD() };
  },
  reload: async () => {
    if (!sessionStorage.again) {
      sessionStorage.again = 1;
      const wt = new WebTransport(at("@UDP@", "before-reload-" + navigator.userAgent.match(/Firefox|Chrome/)[0]), pin("@HASH@"));
      wt.closed.catch(() => {});
      await late(wt.ready, 9000);
      await wait(700);
      location.reload();
      await wait(20000);
    }
    return { after_reload: await GOOD() };
  },
};
parts[part]()
  .catch(e => ({ error: String(e && e.stack || e) }))
  .then(out => fetch("/report", {
    method: "POST",
    body: JSON.stringify({
      hidden: document.hidden,
      browser: (navigator.userAgent.match(/(Firefox|Chrome)\/\d+/) || ["unknown"])[0],
      part,
      ...out
    })
  }));
</script>"#;

const WEB_HARNESS_HTML: &str = r#"<!doctype html><meta charset="utf-8"><title>quic web.rs harness</title><script type="module">
window.nap = ms => new Promise(r => setTimeout(r, ms));
const rejections = [];
window.addEventListener("unhandledrejection", e => {
  rejections.push(String(e.reason && (e.reason.message || e.reason) || "unknown"));
});
const tag = (navigator.userAgent.match(/Firefox|Chrome/) || ["Other"])[0];
const H = "@HASH@";
const url = label => `https://127.0.0.1:@UDP@/dotaoss?${label}-${tag}`;
const late = (p, ms) => Promise.race([p, window.nap(ms).then(() => { throw new Error("timeout"); })])
  .catch(e => "ERROR: " + String(e && e.message || e));
const report = out => fetch("/report", { method: "POST", body: JSON.stringify({ tag, ...out }) });
try {
  const m = await import("/quic_web_harness.js");
  await m.default({ module_or_path: "/quic_web_harness_bg.wasm" });
  if (!sessionStorage.web_again) {
    const out = {};
    out.core = await late(m.core_session(url("core"), H), 15000);
    out.wrong = await late(m.wrong_hash(url("wrong")), 8000);
    out.close_with = await late(m.close_with_code(url("close_with"), H, 9, "player left"), 8000);
    out.qpack = await late(m.drop_open_after(url("qpack"), H, 900), 8000);
    out.drop_open = await late(m.drop_open_after(url("drop_open"), H, 0), 8000);
    await window.nap(600);
    out.drop_dialing = m.drop_dialing(url("drop_dialing"), H);
    await window.nap(600);
    out.rejections_before_reload = rejections.slice();
    sessionStorage.web_again = JSON.stringify(out);
    await late(m.hold_until_pagehide(url("hold"), H), 8000);
    await window.nap(400);
    location.reload();
    await window.nap(20000);
  } else {
    const out = JSON.parse(sessionStorage.web_again);
    out.after_reload = await late(m.drop_open_after(url("after_reload"), H, 0), 8000);
    await window.nap(1200);
    out.rejections_after_reload = rejections.slice();
    await report(out);
  }
} catch (e) {
  await report({ tag, error: String(e && e.stack || e), rejections });
}
</script>"#;

fn loopback_any() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn format_tenths(duration: Duration) -> String {
    let millis = duration.as_millis();
    format!("{}.{}", millis / 1_000, (millis % 1_000) / 100)
}

fn roll_xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

async fn serve_http_pages(listener: TcpListener, page: String, reports: mpsc::Sender<String>) {
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let page = page.clone();
        let reports = reports.clone();
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8_192];
            loop {
                let Ok(count) = stream.read(&mut chunk).await else {
                    return;
                };
                if count == 0 {
                    return;
                }
                if let Some(slice) = chunk.get(..count) {
                    buf.extend_from_slice(slice);
                }
                let text = String::from_utf8_lossy(&buf).into_owned();
                let Some(head_end) = text.find("\r\n\r\n") else {
                    continue;
                };
                let content_length = text
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|val| val.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                let body_start = head_end.saturating_add(4);
                if buf.len() < body_start.saturating_add(content_length) {
                    continue;
                }
                let response_body = if text.starts_with("POST") {
                    if let Some(payload) = text.get(body_start..) {
                        let _sent = reports.send(payload.to_owned()).await;
                    }
                    String::new()
                } else {
                    page.clone()
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{response_body}",
                    response_body.len()
                );
                let _written = stream.write_all(reply.as_bytes()).await;
                return;
            }
        });
    }
}

#[derive(Clone, Copy)]
enum RelayMode {
    Lose(u64),
    Cut(Duration),
    Rebind(Duration),
}

fn spawn_downlink(
    upstream: Arc<UdpSocket>,
    downstream: Arc<UdpSocket>,
    client_addr: SocketAddr,
    cut_at: Option<Instant>,
    lose_one_in: u64,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2_048];
        let mut rng = 0x2545_f491_4f6c_dd1du64;
        while let Ok(count) = upstream.recv(&mut buf).await {
            let allowed_time = cut_at.is_none_or(|deadline| Instant::now() < deadline);
            let allowed_drop =
                lose_one_in == 0 || !roll_xorshift(&mut rng).is_multiple_of(lose_one_in);
            if allowed_time
                && allowed_drop
                && let Some(packet) = buf.get(..count)
            {
                let _sent = downstream.send_to(packet, client_addr).await;
            }
        }
    })
}

async fn run_relay(socket: UdpSocket, server: SocketAddr, mode: RelayMode) {
    struct RelayPeer {
        upstream: Arc<UdpSocket>,
        started: Instant,
        moved: bool,
        downlink: tokio::task::JoinHandle<()>,
    }

    let socket = Arc::new(socket);
    let mut peers: BTreeMap<SocketAddr, RelayPeer> = BTreeMap::new();
    let mut buf = vec![0u8; 2_048];
    let mut rng = 0x9e37_79b9_7f4a_7c15u64;
    let lose_one_in = match mode {
        RelayMode::Lose(n) => n,
        RelayMode::Cut(_) | RelayMode::Rebind(_) => 0,
    };

    loop {
        let Ok((count, from)) = socket.recv_from(&mut buf).await else {
            continue;
        };
        if let std::collections::btree_map::Entry::Vacant(slot) = peers.entry(from) {
            let Ok(up) = UdpSocket::bind(loopback_any()).await else {
                continue;
            };
            if up.connect(server).await.is_err() {
                continue;
            }
            let upstream = Arc::new(up);
            let started = Instant::now();
            let cut_at = match mode {
                RelayMode::Cut(after) => Some(started + after),
                RelayMode::Lose(_) | RelayMode::Rebind(_) => None,
            };
            let downlink = spawn_downlink(
                Arc::clone(&upstream),
                Arc::clone(&socket),
                from,
                cut_at,
                lose_one_in,
            );
            slot.insert(RelayPeer {
                upstream,
                started,
                moved: false,
                downlink,
            });
        }
        let Some(peer) = peers.get_mut(&from) else {
            continue;
        };
        match mode {
            RelayMode::Cut(after) if peer.started.elapsed() > after => continue,
            RelayMode::Rebind(after) if !peer.moved && peer.started.elapsed() > after => {
                peer.downlink.abort();
                if let Ok(fresh) = UdpSocket::bind(loopback_any()).await
                    && fresh.connect(server).await.is_ok()
                {
                    let upstream = Arc::new(fresh);
                    peer.downlink =
                        spawn_downlink(Arc::clone(&upstream), Arc::clone(&socket), from, None, 0);
                    peer.upstream = upstream;
                    peer.moved = true;
                    println!("RELAY: a new address towards the server");
                }
            }
            RelayMode::Lose(n) if roll_xorshift(&mut rng).is_multiple_of(n) => continue,
            _ => {}
        }
        if let Some(packet) = buf.get(..count) {
            let _sent = peer.upstream.send(packet).await;
        }
    }
}

async fn serve_core_peer(peer: Peer, who: &str) {
    println!(
        "SERVER {who}: datagrams up to {} bytes",
        peer.max_datagram_size()
    );
    let Some((mut send, mut recv)) = peer.accept_bi().await else {
        println!("SERVER {who}: no control stream");
        return;
    };
    let echo = tokio::spawn(async move {
        let mut buf = [0u8; 4_096];
        while let Ok(Some(count)) = recv.read(&mut buf).await {
            if let Some(slice) = buf.get(..count)
                && send.write_all(slice).await.is_err()
            {
                break;
            }
        }
        if send.finish().is_err() {}
    });
    let size = peer.max_datagram_size().min(MAX_DATAGRAM_PAYLOAD);
    let mut failed = 0u32;
    for seq in 0..DATAGRAMS {
        let mut frame = vec![0x5a; size];
        if let Some(prefix) = frame.get_mut(..4) {
            prefix.copy_from_slice(&seq.to_be_bytes());
        }
        if peer.send_datagram(&frame).is_err() {
            failed = failed.saturating_add(1);
        }
        tokio::time::sleep(Duration::from_millis(3)).await;
    }
    for index in 0..STREAMS {
        let Ok(mut stream) = peer.open_uni().await else {
            break;
        };
        let mut body = vec![(index % 251) as u8; STREAM_BYTES];
        if let Some(first) = body.first_mut() {
            *first = 1;
        }
        let _wrote = stream.write_all(&body).await;
        if stream.finish().is_err() {}
    }
    println!("SERVER {who}: {failed} datagrams not sent");
    let _done = tokio::time::timeout(Duration::from_secs(20), echo).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    peer.close(7, b"the match is over").await;
}

async fn accept_core_server(server: QuicServer, logged_browsers: Arc<AtomicU8>) {
    while let Some(incoming) = server.accept_incoming().await {
        let server = server.clone();
        let logged_browsers = Arc::clone(&logged_browsers);
        tokio::spawn(async move {
            match server.complete_handshake(incoming).await {
                Ok(AcceptedPeer::Native(peer)) => serve_core_peer(peer, "native").await,
                Ok(AcceptedPeer::Web {
                    peer,
                    request,
                    settings,
                }) => {
                    let kind = h3::classify_browser(&request.user_agent, &settings);
                    let bit = match kind {
                        h3::BrowserKind::Chromium => 1u8 << 0,
                        h3::BrowserKind::Firefox => 1u8 << 1,
                        h3::BrowserKind::Other => 1u8 << 2,
                    };
                    if logged_browsers.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
                        println!(
                            "SETTINGS {}: {}",
                            kind.as_str(),
                            h3::format_settings(&settings)
                        );
                    }
                    serve_core_peer(peer, "browser").await;
                }
                Err(error) => {
                    println!("SERVER: refused peer ({error})");
                }
            }
        });
    }
}

async fn run_native_core(addr: SocketAddr, hash: [u8; 32]) {
    let ok_client = QuicClient::bind(loopback_any(), ClientConfig::pinned(NATIVE_ALPN, hash))
        .expect("bind pinned native client");
    match ok_client.connect(addr, "localhost").await {
        Err(error) => println!("NATIVE right hash: refused: {error}"),
        Ok(mut peer) => {
            let max_dg = peer.max_datagram_size();
            let conn = peer.connection().clone();
            let dg_task = tokio::spawn(async move {
                let mut count = 0u32;
                while conn.read_datagram().await.is_ok() {
                    count = count.saturating_add(1);
                }
                count
            });
            let uni_conn = peer.connection().clone();
            let uni_task = tokio::spawn(async move {
                let mut count = 0u32;
                while let Ok(mut stream) = uni_conn.accept_uni().await {
                    if let Ok(body) = stream.read_to_end(1 << 20).await
                        && body.len() == STREAM_BYTES
                        && body.first() == Some(&1)
                    {
                        count = count.saturating_add(1);
                    }
                }
                count
            });
            let (mut send, mut recv) = peer.open_bi().await.expect("open native control stream");
            send.write_all(b"DOTAOSS preamble")
                .await
                .expect("write native preamble");
            send.finish().expect("finish native preamble");
            let echo = recv.read_to_end(1_024).await.unwrap_or_default();
            let closed = peer.closed().await;
            let got_dg = dg_task.await.unwrap_or(0);
            let got_streams = uni_task.await.unwrap_or(0);
            let close_str = match closed {
                PeerClose::Application { code, reason } => {
                    format!("{code}:{}", String::from_utf8_lossy(&reason))
                }
                other => other.to_string(),
            };
            println!(
                "NATIVE right hash: max_dg={max_dg} echo=\"{}\" datagrams={got_dg}/{DATAGRAMS} streams={got_streams}/{STREAMS} closed={close_str}",
                String::from_utf8_lossy(&echo)
            );
        }
    }

    let bad_client = QuicClient::bind(loopback_any(), ClientConfig::pinned(NATIVE_ALPN, [0u8; 32]))
        .expect("bind wrong-hash native client");
    match bad_client.connect(addr, "localhost").await {
        Err(error) => println!("NATIVE wrong hash: refused: {error}"),
        Ok(_) => println!("NATIVE wrong hash: UNEXPECTEDLY CONNECTED"),
    }
}

async fn run_core(wanted: usize) -> Result<(), Box<dyn std::error::Error>> {
    let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)?;
    let hash_hex = cert.sha256_hex();
    let cert_line = cert
        .cert_line()
        .expect("self-signed certificate exposes CERT line");

    let old_cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], 15)?;
    let old_hash_hex = old_cert.sha256_hex();

    let own = TcpListener::bind(loopback_any()).await?;
    let foreign = TcpListener::bind(loopback_any()).await?;
    let home = own.local_addr()?;
    let other = foreign.local_addr()?;
    let allowed = vec![format!("http://{home}")];

    let mut cfg = ServerConfig::new(NATIVE_ALPN, WEB_PATH, cert.clone());
    cfg.allowed_origins = allowed.clone();
    let server = QuicServer::bind(loopback_any(), cfg)?;
    let udp = server.local_addr()?;

    let mut old_cfg = ServerConfig::new(NATIVE_ALPN, WEB_PATH, old_cert);
    old_cfg.allowed_origins = allowed;
    let old_server = QuicServer::bind(loopback_any(), old_cfg)?;
    let old_port = old_server.local_addr()?.port();

    let lossy = UdpSocket::bind(loopback_any()).await?;
    let relay_port = lossy.local_addr()?.port();
    tokio::spawn(run_relay(lossy, udp, RelayMode::Lose(50)));

    let page = CORE_PAGE_HTML
        .replace("@HASH@", &hash_hex)
        .replace("@UDP@", &udp.port().to_string())
        .replace("@RELAY@", &relay_port.to_string())
        .replace("@OLD@", &old_port.to_string())
        .replace("@OLDHASH@", &old_hash_hex);

    let (tx, mut rx) = mpsc::channel(16);
    let logged_browsers = Arc::new(AtomicU8::new(0));
    tokio::spawn(accept_core_server(server, Arc::clone(&logged_browsers)));
    tokio::spawn(accept_core_server(old_server, logged_browsers));
    tokio::spawn(serve_http_pages(own, page.clone(), tx.clone()));
    tokio::spawn(serve_http_pages(foreign, page, tx));

    println!("{cert_line}");
    println!("PAGE http://{home}/");
    println!("OTHER http://{other}/?foreign");

    run_native_core(udp, cert.sha256()).await;

    for _ in 0..wanted {
        match tokio::time::timeout(Duration::from_secs(50), rx.recv()).await {
            Ok(Some(report)) => println!("REPORT {report}"),
            _ => {
                println!("REPORT none in time");
                break;
            }
        }
    }
    Ok(())
}

async fn hold_faults_session(mut peer: Peer, what: String) {
    let started = Instant::now();
    let mut seq = 0u32;
    println!("SERVER {what}: a session began");
    let why = loop {
        tokio::select! {
            reason = peer.closed() => break reason,
            () = tokio::time::sleep(Duration::from_millis(33)) => {
                let mut frame = vec![0x5a; 1_000];
                if let Some(prefix) = frame.get_mut(..4) {
                    prefix.copy_from_slice(&seq.to_be_bytes());
                }
                seq = seq.saturating_add(1);
                if peer.send_datagram(&frame).is_err() {}
            }
            else => break PeerClose::StreamClosed,
        }
    };
    println!(
        "SERVER {what}: the session ended after {} s: {why}",
        format_tenths(started.elapsed())
    );
}

async fn accept_faults_server(server: QuicServer, allowed_origin: String) {
    let allowed = vec![allowed_origin];
    while let Some(incoming) = server.accept_incoming().await {
        let allowed = allowed.clone();
        tokio::spawn(async move {
            let Ok(conn) = incoming.await else {
                return;
            };
            let Some(asked) = h3::accept(conn, DEFAULT_HANDSHAKE_TIMEOUT).await else {
                return;
            };
            let valid_path = asked.request.path == WEB_PATH.as_bytes()
                || asked.request.path.starts_with(b"/dotaoss?");
            if !valid_path || !h3::origin_allowed(&asked.request.origin, &allowed) {
                asked.refuse().await;
                return;
            }
            let path_text = String::from_utf8_lossy(&asked.request.path);
            let what = path_text
                .split_once('?')
                .map_or("-", |(_, query)| query)
                .to_owned();
            if let Some(session) = asked.welcome().await {
                hold_faults_session(Peer::web(session), what).await;
            }
        });
    }
}

async fn run_native_timeout_probe(label: &'static str, addr: SocketAddr, idle_secs: u64) {
    let mut cfg = ClientConfig::pinned(NATIVE_ALPN, [0u8; 32]);
    cfg.transport = TransportLimits {
        idle_timeout: Some(Duration::from_secs(idle_secs)),
        ..TransportLimits::client_default()
    };
    let client = QuicClient::bind(loopback_any(), cfg).expect("bind timeout probe client");
    let started = Instant::now();
    let outcome =
        tokio::time::timeout(Duration::from_secs(30), client.connect(addr, "localhost")).await;
    let summary = match outcome {
        Ok(Err(error)) => {
            if error.to_string().contains("timed out") {
                "timed out".to_owned()
            } else {
                error.to_string()
            }
        }
        Ok(Ok(_)) => "connected".to_owned(),
        Err(_) => "no end".to_owned(),
    };
    println!(
        "NATIVE {label}, idle limit Some({idle_secs}): {summary} after {} s",
        format_tenths(started.elapsed())
    );
}

async fn run_faults(wanted: usize, limit_secs: u64) -> Result<(), Box<dyn std::error::Error>> {
    let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)?;
    let hash_hex = cert.sha256_hex();

    let own = TcpListener::bind(loopback_any()).await?;
    let home = own.local_addr()?;
    let home_origin = format!("http://{home}");

    let server = QuicServer::bind(
        loopback_any(),
        ServerConfig::new(NATIVE_ALPN, WEB_PATH, cert),
    )?;
    let udp = server.local_addr()?;
    tokio::spawn(accept_faults_server(server, home_origin));

    let cut = UdpSocket::bind(loopback_any()).await?;
    let rebind = UdpSocket::bind(loopback_any()).await?;
    let mute = UdpSocket::bind(loopback_any()).await?;
    let gone = UdpSocket::bind(loopback_any()).await?;
    let cut_port = cut.local_addr()?.port();
    let rebind_port = rebind.local_addr()?.port();
    let mute_addr = mute.local_addr()?;
    let dead_addr = gone.local_addr()?;
    drop(gone);

    tokio::spawn(run_relay(cut, udp, RelayMode::Cut(Duration::from_secs(2))));
    tokio::spawn(run_relay(
        rebind,
        udp,
        RelayMode::Rebind(Duration::from_secs(2)),
    ));

    let page = FAULTS_PAGE_HTML
        .replace("@HASH@", &hash_hex)
        .replace("@UDP@", &udp.port().to_string())
        .replace("@CUT@", &cut_port.to_string())
        .replace("@REBIND@", &rebind_port.to_string())
        .replace("@MUTE@", &mute_addr.port().to_string())
        .replace("@DEAD@", &dead_addr.port().to_string());

    let (tx, mut rx) = mpsc::channel(32);
    tokio::spawn(serve_http_pages(own, page, tx));

    println!("PAGE http://{home}/");
    tokio::spawn(run_native_timeout_probe("nobody listens", dead_addr, 10));
    tokio::spawn(run_native_timeout_probe("nobody answers", mute_addr, 10));

    let started = Instant::now();
    let budget = Duration::from_secs(limit_secs);
    for _ in 0..wanted {
        let left = budget.saturating_sub(started.elapsed());
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(report)) => {
                println!("REPORT {} s {report}", started.elapsed().as_secs());
            }
            _ => {
                println!("REPORT no more in time");
                break;
            }
        }
    }
    drop(mute);
    Ok(())
}

async fn serve_web_harness_http(
    listener: TcpListener,
    page: String,
    harness_dir: PathBuf,
    reports: mpsc::Sender<String>,
) {
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let page = page.clone();
        let harness_dir = harness_dir.clone();
        let reports = reports.clone();
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8_192];
            loop {
                let Ok(count) = stream.read(&mut chunk).await else {
                    return;
                };
                if count == 0 {
                    return;
                }
                if let Some(slice) = chunk.get(..count) {
                    buf.extend_from_slice(slice);
                }
                let text = String::from_utf8_lossy(&buf).into_owned();
                let Some(head_end) = text.find("\r\n\r\n") else {
                    continue;
                };
                let content_length = text
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|val| val.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                let body_start = head_end.saturating_add(4);
                if buf.len() < body_start.saturating_add(content_length) {
                    continue;
                }
                let path = text
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (content_type, body): (&str, Vec<u8>) = if text.starts_with("POST") {
                    if let Some(payload) = text.get(body_start..) {
                        let _sent = reports.send(payload.to_owned()).await;
                    }
                    ("text/plain", Vec::new())
                } else if path == "/quic_web_harness.js" {
                    let data =
                        std::fs::read(harness_dir.join("quic_web_harness.js")).unwrap_or_default();
                    ("text/javascript", data)
                } else if path == "/quic_web_harness_bg.wasm" {
                    let data = std::fs::read(harness_dir.join("quic_web_harness_bg.wasm"))
                        .unwrap_or_default();
                    ("application/wasm", data)
                } else {
                    ("text/html", page.into_bytes())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _wrote_head = stream.write_all(header.as_bytes()).await;
                let _wrote_body = stream.write_all(&body).await;
                return;
            }
        });
    }
}

struct ActiveSessionGuard {
    active: Arc<AtomicUsize>,
}

impl Drop for ActiveSessionGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn handle_web_harness_peer(mut peer: Peer, what: String, active: Arc<AtomicUsize>) {
    active.fetch_add(1, Ordering::SeqCst);
    let _guard = ActiveSessionGuard { active };
    let started = Instant::now();
    println!("WEB_BEGIN {what}");
    if what.starts_with("core-") {
        if let Some((mut tx, mut rx)) = peer.accept_bi().await {
            let echo = tokio::spawn(async move {
                let mut buf = [0u8; 4_096];
                while let Ok(Some(count)) = rx.read(&mut buf).await {
                    if let Some(slice) = buf.get(..count)
                        && tx.write_all(slice).await.is_err()
                    {
                        break;
                    }
                }
                let _finished = tx.finish();
            });
            let size = peer.max_datagram_size().min(MAX_DATAGRAM_PAYLOAD);
            for seq in 0..DATAGRAMS {
                let mut frame = vec![0x5a; size];
                if let Some(prefix) = frame.get_mut(..4) {
                    prefix.copy_from_slice(&seq.to_be_bytes());
                }
                let _sent = peer.send_datagram(&frame);
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            for index in 0..5u32 {
                let Ok(mut uni) = peer.open_uni().await else {
                    break;
                };
                let mut body = vec![(index % 251) as u8; STREAM_BYTES];
                if let Some(first) = body.first_mut() {
                    *first = 1;
                }
                let _wrote = uni.write_all(&body).await;
                let _finished = uni.finish();
            }
            let _done = tokio::time::timeout(Duration::from_secs(15), echo).await;
            tokio::time::sleep(Duration::from_millis(1_000)).await;
        }
        peer.close(7, b"the match is over").await;
        println!(
            "WEB_END {what} after {} s: closed by server",
            format_tenths(started.elapsed())
        );
        return;
    }
    if what.starts_with("qpack-") {
        let outcome = tokio::time::timeout(Duration::from_millis(500), peer.accept_uni()).await;
        let status = match outcome {
            Err(_) => "pending_dropped",
            Ok(None) => "none",
            Ok(Some(_)) => "stream",
        };
        println!("WEB_QPACK {what}: {status}");
    }
    let why = peer.closed().await;
    println!(
        "WEB_END {what} after {} s: {why}",
        format_tenths(started.elapsed())
    );
}

async fn run_web(wanted: usize, harness_dir: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let cert = ServerCertificate::self_signed(&["localhost", "127.0.0.1"], SELF_SIGNED_DAYS)?;
    let hash_hex = cert.sha256_hex();

    let own = TcpListener::bind(loopback_any()).await?;
    let home = own.local_addr()?;
    let allowed = vec![format!("http://{home}")];

    let server = QuicServer::bind(
        loopback_any(),
        ServerConfig::new(NATIVE_ALPN, WEB_PATH, cert),
    )?;
    let udp = server.local_addr()?;
    let active = Arc::new(AtomicUsize::new(0));

    let server_active = Arc::clone(&active);
    tokio::spawn(async move {
        while let Some(incoming) = server.accept_incoming().await {
            let allowed = allowed.clone();
            let active = Arc::clone(&server_active);
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else {
                    return;
                };
                let Some(asked) = h3::accept(conn, DEFAULT_HANDSHAKE_TIMEOUT).await else {
                    return;
                };
                let valid_path = asked.request.path == WEB_PATH.as_bytes()
                    || asked.request.path.starts_with(b"/dotaoss?");
                if !valid_path || !h3::origin_allowed(&asked.request.origin, &allowed) {
                    asked.refuse().await;
                    return;
                }
                let path_text = String::from_utf8_lossy(&asked.request.path);
                let what = path_text
                    .split_once('?')
                    .map_or("-", |(_, query)| query)
                    .to_owned();
                if let Some(session) = asked.welcome().await {
                    handle_web_harness_peer(Peer::web(session), what, active).await;
                }
            });
        }
    });

    let page = WEB_HARNESS_HTML
        .replace("@HASH@", &hash_hex)
        .replace("@UDP@", &udp.port().to_string());
    let (tx, mut rx) = mpsc::channel(16);
    tokio::spawn(serve_web_harness_http(own, page, harness_dir, tx));

    println!("PAGE http://{home}/");
    for _ in 0..wanted {
        match tokio::time::timeout(Duration::from_secs(45), rx.recv()).await {
            Ok(Some(report)) => println!("WEB_REPORT {report}"),
            _ => {
                println!("WEB_REPORT none in time");
                break;
            }
        }
    }
    // Brief grace so any in-flight browser close frames finish arriving before checking ghosts.
    tokio::time::sleep(Duration::from_secs(2)).await;
    println!("WEB_ACTIVE {}", active.load(Ordering::SeqCst));
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "core".to_owned());
    let wanted = args
        .next()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1);
    match mode.as_str() {
        "core" => run_core(wanted).await,
        "faults" => {
            let limit_secs = args
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(65);
            run_faults(wanted, limit_secs).await
        }
        "web" => {
            let harness_dir = args
                .next()
                .map(PathBuf::from)
                .ok_or("web mode requires <harness_dir> argument")?;
            run_web(wanted, harness_dir).await
        }
        other => Err(format!("unknown mode {other:?}; expected `core`, `faults`, or `web`").into()),
    }
}
