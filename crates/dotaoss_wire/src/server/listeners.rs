//! Where a server takes its connections from: TCP and optional WebSocket/TLS listeners driven
//! together on one single `tokio` runtime under an accept-loop supervisor.

use std::fmt;
use std::future::Future;
use std::io;
use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::time::Duration;

use tokio::net::TcpListener as TokioTcpListener;
use tokio::runtime::Handle;
use tokio::time::Instant;

use super::ACCEPT_RETRY;
use super::admission_deadlines::{TaskObserver, spawn_tracked};
#[cfg(any(test, feature = "test-support"))]
use crate::server::{Acceptor, HeldTime};
use crate::server::{
    AdmissionDeadlines, NetEvent, WsListener, conn::accept_tcp, pending::PendingAdmissions,
};
use crate::time::Clock;
#[cfg(any(test, feature = "test-support"))]
use crate::time::VirtualClock;

/// Fatal failure of a supervised accept loop reported to the server so it exits cleanly for
/// launcher restart instead of running silently without accepting new connections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListenerFailure {
    /// Listener name (`"tcp"` or `"ws"`).
    pub listener: &'static str,
    /// Human-readable cause (panic message, I/O error, or unexpected exit).
    pub detail: String,
}

impl fmt::Display for ListenerFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} listener failed: {}", self.listener, self.detail)
    }
}

impl std::error::Error for ListenerFailure {}

/// Normal vs unexpected return of a supervised accept loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AcceptExit {
    /// Server event channel closed or a finite test acceptor reached clean EOF.
    Shutdown,
    /// Accept loop terminated while the server was still running.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "neither loop ends so today, and one that did must not go unseen"
        )
    )]
    Unexpected,
}

/// The least time between two lines in the log about a listener that keeps failing to accept.
const ACCEPT_ERROR_LOG_INTERVAL: Duration = Duration::from_secs(10);

/// What an accept loop does about its errors.
pub(super) struct AcceptErrors {
    listener: &'static str,
    /// Failures since the last line in the log.
    unreported: u64,
    next_report: Option<Instant>,
}

impl AcceptErrors {
    pub(super) fn of(listener: &'static str) -> Self {
        Self {
            listener,
            unreported: 0,
            next_report: None,
        }
    }

    /// Rests for [`ACCEPT_RETRY`] before the next try. Gives the error back when no try can go
    /// well any more.
    pub(super) async fn retry(&mut self, error: io::Error) -> io::Result<()> {
        if is_broken_listener(&error) {
            return Err(error);
        }
        if let Some(failures) = self.report_due(Instant::now()) {
            tracing::error!(
                listener = self.listener,
                error = %error,
                failures,
                "cannot accept connections; trying again"
            );
        }
        tokio::time::sleep(ACCEPT_RETRY).await;
        Ok(())
    }

    /// Counts a failure; how many there were since the last line in the log, when one is due.
    fn report_due(&mut self, now: Instant) -> Option<u64> {
        self.unreported = self.unreported.saturating_add(1);
        if self.next_report.is_some_and(|due| now < due) {
            return None;
        }
        self.next_report = now.checked_add(ACCEPT_ERROR_LOG_INTERVAL);
        Some(std::mem::take(&mut self.unreported))
    }
}

/// Whether an error of `accept` means that the listening socket itself is of no use, so that no
/// later call can go well. Any other is about the peer that was next, or about what the host is
/// short of now (descriptors, memory, epoll watches, a network): the server must live through it,
/// as ending costs its players their match.
fn is_broken_listener(error: &io::Error) -> bool {
    // EBADF, EFAULT, EINVAL and ENOTSOCK, by Linux's numbers. Other systems have other numbers for
    // the last, and there every error is retried.
    cfg!(target_os = "linux") && matches!(error.raw_os_error(), Some(9 | 14 | 22 | 88))
}

fn panic_detail(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(msg) = payload.downcast_ref::<&str>() {
        (*msg).to_owned()
    } else if let Some(msg) = payload.downcast_ref::<String>() {
        msg.clone()
    } else {
        "accept task panicked".to_owned()
    }
}

/// Spawns `task` and supervises its [`tokio::task::JoinHandle`].
///
/// Any panic (`JoinError::is_panic`), fatal `Err(io::Error)`, or [`AcceptExit::Unexpected`] logs
/// at `tracing::error!` and sends [`NetEvent::ListenerFailed`] so the server exits cleanly for
/// restart rather than silently dropping its listener.
pub(crate) fn supervise_accept_loop<F>(
    handle: &Handle,
    observer: Option<&TaskObserver>,
    listener: &'static str,
    events: Sender<NetEvent>,
    task: F,
) where
    F: Future<Output = io::Result<AcceptExit>> + Send + 'static,
{
    let worker = handle.spawn(task);
    let _abort = spawn_tracked(handle, observer, async move {
        let failure = match worker.await {
            Ok(Ok(AcceptExit::Shutdown)) => None,
            Ok(Ok(AcceptExit::Unexpected)) => Some(ListenerFailure {
                listener,
                detail: "accept loop exited unexpectedly".to_owned(),
            }),
            Ok(Err(err)) => Some(ListenerFailure {
                listener,
                detail: err.to_string(),
            }),
            Err(join_err) if join_err.is_cancelled() => None,
            Err(join_err) => {
                let detail = if join_err.is_panic() {
                    format!("panicked: {}", panic_detail(join_err.into_panic().as_ref()))
                } else {
                    join_err.to_string()
                };
                Some(ListenerFailure { listener, detail })
            }
        };
        if let Some(failure) = failure {
            tracing::error!(
                listener = failure.listener,
                detail = %failure.detail,
                "supervised accept loop died; signaling fatal listener failure"
            );
            drop(events.send(NetEvent::ListenerFailed(failure)));
        }
    });
}

/// The listeners of one server: TCP always, and optionally a WebSocket listener on a port of
/// its own beside it.
pub struct Listeners {
    tcp: TcpListener,
    ws: Option<WsListener>,
    #[cfg(any(test, feature = "test-support"))]
    held: Option<(AdmissionDeadlines, VirtualClock)>,
}

impl From<TcpListener> for Listeners {
    fn from(tcp: TcpListener) -> Listeners {
        Listeners {
            tcp,
            ws: None,
            #[cfg(any(test, feature = "test-support"))]
            held: None,
        }
    }
}

impl Listeners {
    /// The TCP listener with a WebSocket listener beside it.
    pub fn with_websocket(tcp: TcpListener, ws: WsListener) -> Listeners {
        Listeners {
            ws: Some(ws),
            ..Listeners::from(tcp)
        }
    }

    /// Has the server behind these listeners live in `time` instead of the wall clock's.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn held_by(mut self, time: &HeldTime) -> Listeners {
        self.held = Some((time.deadlines(), time.clock()));
        self
    }

    /// The runtime for these listeners and their connections, and the clock of the server behind them.
    pub fn time(&self) -> io::Result<(AdmissionDeadlines, Clock)> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some((deadlines, clock)) = &self.held {
            return Ok((deadlines.clone(), Clock::Virtual(clock.clone())));
        }
        Ok((AdmissionDeadlines::start()?, Clock::Wall))
    }

    /// Starts accepting on every listener on `deadlines`'s single `tokio` runtime under an
    /// accept-loop supervisor; each accepted connection is handed to the server thread through
    /// `events`.
    pub fn start_with_deadlines(
        self,
        events: &Sender<NetEvent>,
        deadlines: AdmissionDeadlines,
    ) -> io::Result<()> {
        let (handle, _guard) = deadlines.runtime_handle()?;
        let observer = deadlines.task_observer();
        self.tcp.set_nonblocking(true)?;
        let tcp = {
            let _entered = handle.enter();
            TokioTcpListener::from_std(self.tcp)?
        };
        let pending = PendingAdmissions::start_with_task_clock(
            &handle,
            deadlines.task_clock(),
            observer.clone(),
        );
        if let Some(ws) = self.ws {
            ws.spawn_on(&handle, events.clone(), pending.clone(), observer.clone())?;
        }
        let events_for_tcp = events.clone();
        let tcp_observer = observer.clone();
        supervise_accept_loop(
            &handle,
            observer.as_ref(),
            "tcp",
            events.clone(),
            accept_tcp(tcp, events_for_tcp, pending, tcp_observer),
        );
        Ok(())
    }
}

/// Starts a generic TCP [`Acceptor`] (e.g. deterministic `tokio::io::duplex` streams) under the
/// production first-byte gate, pending-admission pool, and accept-loop supervisor.
#[cfg(any(test, feature = "test-support"))]
pub fn spawn_tcp_acceptor<A: Acceptor>(
    acceptor: A,
    events: Sender<NetEvent>,
    pending: PendingAdmissions,
    deadlines: &AdmissionDeadlines,
) -> io::Result<()> {
    let (handle, _guard) = deadlines.runtime_handle()?;
    let observer = deadlines.task_observer();
    supervise_accept_loop(
        &handle,
        observer.as_ref(),
        "tcp",
        events.clone(),
        accept_tcp(acceptor, events, pending, observer.clone()),
    );
    Ok(())
}

/// Starts a generic WebSocket [`Acceptor`] (plain or TLS over deterministic `tokio::io::duplex`
/// streams) under the production handshake table, deadlines, pending-admission pool, and
/// accept-loop supervisor.
#[cfg(any(test, feature = "test-support"))]
pub fn spawn_ws_acceptor<A: Acceptor>(
    acceptor: A,
    tls: Option<crate::server::Tls>,
    events: Sender<NetEvent>,
    pending: PendingAdmissions,
    deadlines: &AdmissionDeadlines,
) -> io::Result<()> {
    let (handle, _guard) = deadlines.runtime_handle()?;
    let observer = deadlines.task_observer();
    let tls_acceptor = tls.map(|tls| tls.into_acceptor());
    supervise_accept_loop(
        &handle,
        observer.as_ref(),
        "ws",
        events.clone(),
        super::ws::accept_all(
            acceptor,
            tls_acceptor,
            events,
            pending,
            observer.clone(),
            #[cfg(test)]
            None,
        ),
    );
    Ok(())
}

#[cfg(test)]
mod supervisor_tests {
    use super::*;
    use crate::server::Accepted;
    #[cfg(target_os = "linux")]
    use crate::server::SocketControl;
    use std::net::IpAddr;
    use std::sync::mpsc as std_mpsc;
    #[cfg(target_os = "linux")]
    use tokio::io::AsyncWriteExt;
    use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

    struct PanickingAcceptor;

    impl Acceptor for PanickingAcceptor {
        type Read = ReadHalf<DuplexStream>;
        type Write = WriteHalf<DuplexStream>;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write>> {
            panic!("simulated accept loop panic");
        }
    }

    /// Fails with each error in turn, then hands over its peer, then has nobody.
    #[cfg(target_os = "linux")]
    struct FailingAcceptor {
        errors: std::vec::IntoIter<io::Error>,
        peer: Option<DuplexStream>,
    }

    #[cfg(target_os = "linux")]
    impl FailingAcceptor {
        fn new(numbers: &[i32], peer: Option<DuplexStream>) -> Self {
            let errors: Vec<_> = numbers
                .iter()
                .map(|&number| io::Error::from_raw_os_error(number))
                .collect();
            Self {
                errors: errors.into_iter(),
                peer,
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl Acceptor for FailingAcceptor {
        type Read = ReadHalf<DuplexStream>;
        type Write = WriteHalf<DuplexStream>;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write>> {
            if let Some(error) = self.errors.next() {
                return Err(error);
            }
            let Some(peer) = self.peer.take() else {
                return std::future::pending().await;
            };
            let ip: IpAddr = "198.51.100.7".parse().expect("ip");
            let (read, write) = tokio::io::split(peer);
            Ok(Accepted::Stream(
                read,
                write,
                SocketControl::new(Some(ip)),
                ip,
            ))
        }
    }

    /// Errors of `accept` on Linux that a server must live through.
    #[cfg(target_os = "linux")]
    const PASSING: [(i32, &str); 19] = [
        (1, "EPERM"),
        (4, "EINTR"),
        (11, "EAGAIN"),
        (12, "ENOMEM"),
        (23, "ENFILE"),
        (24, "EMFILE"),
        (28, "ENOSPC"),
        (64, "ENONET"),
        (71, "EPROTO"),
        (92, "ENOPROTOOPT"),
        (95, "EOPNOTSUPP"),
        (100, "ENETDOWN"),
        (101, "ENETUNREACH"),
        (103, "ECONNABORTED"),
        (104, "ECONNRESET"),
        (105, "ENOBUFS"),
        (110, "ETIMEDOUT"),
        (112, "EHOSTDOWN"),
        (113, "EHOSTUNREACH"),
    ];

    /// Errors of `accept` on Linux after which no call can go well.
    #[cfg(target_os = "linux")]
    const BROKEN: [(i32, &str); 4] = [
        (9, "EBADF"),
        (14, "EFAULT"),
        (22, "EINVAL"),
        (88, "ENOTSOCK"),
    ];

    #[cfg(target_os = "linux")]
    #[test]
    fn only_the_errors_of_a_broken_listening_socket_end_an_accept_loop() {
        for (number, name) in PASSING {
            let error = io::Error::from_raw_os_error(number);
            assert!(!is_broken_listener(&error), "{name} is retried");
        }
        for (number, name) in BROKEN {
            let error = io::Error::from_raw_os_error(number);
            assert!(is_broken_listener(&error), "{name} is not retried");
        }
        assert!(
            !is_broken_listener(&io::Error::other("no number")),
            "an error the system did not give is retried"
        );
    }

    /// A full epoll watch list (`ENOSPC`, 28) and a peer gone wrong (`EPROTO`, 71) among them.
    #[cfg(target_os = "linux")]
    #[test]
    fn both_listeners_admit_the_next_peer_after_every_passing_accept_error() {
        const UPGRADE: &[u8] = b"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n\
Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";

        let numbers = PASSING.map(|(number, _)| number);
        for (listener, opening) in [("tcp", b"D".as_slice()), ("ws", UPGRADE)] {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .start_paused(true)
                .build()
                .expect("paused runtime");
            rt.block_on(async {
                let deadlines = AdmissionDeadlines::from_handle(Handle::current());
                let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
                let (tx, rx) = std_mpsc::channel();
                let (mut client, server) = tokio::io::duplex(4096);
                client.write_all(opening).await.expect("opening bytes");
                let acceptor = FailingAcceptor::new(&numbers, Some(server));
                if listener == "tcp" {
                    spawn_tcp_acceptor(acceptor, tx, pending, &deadlines).expect("spawn");
                } else {
                    spawn_ws_acceptor(acceptor, None, tx, pending, &deadlines).expect("spawn");
                }

                let rests = ACCEPT_RETRY * u32::try_from(numbers.len()).expect("few errors");
                tokio::time::sleep(rests - Duration::from_millis(1)).await;
                assert!(
                    rx.try_recv().is_err(),
                    "{listener}: the loop rests after each error"
                );
                tokio::time::sleep(Duration::from_millis(2)).await;
                match rx.try_recv() {
                    Ok(NetEvent::Connected(_)) => {}
                    Ok(NetEvent::ListenerFailed(failure)) => panic!("{failure}"),
                    _ => panic!("{listener}: the next peer was not admitted"),
                }
            });
        }
    }

    #[test]
    fn a_listener_that_keeps_failing_says_so_once_an_interval_with_the_count() {
        let mut errors = AcceptErrors::of("tcp");
        let start = Instant::now();
        assert_eq!(
            errors.report_due(start),
            Some(1),
            "the first is told at once"
        );
        let step = Duration::from_millis(1);
        for _ in 0..500 {
            assert_eq!(errors.report_due(start + step), None);
        }
        assert_eq!(
            errors.report_due(start + ACCEPT_ERROR_LOG_INTERVAL - step),
            None
        );
        assert_eq!(
            errors.report_due(start + ACCEPT_ERROR_LOG_INTERVAL),
            Some(502),
            "those since, this one included"
        );
        assert_eq!(
            errors.report_due(start + ACCEPT_ERROR_LOG_INTERVAL + step),
            None
        );
    }

    /// A listening socket that was shut down fails every `accept` with `EINVAL`.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_listening_socket_that_is_really_gone_is_reported() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let other = listener.try_clone().expect("another handle of the socket");
        let time = HeldTime::start().expect("runtime");
        let (tx, rx) = std_mpsc::channel();
        Listeners::from(listener)
            .start_with_deadlines(&tx, time.deadlines())
            .expect("listening");
        socket2::SockRef::from(&other)
            .shutdown(std::net::Shutdown::Both)
            .expect("shut down");
        match rx.recv_timeout(dotaoss_dev_features::hang_guard()) {
            Ok(NetEvent::ListenerFailed(failure)) => {
                assert_eq!(failure.listener, "tcp");
                assert!(
                    failure.detail.contains("os error 22"),
                    "unexpected detail: {}",
                    failure.detail
                );
            }
            _ => panic!("expected ListenerFailed"),
        }
    }

    struct CleanShutdownAcceptor;

    impl Acceptor for CleanShutdownAcceptor {
        type Read = ReadHalf<DuplexStream>;
        type Write = WriteHalf<DuplexStream>;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write>> {
            let _: IpAddr = "127.0.0.1".parse().expect("ip");
            Ok(Accepted::Closed)
        }
    }

    #[test]
    fn accept_loop_supervisor_reports_panic_as_fatal_listener_failure() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
            let (tx, rx) = std_mpsc::channel();
            spawn_tcp_acceptor(PanickingAcceptor, tx, pending, &deadlines).expect("spawn");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            let event = rx.try_recv().expect("supervisor must report panic");
            match event {
                NetEvent::ListenerFailed(failure) => {
                    assert_eq!(failure.listener, "tcp");
                    assert!(
                        failure.detail.contains("simulated accept loop panic"),
                        "unexpected detail: {}",
                        failure.detail
                    );
                }
                _ => panic!("expected ListenerFailed"),
            }
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn accept_loop_supervisor_reports_a_fatal_error() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
            let (tx, rx) = std_mpsc::channel();
            // EBADF: a listening socket that is not one any more.
            let acceptor = FailingAcceptor::new(&[9], None);
            spawn_tcp_acceptor(acceptor, tx, pending, &deadlines).expect("spawn");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            match rx.try_recv().expect("fatal error event") {
                NetEvent::ListenerFailed(failure) => {
                    assert_eq!(failure.listener, "tcp");
                    assert!(
                        failure.detail.contains("os error 9"),
                        "unexpected detail: {}",
                        failure.detail
                    );
                }
                _ => panic!("expected ListenerFailed"),
            }
        });
    }

    #[test]
    fn accept_loop_supervisor_reports_an_unexpected_exit() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        rt.block_on(async {
            let (tx, rx) = std_mpsc::channel();
            supervise_accept_loop(&Handle::current(), None, "ws", tx, async {
                Ok(AcceptExit::Unexpected)
            });
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            match rx.try_recv().expect("unexpected exit event") {
                NetEvent::ListenerFailed(failure) => {
                    assert_eq!(failure.listener, "ws");
                    assert!(failure.detail.contains("exited unexpectedly"));
                }
                _ => panic!("expected ListenerFailed"),
            }
        });
    }

    #[test]
    fn accept_loop_supervisor_does_not_report_failure_on_clean_shutdown() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
            let (tx, rx) = std_mpsc::channel();
            spawn_tcp_acceptor(CleanShutdownAcceptor, tx, pending, &deadlines).expect("spawn");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            assert!(
                rx.try_recv().is_err(),
                "clean shutdown must not emit ListenerFailed"
            );
        });
    }
}
