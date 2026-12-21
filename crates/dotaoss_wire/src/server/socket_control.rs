//! Transport socket-control seam and generic acceptor traits.
//!
//! Confines `socket2` / OS socket options (`TCP_NODELAY`, `SO_SNDBUF`, `SO_LINGER = 0`) and
//! listener acceptance behind traits so both TCP and WebSocket server tasks run identically over
//! real `tokio::net::TcpStream` sockets and deterministic `tokio::io::duplex` streams in tests
//! and fuzzers.

use std::future::Future;
use std::io;
use std::net::{IpAddr, TcpStream as StdTcpStream};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};

/// Everything the server transport does to a socket other than moving bytes.
pub trait SocketControl: Send + Sync + 'static {
    /// Remote peer IP address, used for per-source admission bounds.
    fn peer(&self) -> Option<IpAddr>;
    /// Disables Nagle's algorithm (`TCP_NODELAY`) for low-latency frame delivery.
    fn set_nodelay(&self) -> io::Result<()>;
    /// Caps the kernel send buffer size (`SO_SNDBUF`) so slow peers trip backpressure early.
    fn set_send_buffer(&self, bytes: usize) -> io::Result<()>;
    /// Marks the socket to abort with `RST` (`SO_LINGER = 0`, skipping graceful `FIN`) on drop.
    fn reset_on_close(&self) -> io::Result<()>;
}

/// Real OS TCP socket controller confining all `socket2` option calls for TCP and WebSocket tasks.
pub struct TcpSocketControl {
    socket: StdTcpStream,
    peer: Option<IpAddr>,
    reset: Arc<AtomicBool>,
}

impl TcpSocketControl {
    /// Captures a duplicated `std::net::TcpStream` handle for socket control alongside `tcp`.
    pub fn from_tcp(tcp: &TcpStream) -> io::Result<Self> {
        let peer = tcp.peer_addr().ok().map(|addr| addr.ip());
        let socket = StdTcpStream::from(socket2::SockRef::from(tcp).try_clone()?);
        Ok(Self {
            socket,
            peer,
            reset: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Wraps an already-owned `std::net::TcpStream` handle (used when splitting or upgrading).
    pub fn from_std(socket: StdTcpStream) -> Self {
        let peer = socket.peer_addr().ok().map(|addr| addr.ip());
        Self {
            socket,
            peer,
            reset: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Splits a `tokio::net::TcpStream` into `(read_half, write_half, control)` where
    /// `control.reset_on_close()` coordinates with [`TcpWriteHalf`] to skip `shutdown(Write)` and
    /// emit a clean `RST` without a preceding `FIN`.
    pub fn split_tcp(tcp: TcpStream) -> io::Result<(OwnedReadHalf, TcpWriteHalf, Self)> {
        let control = Self::from_tcp(&tcp)?;
        let reset = Arc::clone(&control.reset);
        let (read_half, write_half) = tcp.into_split();
        Ok((read_half, TcpWriteHalf::new(write_half, reset), control))
    }
}

impl SocketControl for TcpSocketControl {
    fn peer(&self) -> Option<IpAddr> {
        self.peer
    }

    fn set_nodelay(&self) -> io::Result<()> {
        self.socket.set_nodelay(true)
    }

    fn set_send_buffer(&self, bytes: usize) -> io::Result<()> {
        socket2::SockRef::from(&self.socket).set_send_buffer_size(bytes)
    }

    fn reset_on_close(&self) -> io::Result<()> {
        self.reset.store(true, Ordering::Release);
        socket2::SockRef::from(&self.socket).set_linger(Some(Duration::ZERO))
    }
}

/// Wrapper around `tokio::net::tcp::OwnedWriteHalf` that skips `shutdown(Write)` on drop when
/// [`TcpSocketControl::reset_on_close`] was invoked, ensuring a clean `RST` without a prior `FIN`.
pub struct TcpWriteHalf {
    inner: Option<OwnedWriteHalf>,
    reset: Arc<AtomicBool>,
}

impl TcpWriteHalf {
    pub(crate) fn new(inner: OwnedWriteHalf, reset: Arc<AtomicBool>) -> Self {
        Self {
            inner: Some(inner),
            reset,
        }
    }
}

impl Drop for TcpWriteHalf {
    fn drop(&mut self) {
        if let Some(half) = self.inner.take()
            && self.reset.load(Ordering::Acquire)
        {
            // Dropping `OwnedWriteHalf` calls `shutdown(Write)`, emitting a FIN ahead of the RST.
            // Forgetting it skips `shutdown(Write)` so closing the final half emits a clean RST.
            half.forget();
        }
    }
}

impl AsyncWrite for TcpWriteHalf {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_write(cx, buf),
            None => Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe))),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_flush(cx),
            None => Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe))),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_shutdown(cx),
            None => Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe))),
        }
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_write_vectored(cx, bufs),
            None => Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe))),
        }
    }

    fn is_write_vectored(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(AsyncWrite::is_write_vectored)
    }
}

/// Lock-free mock [`SocketControl`] for deterministic duplex tests and fuzz targets.
#[derive(Clone, Debug)]
pub struct MockSocketControl {
    peer: Option<IpAddr>,
    state: Arc<MockSocketState>,
}

#[derive(Debug, Default)]
struct MockSocketState {
    nodelay_called: AtomicBool,
    send_buffer_bytes: AtomicUsize,
    reset_called: AtomicBool,
    fail_options: AtomicBool,
}

impl MockSocketControl {
    /// Creates a mock controller advertising `peer`.
    #[must_use]
    pub fn new(peer: Option<IpAddr>) -> Self {
        Self {
            peer,
            state: Arc::new(MockSocketState::default()),
        }
    }

    /// Configures option calls (`set_nodelay`, `set_send_buffer`, `reset_on_close`) to return
    /// an I/O error so error-tolerant fallback paths can be exercised deterministically.
    #[must_use]
    pub fn with_failing_options(self) -> Self {
        self.state.fail_options.store(true, Ordering::Release);
        self
    }

    /// Whether [`SocketControl::set_nodelay`] was called.
    #[must_use]
    pub fn nodelay_called(&self) -> bool {
        self.state.nodelay_called.load(Ordering::Acquire)
    }

    /// Last byte count passed to [`SocketControl::set_send_buffer`], or `0` if never called.
    #[must_use]
    pub fn send_buffer_bytes(&self) -> usize {
        self.state.send_buffer_bytes.load(Ordering::Acquire)
    }

    /// Whether [`SocketControl::reset_on_close`] was called.
    #[must_use]
    pub fn reset_called(&self) -> bool {
        self.state.reset_called.load(Ordering::Acquire)
    }
}

impl SocketControl for MockSocketControl {
    fn peer(&self) -> Option<IpAddr> {
        self.peer
    }

    fn set_nodelay(&self) -> io::Result<()> {
        self.state.nodelay_called.store(true, Ordering::Release);
        if self.state.fail_options.load(Ordering::Acquire) {
            return Err(io::Error::other("injected set_nodelay failure"));
        }
        Ok(())
    }

    fn set_send_buffer(&self, bytes: usize) -> io::Result<()> {
        self.state.send_buffer_bytes.store(bytes, Ordering::Release);
        if self.state.fail_options.load(Ordering::Acquire) {
            return Err(io::Error::other("injected set_send_buffer failure"));
        }
        Ok(())
    }

    fn reset_on_close(&self) -> io::Result<()> {
        self.state.reset_called.store(true, Ordering::Release);
        if self.state.fail_options.load(Ordering::Acquire) {
            return Err(io::Error::other("injected reset_on_close failure"));
        }
        Ok(())
    }
}

/// Combines independent `AsyncRead` and `AsyncWrite` halves into a single bidirectional stream
/// for TLS and WebSocket handshakes.
pub struct JoinedStream<R, W> {
    read: R,
    write: W,
}

impl<R, W> JoinedStream<R, W> {
    pub fn new(read: R, write: W) -> Self {
        Self { read, write }
    }
}

impl<R: AsyncRead + Unpin, W: Unpin> AsyncRead for JoinedStream<R, W> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.read).poll_read(cx, buf)
    }
}

impl<R: Unpin, W: AsyncWrite + Unpin> AsyncWrite for JoinedStream<R, W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.write).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.write).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.write).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.write).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.write.is_write_vectored()
    }
}

/// Reader that replays a single already-read first byte before delegating directly to `inner`.
///
/// Allows both TCP and WebSocket pre-admission first-byte deadlines to work generically on any
/// `AsyncRead` (including `tokio::io::DuplexStream`) without relying on OS `MSG_PEEK`.
pub struct PrefixedRead<R> {
    first: Option<u8>,
    inner: R,
}

impl<R> PrefixedRead<R> {
    pub(crate) fn new(first: u8, inner: R) -> Self {
        Self {
            first: Some(first),
            inner,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for PrefixedRead<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(byte) = self.first {
            if buf.remaining() > 0 {
                buf.put_slice(&[byte]);
                self.first = None;
            }
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

/// Waits for the peer's very first byte on any `AsyncRead` and returns a [`PrefixedRead`] that
/// replays that byte transparently to downstream protocol readers.
pub(crate) async fn read_first_byte<R: AsyncRead + Unpin>(
    mut read: R,
) -> io::Result<PrefixedRead<R>> {
    let mut byte = [0u8; 1];
    let n = read.read(&mut byte).await?;
    if n == 0 {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    let [first] = byte;
    Ok(PrefixedRead::new(first, read))
}

/// Outcome of one [`Acceptor::accept`] step.
pub enum Accepted<R, W, C> {
    /// A newly accepted peer connection ready for pre-admission checks.
    Stream(R, W, C, IpAddr),
    /// Clean end of stream (used by finite deterministic test/fuzz acceptors).
    Closed,
}

/// Generic connection acceptor yielding split async I/O halves, socket control, and peer IP.
///
/// Implemented for `tokio::net::TcpListener` in production and for deterministic channel-backed
/// `tokio::io::duplex` acceptors in tests and fuzz targets.
pub trait Acceptor: Send + 'static {
    type Read: AsyncRead + Unpin + Send + 'static;
    type Write: AsyncWrite + Unpin + Send + 'static;
    type Control: SocketControl;

    /// Accepts the next incoming stream, or returns `Ok(Accepted::Closed)` when exhausted.
    fn accept(
        &mut self,
    ) -> impl Future<Output = io::Result<Accepted<Self::Read, Self::Write, Self::Control>>> + Send;
}

impl Acceptor for TcpListener {
    type Read = OwnedReadHalf;
    type Write = TcpWriteHalf;
    type Control = TcpSocketControl;

    async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write, Self::Control>> {
        let (tcp, peer) = TcpListener::accept(self).await?;
        let (read, write, control) = TcpSocketControl::split_tcp(tcp)?;
        Ok(Accepted::Stream(read, write, control, peer.ip()))
    }
}
