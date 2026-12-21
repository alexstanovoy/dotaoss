//! Where a server takes its connections from: TCP and optional WebSocket/TLS listeners driven
//! together on one single `tokio` runtime under an accept-loop supervisor.

use std::fmt;
use std::future::Future;
use std::io;
use std::net::TcpListener;
use std::sync::mpsc::Sender;

use tokio::net::TcpListener as TokioTcpListener;
use tokio::runtime::Handle;

use super::admission_deadlines::{TaskObserver, spawn_tracked};
#[cfg(any(test, feature = "test-support"))]
use crate::server::Acceptor;
use crate::server::{
    AdmissionDeadlines, NetEvent, WsListener, conn::accept_tcp, pending::PendingAdmissions,
};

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
pub enum AcceptExit {
    /// Server event channel closed or a finite test acceptor reached clean EOF.
    Shutdown,
    /// Accept loop terminated while the server was still running.
    Unexpected,
}

/// Whether an accept error is transient (retry after [`super::ACCEPT_RETRY`]) versus fatal.
pub(crate) fn is_transient_accept_error(err: &io::Error) -> bool {
    if matches!(
        err.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::TimedOut
    ) {
        return true;
    }
    // Linux/POSIX transient resource-exhaustion errnos (EMFILE, ENFILE, ENOBUFS, ENOMEM, EPERM).
    matches!(err.raw_os_error(), Some(1 | 12 | 23 | 24 | 105))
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
}

impl From<TcpListener> for Listeners {
    fn from(tcp: TcpListener) -> Listeners {
        Listeners { tcp, ws: None }
    }
}

impl Listeners {
    /// The TCP listener with a WebSocket listener beside it.
    pub fn with_websocket(tcp: TcpListener, ws: WsListener) -> Listeners {
        Listeners { tcp, ws: Some(ws) }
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
    use crate::server::{Accepted, MockSocketControl};
    use std::net::IpAddr;
    use std::sync::mpsc as std_mpsc;
    use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

    struct PanickingAcceptor;

    impl Acceptor for PanickingAcceptor {
        type Read = ReadHalf<DuplexStream>;
        type Write = WriteHalf<DuplexStream>;
        type Control = MockSocketControl;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write, Self::Control>> {
            panic!("simulated accept loop panic");
        }
    }

    struct FatalErrorAcceptor;

    impl Acceptor for FatalErrorAcceptor {
        type Read = ReadHalf<DuplexStream>;
        type Write = WriteHalf<DuplexStream>;
        type Control = MockSocketControl;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write, Self::Control>> {
            Err(io::Error::other("simulated fatal listener error"))
        }
    }

    struct CleanShutdownAcceptor;

    impl Acceptor for CleanShutdownAcceptor {
        type Read = ReadHalf<DuplexStream>;
        type Write = WriteHalf<DuplexStream>;
        type Control = MockSocketControl;

        async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write, Self::Control>> {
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

    #[test]
    fn accept_loop_supervisor_reports_fatal_error_and_unexpected_exit() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        rt.block_on(async {
            let deadlines = AdmissionDeadlines::from_handle(Handle::current());
            let pending = PendingAdmissions::start_with_deadlines(&deadlines).expect("pending");
            let (tx, rx) = std_mpsc::channel();
            spawn_tcp_acceptor(FatalErrorAcceptor, tx.clone(), pending, &deadlines).expect("spawn");
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            match rx.try_recv().expect("fatal error event") {
                NetEvent::ListenerFailed(failure) => {
                    assert_eq!(failure.listener, "tcp");
                    assert!(failure.detail.contains("simulated fatal listener error"));
                }
                _ => panic!("expected ListenerFailed"),
            }

            // Direct Unexpected exit also signals ListenerFailed.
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
