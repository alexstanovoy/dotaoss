//! Deterministic client socket transport fuzzer against hostile server byte streams.
//!
//! Exercises BOTH:
//! - `socket/tcp.rs` (`TcpTestClient` -> `TcpFrames` + `Unpacker`) over a chunked `Read + Write` mock
//! - `tokio_client.rs` (`AsyncLink::from_stream`) over `tokio::io::duplex` + `start_paused(true)`
//!
//! Asserts zero panics, zero hangs, and strict `Inbox` entry/byte bounds across every mode.
#![no_main]

use std::io::{self, ErrorKind, Read, Write};
use std::time::Duration;

use dotaoss_proto::{ClientMsg, Role, WIRE_PREAMBLE_MAGIC, encode_preamble};
use dotaoss_wire::inbox::{MAX_INBOX_ENTRIES, MAX_INBOX_HELD_BYTES};
use dotaoss_wire::{AsyncLink, ClientConfig, Greeting, Inbox, TcpTestClient};
use libfuzzer_sys::fuzz_target;
use tokio::io::AsyncWriteExt;

const BUILD_ID: [u8; 32] = [0x25; 32];
const MAX_READ_STEPS: usize = 256;

/// Deterministic chunked `Read + Write` mock simulating hostile server TCP fragmentation,
/// `ErrorKind::Interrupted`, and bounded write absorption with zero real sockets.
struct ChunkedMockStream<'a> {
    input: &'a [u8],
    pos: usize,
    chunk_seed: u8,
    interrupted_once: bool,
    written: usize,
    write_limit: usize,
}

impl<'a> ChunkedMockStream<'a> {
    fn new(input: &'a [u8], chunk_seed: u8) -> Self {
        Self {
            input,
            pos: 0,
            chunk_seed,
            interrupted_once: false,
            written: 0,
            write_limit: 64 * 1024,
        }
    }
}

impl Read for ChunkedMockStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.input.len() {
            return Ok(0);
        }
        if !self.interrupted_once && (self.chunk_seed & 0x80) != 0 && self.pos > 0 {
            self.interrupted_once = true;
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        let max_step = usize::from((self.chunk_seed & 0x3f).max(1));
        self.chunk_seed = self.chunk_seed.wrapping_mul(37).wrapping_add(13);
        let remaining = self.input.len() - self.pos;
        let take = remaining.min(buf.len()).min(max_step);
        buf[..take].copy_from_slice(&self.input[self.pos..self.pos + take]);
        self.pos += take;
        Ok(take)
    }
}

impl Write for ChunkedMockStream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written >= self.write_limit {
            return Err(io::Error::from(ErrorKind::BrokenPipe));
        }
        let room = self.write_limit - self.written;
        let take = buf.len().min(room);
        self.written += take;
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn assert_inbox_bounds(inbox: &Inbox) {
    assert!(
        inbox.len() <= MAX_INBOX_ENTRIES,
        "inbox entry count {} exceeded {MAX_INBOX_ENTRIES}",
        inbox.len()
    );
    assert!(
        inbox.held() <= MAX_INBOX_HELD_BYTES,
        "inbox held bytes {} exceeded {MAX_INBOX_HELD_BYTES}",
        inbox.held()
    );
}

fn fuzz_sync_tcp_client(flags: u8, chunk_seed: u8, payload: &[u8]) {
    let mut raw = Vec::new();
    if (flags & 1) != 0 {
        raw.extend_from_slice(&encode_preamble(WIRE_PREAMBLE_MAGIC, BUILD_ID));
    }
    raw.extend_from_slice(payload);

    let mock = ChunkedMockStream::new(&raw, chunk_seed);
    let mut client = TcpTestClient::new(mock, BUILD_ID);
    let _ = client.send_preamble(BUILD_ID);
    let _ = client.send_message(&ClientMsg::hello(Role::Player, "sync", None));

    let mut inbox = Inbox::default();
    for step in 0..MAX_READ_STEPS {
        match client.read_message() {
            Ok(Some(msg)) => {
                if inbox.push(msg).is_err() {
                    break;
                }
                assert_inbox_bounds(&inbox);
                if (flags & 2) != 0 && step % 8 == 7 {
                    let _ = inbox.take_all();
                    assert_eq!(inbox.len(), 0);
                    assert_eq!(inbox.held(), 0);
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
    let _ = inbox.take_all();
    assert_eq!(inbox.len(), 0);
    assert_eq!(inbox.held(), 0);
}

fn fuzz_async_link(mode: u8, flags: u8, chunk_seed: u8, payload: &[u8]) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return,
    };

    let mut raw = Vec::new();
    if (flags & 1) != 0 {
        raw.extend_from_slice(&encode_preamble(WIRE_PREAMBLE_MAGIC, BUILD_ID));
    }
    raw.extend_from_slice(payload);
    let stall_before_eof = (flags & 4) != 0;
    let drain_client_writes = (flags & 8) == 0;

    rt.block_on(async move {
        let (client_io, server_io) = tokio::io::duplex(4096);
        let (mut server_r, mut server_w) = tokio::io::split(server_io);

        // Background mock server task draining client bytes (or applying backpressure) while
        // feeding chunked hostile server bytes.
        let reader_task = tokio::spawn(async move {
            if drain_client_writes {
                let mut sink = [0u8; 1024];
                loop {
                    match tokio::io::AsyncReadExt::read(&mut server_r, &mut sink).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
            } else {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        });

        let writer_task = tokio::spawn(async move {
            let mut pos = 0usize;
            let mut seed = chunk_seed;
            while pos < raw.len() {
                let step = usize::from((seed & 0x7f).max(1));
                seed = seed.wrapping_mul(31).wrapping_add(7);
                let end = (pos + step).min(raw.len());
                if server_w.write_all(&raw[pos..end]).await.is_err() {
                    return;
                }
                pos = end;
                tokio::task::yield_now().await;
            }
            if stall_before_eof {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
            let _ = server_w.shutdown().await;
        });

        let timeout = Duration::from_secs(2);
        let cfg = ClientConfig { build_id: BUILD_ID };
        if let Ok(mut link) = AsyncLink::from_stream(client_io, timeout, cfg).await {
            if mode == 1 {
                let mut inbox = Inbox::default();
                let _ = link
                    .send(&ClientMsg::hello(Role::Player, "async", None))
                    .await;
                for step in 0..MAX_READ_STEPS {
                    match link.recv().await {
                        Ok(Some(msg)) => {
                            if inbox.push(msg).is_err() {
                                break;
                            }
                            assert_inbox_bounds(&inbox);
                            if (flags & 2) != 0 && step % 8 == 7 {
                                let _ = inbox.take_all();
                                assert_eq!(inbox.len(), 0);
                                assert_eq!(inbox.held(), 0);
                            }
                        }
                        Ok(None) | Err(_) => break,
                    }
                }
                let _ = link.shutdown().await;
                let _ = inbox.take_all();
                assert_eq!(inbox.len(), 0);
                assert_eq!(inbox.held(), 0);
            } else {
                let greeting = Greeting {
                    role: Role::Player,
                    name: "greet".into(),
                    key: None,
                    agent: None,
                };
                let _ = link.greet(greeting).await;
                let _ = link.shutdown().await;
            }
        }

        writer_task.abort();
        reader_task.abort();
        if let Err(err) = writer_task.await {
            assert!(!err.is_panic(), "mock server writer task panicked: {err:?}");
        }
        if let Err(err) = reader_task.await {
            assert!(!err.is_panic(), "mock server reader task panicked: {err:?}");
        }
    });
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 {
        return;
    }
    let mode = data[0] % 3;
    let flags = data[1];
    let chunk_seed = data[2];
    let payload = &data[3..data.len().min(16 * 1024)];

    match mode {
        0 => fuzz_sync_tcp_client(flags, chunk_seed, payload),
        1 | 2 => fuzz_async_link(mode, flags, chunk_seed, payload),
        _ => {}
    }
});
