//! Where a server takes its connections from: TCP and optional WebSocket/TLS listeners driven
//! together on one single `tokio` runtime.

use std::io;
use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::thread;

use tokio::net::TcpListener as TokioTcpListener;

use crate::server::{NetEvent, WsListener, conn::accept_tcp, pending::PendingAdmissions};

/// The listeners of one server: TCP always, and optionally a WebSocket/TLS listener on a port of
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

    /// Starts accepting on every listener on a dedicated single-thread `tokio` runtime; the
    /// runtime runs until `events` closes.
    pub fn start(self, events: &Sender<NetEvent>) -> io::Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let handle = runtime.handle().clone();
        self.tcp.set_nonblocking(true)?;
        let tcp = {
            let _entered = handle.enter();
            TokioTcpListener::from_std(self.tcp)?
        };
        let pending = PendingAdmissions::start_on(&handle);
        let ws_future = match self.ws {
            Some(ws) => Some(ws.into_accept_future(&handle, events.clone(), pending.clone())?),
            None => None,
        };
        let events = events.clone();
        thread::Builder::new()
            .name("dotaoss-listeners".into())
            .spawn(move || {
                runtime.block_on(async move {
                    if let Some(ws) = ws_future {
                        tokio::select! {
                            _ = accept_tcp(tcp, events, pending) => {}
                            _ = ws => {}
                        }
                    } else {
                        accept_tcp(tcp, events, pending).await;
                    }
                });
                runtime.shutdown_background();
            })?;
        Ok(())
    }

    /// Starts accepting on every listener on `deadlines`'s single `tokio` runtime; each accepted
    /// connection is handed to the server thread through `events`.
    pub fn start_with_deadlines(
        self,
        events: &Sender<NetEvent>,
        deadlines: super::AdmissionDeadlines,
    ) -> io::Result<()> {
        let (handle, _guard) = deadlines.runtime_handle()?;
        self.tcp.set_nonblocking(true)?;
        let tcp = {
            let _entered = handle.enter();
            TokioTcpListener::from_std(self.tcp)?
        };
        let pending = PendingAdmissions::start_on(&handle);
        if let Some(ws) = self.ws {
            ws.spawn_on(&handle, events.clone(), pending.clone())?;
        }
        let events = events.clone();
        handle.spawn(accept_tcp(tcp, events, pending));
        Ok(())
    }
}
