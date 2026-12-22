//! Single-runtime `tokio` driver and admission deadlines for the server transport.
//!
//! One lightweight current-thread `tokio` runtime drives all listeners, deadlines, TCP streams,
//! and WebSocket/TLS streams — zero per-connection OS threads, zero `Mutex`, zero `Condvar`.

use std::io;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{AbortHandle, JoinHandle};

use crate::MonoTime;
use crate::time::WallClock;

/// Monotonic clock read by async server transport tasks.
///
/// Production runtimes use [`Self::Wall`] so connection timestamps share the exact epoch of
/// `dotaoss_server`'s `Clock::Wall`; paused deterministic runtimes (`start_paused(true)`) use
/// [`Self::Tokio`] so every deadline, ping schedule, and rate-limiter window advances solely via
/// `tokio::time::advance` with zero wall-clock reads.
#[derive(Clone, Copy)]
pub(crate) enum TaskClock {
    Wall,
    #[cfg(any(test, feature = "test-support"))]
    Tokio {
        origin: tokio::time::Instant,
    },
}

impl TaskClock {
    #[inline]
    pub(crate) fn now(self) -> MonoTime {
        match self {
            Self::Wall => WallClock::now(),
            #[cfg(any(test, feature = "test-support"))]
            Self::Tokio { origin } => MonoTime::ZERO
                .saturating_add(tokio::time::Instant::now().saturating_duration_since(origin)),
        }
    }
}

/// Optional sink recording every spawned transport task's `JoinHandle<()>` so deterministic
/// tests and fuzz targets can assert zero task panics via `JoinSet` / `JoinError::is_panic`.
pub type TaskObserver = mpsc::UnboundedSender<JoinHandle<()>>;

/// Spawns `future` onto `handle`, forwarding its `JoinHandle<()>` to `observer` when attached.
pub(crate) fn spawn_tracked<F>(
    handle: &Handle,
    observer: Option<&TaskObserver>,
    future: F,
) -> AbortHandle
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let join = handle.spawn(future);
    let abort = join.abort_handle();
    if let Some(observer) = observer {
        drop(observer.send(join));
    }
    abort
}

/// Owned single-thread `tokio` runtime for one listening server instance.
///
/// Tasks spawned inside this runtime must hold only [`Handle`], never `Arc<DriverRuntime>`, so
/// dropping the server's external handles triggers a clean shutdown with no reference cycle.
pub(crate) struct DriverRuntime {
    handle: Handle,
    shutdown: Option<oneshot::Sender<()>>,
}

impl DriverRuntime {
    pub(crate) fn start() -> io::Result<Arc<Self>> {
        let runtime = Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        Self::drive(runtime, ())
    }

    /// As [`Self::start`], in time that moves only by `tokio::time::advance`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn start_held() -> io::Result<Arc<Self>> {
        let runtime = Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .start_paused(true)
            .build()?;
        // A runtime with nothing to do moves paused time on by itself, but not while a blocking call runs.
        let (release, held) = std::sync::mpsc::channel::<()>();
        drop(runtime.spawn_blocking(move || held.recv()));
        Self::drive(runtime, release)
    }

    /// Runs `runtime` on a thread of its own until the server lets go of it, then drops `kept`.
    fn drive(runtime: Runtime, kept: impl Send + 'static) -> io::Result<Arc<Self>> {
        let handle = runtime.handle().clone();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        thread::Builder::new()
            .name("dotaoss-net-io".into())
            .spawn(move || {
                runtime.block_on(async move {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "shutdown completes whether signaled explicitly or via sender drop"
                    )]
                    let _ = shutdown_rx.await;
                });
                drop(kept);
                runtime.shutdown_background();
            })?;
        Ok(Arc::new(Self {
            handle,
            shutdown: Some(shutdown_tx),
        }))
    }

    pub(crate) fn handle(&self) -> Handle {
        self.handle.clone()
    }
}

impl Drop for DriverRuntime {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "background driver thread may already have exited"
            )]
            let _ = shutdown.send(());
        }
    }
}

/// Handle to the server's single async I/O runtime and its admission timers.
///
/// [`Default`] starts no runtime or thread (used by deterministic in-memory `MemoryHost`).
/// [`Self::start`] launches one dedicated `dotaoss-net-io` `tokio` runtime shared by all
/// listeners, handshakes, deadlines, and connections of the server.
#[derive(Clone, Default)]
pub struct AdmissionDeadlines {
    runtime: Option<Arc<DriverRuntime>>,
    #[cfg(any(test, feature = "test-support"))]
    test_handle: Option<Handle>,
    #[cfg(any(test, feature = "test-support"))]
    tokio_origin: Option<tokio::time::Instant>,
    #[cfg(any(test, feature = "test-support"))]
    task_observer: Option<TaskObserver>,
}

impl AdmissionDeadlines {
    /// Starts a dedicated single-thread `tokio` I/O runtime for a server.
    pub fn start() -> io::Result<Self> {
        Ok(Self {
            runtime: Some(DriverRuntime::start()?),
            #[cfg(any(test, feature = "test-support"))]
            test_handle: None,
            #[cfg(any(test, feature = "test-support"))]
            tokio_origin: None,
            #[cfg(any(test, feature = "test-support"))]
            task_observer: None,
        })
    }

    /// As [`Self::start`], in time that stands still (see [`super::HeldTime`]).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn start_held() -> io::Result<Self> {
        let runtime = DriverRuntime::start_held()?;
        let deadlines = Self::from_handle(runtime.handle());
        Ok(Self {
            runtime: Some(runtime),
            ..deadlines
        })
    }

    /// Attaches to a caller-managed `tokio` runtime handle (for paused-time tests and duplex
    /// fuzz targets). Uses `tokio::time::Instant` so all deadlines and schedules advance strictly
    /// with `tokio::time::advance`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_handle(handle: Handle) -> Self {
        let origin = {
            let _entered = handle.enter();
            tokio::time::Instant::now()
        };
        Self {
            runtime: None,
            test_handle: Some(handle),
            tokio_origin: Some(origin),
            task_observer: None,
        }
    }

    /// Attaches a task-handle observer to collect every spawned transport task's `JoinHandle`
    /// so tests and fuzz targets can verify zero task panics.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_task_observer(mut self, observer: TaskObserver) -> Self {
        self.task_observer = Some(observer);
        self
    }

    pub(crate) fn task_clock(&self) -> TaskClock {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(origin) = self.tokio_origin {
            return TaskClock::Tokio { origin };
        }
        TaskClock::Wall
    }

    /// The time by [`Self::task_clock`], on whatever thread. Paused time can be read only inside its runtime:
    /// elsewhere tokio gives the wall clock's.
    pub(crate) fn now(&self) -> io::Result<MonoTime> {
        let (runtime, _guard) = self.runtime_handle()?;
        let _entered = runtime.enter();
        Ok(self.task_clock().now())
    }

    pub(crate) fn task_observer(&self) -> Option<TaskObserver> {
        #[cfg(any(test, feature = "test-support"))]
        {
            self.task_observer.clone()
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            None
        }
    }

    /// Returns the `tokio` runtime handle and optional owned runtime guard to keep it alive.
    pub(crate) fn runtime_handle(&self) -> io::Result<(Handle, Option<Arc<DriverRuntime>>)> {
        if let Some(runtime) = &self.runtime {
            return Ok((runtime.handle(), Some(Arc::clone(runtime))));
        }
        #[cfg(any(test, feature = "test-support"))]
        if let Some(handle) = &self.test_handle {
            return Ok((handle.clone(), None));
        }
        Err(io::Error::other(
            "AdmissionDeadlines::start() must be called before spawning live connections",
        ))
    }

    /// Arms a one-shot timer on the `tokio` runtime; dropping or cancelling the returned
    /// [`AdmissionDeadline`] aborts the timer task without running `cleanup`.
    pub(crate) fn arm(
        &self,
        after: Duration,
        cleanup: impl FnOnce() + Send + 'static,
    ) -> io::Result<AdmissionDeadline> {
        let (handle, _guard) = self.runtime_handle()?;
        let observer = self.task_observer();
        let abort = spawn_tracked(&handle, observer.as_ref(), async move {
            tokio::time::sleep(after).await;
            cleanup();
        });
        Ok(AdmissionDeadline { abort })
    }
}

/// A registered deadline, cancelled when the resource is finished or admitted.
pub(crate) struct AdmissionDeadline {
    abort: AbortHandle,
}

impl AdmissionDeadline {
    pub(crate) fn cancel(&self) {
        self.abort.abort();
    }
}

impl Drop for AdmissionDeadline {
    fn drop(&mut self) {
        self.cancel();
    }
}
