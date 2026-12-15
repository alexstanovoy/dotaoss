//! Single-runtime `tokio` driver and admission deadlines for the server transport.
//!
//! One lightweight current-thread `tokio` runtime drives all listeners, deadlines, TCP streams,
//! and WebSocket/TLS streams — zero per-connection OS threads, zero `Mutex`, zero `Condvar`.

use std::io;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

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
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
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

/// Process-wide lazy fallback runtime used ONLY when a caller spawns a live connection on an
/// unstarted [`AdmissionDeadlines::default`] (e.g. isolated unit tests). `MemoryHost` never calls
/// `Connection::spawn`, so it starts zero runtimes and zero threads.
fn fallback_runtime() -> io::Result<Arc<DriverRuntime>> {
    static FALLBACK: OnceLock<Arc<DriverRuntime>> = OnceLock::new();
    if let Some(runtime) = FALLBACK.get() {
        return Ok(Arc::clone(runtime));
    }
    let started = DriverRuntime::start()?;
    Ok(Arc::clone(FALLBACK.get_or_init(|| started)))
}

/// Handle to the server's single async I/O runtime and its admission timers.
///
/// [`Default`] starts no runtime or thread (used by deterministic in-memory `MemoryHost`).
/// [`Self::start`] launches one dedicated `dotaoss-net-io` `tokio` runtime shared by all
/// listeners, handshakes, deadlines, and connections of the server.
#[derive(Clone, Default)]
pub struct AdmissionDeadlines {
    runtime: Option<Arc<DriverRuntime>>,
    #[cfg(test)]
    test_handle: Option<Handle>,
}

impl AdmissionDeadlines {
    /// Starts a dedicated single-thread `tokio` I/O runtime for a server.
    pub fn start() -> io::Result<Self> {
        Ok(Self {
            runtime: Some(DriverRuntime::start()?),
            #[cfg(test)]
            test_handle: None,
        })
    }

    /// Attaches to a caller-managed `tokio` runtime handle (for paused-time tests).
    #[cfg(test)]
    pub(crate) fn from_handle(handle: Handle) -> Self {
        Self {
            runtime: None,
            test_handle: Some(handle),
        }
    }

    /// Returns the `tokio` runtime handle and optional owned runtime guard to keep it alive.
    pub(crate) fn runtime_handle(&self) -> io::Result<(Handle, Option<Arc<DriverRuntime>>)> {
        if let Some(runtime) = &self.runtime {
            return Ok((runtime.handle(), Some(Arc::clone(runtime))));
        }
        #[cfg(test)]
        if let Some(handle) = &self.test_handle {
            return Ok((handle.clone(), None));
        }
        if let Ok(current) = Handle::try_current() {
            return Ok((current, None));
        }
        let fallback = fallback_runtime()?;
        Ok((fallback.handle(), Some(fallback)))
    }

    /// Arms a one-shot timer on the `tokio` runtime; dropping or cancelling the returned
    /// [`AdmissionDeadline`] aborts the timer task without running `cleanup`.
    pub(crate) fn arm(
        &self,
        after: Duration,
        cleanup: impl FnOnce() + Send + 'static,
    ) -> io::Result<AdmissionDeadline> {
        let (handle, _guard) = self.runtime_handle()?;
        let task = handle.spawn(async move {
            tokio::time::sleep(after).await;
            cleanup();
        });
        Ok(AdmissionDeadline {
            abort: task.abort_handle(),
        })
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
