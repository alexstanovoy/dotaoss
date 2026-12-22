//! What the server does to a socket besides moving bytes, and where its connections come from.
//!
//! Both listeners run the same over TCP sockets and, in tests and fuzz targets, over
//! `tokio::io::duplex` streams.

use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};

use super::SEND_BUFFER_BYTES;

/// Where a connection comes from, and whether it ends in order or with a reset.
///
/// It holds no descriptor: the write half that shares the flag carries the reset out.
#[derive(Clone, Debug)]
pub struct SocketControl {
    peer: Option<IpAddr>,
    resets: Arc<AtomicBool>,
}

impl SocketControl {
    #[must_use]
    pub fn new(peer: Option<IpAddr>) -> Self {
        Self {
            peer,
            resets: Arc::default(),
        }
    }

    /// Remote peer IP address, used for per-source admission bounds.
    #[must_use]
    pub fn peer(&self) -> Option<IpAddr> {
        self.peer
    }

    /// Has the connection end with an `RST`, and no `FIN` before it, once its halves are dropped.
    pub fn reset_on_close(&self) {
        self.resets.store(true, Ordering::Release);
    }

    /// Whether [`Self::reset_on_close`] was called.
    #[must_use]
    pub fn resets(&self) -> bool {
        self.resets.load(Ordering::Acquire)
    }
}

/// Sets the options of a connection and splits it. Its halves share the only descriptor there is.
pub(crate) fn split_tcp(tcp: TcpStream) -> (OwnedReadHalf, TcpWriteHalf, SocketControl) {
    // Either failure only costs latency: Nagle's delay, or the kernel's default buffer, with
    // which the peer lags longer before it is skipped ahead.
    if let Err(err) = tcp.set_nodelay(true) {
        tracing::warn!(error = %err, "set_nodelay(true) failed");
    }
    if let Err(err) = socket2::SockRef::from(&tcp).set_send_buffer_size(SEND_BUFFER_BYTES) {
        tracing::warn!(error = %err, bytes = SEND_BUFFER_BYTES, "set_send_buffer_size failed");
    }
    let control = SocketControl::new(tcp.peer_addr().ok().map(|addr| addr.ip()));
    let (read, write) = tcp.into_split();
    let write = TcpWriteHalf {
        inner: Some(write),
        control: control.clone(),
    };
    (read, write, control)
}

/// The half of a TCP connection that is written to, and ends it the way its [`SocketControl`]
/// says.
pub struct TcpWriteHalf {
    inner: Option<OwnedWriteHalf>,
    control: SocketControl,
}

impl Drop for TcpWriteHalf {
    fn drop(&mut self) {
        let Some(half) = self.inner.take() else {
            return;
        };
        if !self.control.resets() {
            return;
        }
        if let Err(err) = socket2::SockRef::from(half.as_ref()).set_linger(Some(Duration::ZERO))
            && !matches!(
                err.kind(),
                io::ErrorKind::NotConnected | io::ErrorKind::InvalidInput
            )
        {
            tracing::warn!(error = %err, "set_linger(0) failed during abort");
        }
        // Dropped otherwise, the half would send a FIN ahead of the reset.
        half.forget();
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
pub enum Accepted<R, W> {
    /// A newly accepted peer connection ready for pre-admission checks.
    Stream(R, W, SocketControl, IpAddr),
    /// Clean end of stream.
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        expect(
            dead_code,
            reason = "only the acceptors of tests run out of connections"
        )
    )]
    Closed,
}

/// Generic connection acceptor yielding split async I/O halves, socket control, and peer IP.
///
/// Implemented for `tokio::net::TcpListener` in production and for deterministic channel-backed
/// `tokio::io::duplex` acceptors in tests and fuzz targets.
pub trait Acceptor: Send + 'static {
    type Read: AsyncRead + Unpin + Send + 'static;
    type Write: AsyncWrite + Unpin + Send + 'static;

    /// Accepts the next incoming stream, or returns `Ok(Accepted::Closed)` when exhausted.
    fn accept(
        &mut self,
    ) -> impl Future<Output = io::Result<Accepted<Self::Read, Self::Write>>> + Send;
}

impl Acceptor for TcpListener {
    type Read = OwnedReadHalf;
    type Write = TcpWriteHalf;

    async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write>> {
        let (tcp, peer) = TcpListener::accept(self).await?;
        let (read, write, control) = split_tcp(tcp);
        Ok(Accepted::Stream(read, write, control, peer.ip()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpStream as StdTcpStream;

    /// Runs a test over real sockets.
    fn run(test: impl Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .expect("runtime");
        runtime.block_on(test);
    }

    /// A connection through the real acceptor, and its other end.
    async fn accepted() -> (OwnedReadHalf, TcpWriteHalf, SocketControl, StdTcpStream) {
        let mut listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
        let address = listener.local_addr().expect("address");
        let peer = StdTcpStream::connect(address).expect("connect");
        match Acceptor::accept(&mut listener).await.expect("accept") {
            Accepted::Stream(read, write, control, _) => (read, write, control, peer),
            Accepted::Closed => panic!("a listener never closes"),
        }
    }

    fn socket(write: &TcpWriteHalf) -> &TcpStream {
        write.inner.as_ref().expect("the half is there").as_ref()
    }

    /// A socket of this process, whichever descriptors it has. Other tests open and close theirs
    /// meanwhile, so it is told by its inode.
    #[cfg(target_os = "linux")]
    struct Inode(u64);

    #[cfg(target_os = "linux")]
    impl Inode {
        fn of(socket: &TcpStream) -> Self {
            use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
            let descriptor = format!("/proc/self/fd/{}", socket.as_raw_fd());
            Self(std::fs::metadata(descriptor).expect("socket").ino())
        }

        fn descriptors(&self) -> usize {
            let socket = format!("socket:[{}]", self.0);
            std::fs::read_dir("/proc/self/fd")
                .expect("descriptors")
                .filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
                .filter(|target| target.as_os_str() == socket.as_str())
                .count()
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_tcp_connection_takes_one_descriptor_from_its_accept_to_its_end() {
        run(async {
            let (read, write, control, _peer) = accepted().await;
            let inode = Inode::of(socket(&write));
            assert_eq!(inode.descriptors(), 1);
            let stream = crate::server::conn::GenericTcpStream::new(read, write, control);
            assert_eq!(inode.descriptors(), 1);
            drop(stream);
            assert_eq!(inode.descriptors(), 0);
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_websocket_connection_takes_one_descriptor_from_its_accept_to_its_end() {
        run(async {
            let (read, write, control, peer) = accepted().await;
            let inode = Inode::of(socket(&write));
            let peer = std::thread::spawn(|| {
                tokio_tungstenite::tungstenite::client("ws://localhost", peer).expect("upgraded")
            });
            let stream = crate::server::ws::upgrade(JoinedStream::new(read, write), control);
            let stream = stream.await.expect("upgraded");
            assert_eq!(inode.descriptors(), 1);
            drop(stream);
            assert_eq!(inode.descriptors(), 0);
            drop(peer.join().expect("peer"));
        });
    }

    #[test]
    fn an_accepted_connection_sends_at_once_and_from_a_small_buffer() {
        run(async {
            let (_read, write, control, _peer) = accepted().await;
            let socket = socket(&write);
            assert!(socket.nodelay().expect("nodelay"));
            // Linux doubles what it is asked for, for its own bookkeeping.
            let buffer = socket2::SockRef::from(socket).send_buffer_size();
            let buffer = buffer.expect("send buffer");
            assert!((SEND_BUFFER_BYTES..=2 * SEND_BUFFER_BYTES).contains(&buffer));
            assert_eq!(control.peer(), Some(IpAddr::from([127, 0, 0, 1])));
        });
    }

    #[test]
    fn a_connection_told_to_reset_does_so_once_its_halves_are_dropped() {
        run(async {
            let (read, write, control, mut peer) = accepted().await;
            control.reset_on_close();
            drop((read, write));
            peer.set_read_timeout(Some(dotaoss_dev_features::hang_guard()))
                .expect("timeout");
            let end = peer.read(&mut [0; 1]).map_err(|err| err.kind());
            assert_eq!(end, Err(io::ErrorKind::ConnectionReset));
            drop(control);
        });
    }
}
