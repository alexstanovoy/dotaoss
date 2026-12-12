//! Where a server takes its connections from.

use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::thread;

use crate::server::{NetEvent, conn::accept_pending, pending::PendingAdmissions};

/// The listeners of one server: TCP always, and with the `websocket` feature
/// a WebSocket listener on a port of its own beside it.
pub struct Listeners {
    tcp: TcpListener,
    #[cfg(feature = "tokio")]
    ws: Option<crate::server::WsListener>,
}

impl From<TcpListener> for Listeners {
    fn from(tcp: TcpListener) -> Listeners {
        Listeners {
            tcp,
            #[cfg(feature = "tokio")]
            ws: None,
        }
    }
}

impl Listeners {
    /// The TCP listener with a WebSocket listener beside it.
    #[cfg(feature = "tokio")]
    pub fn with_websocket(tcp: TcpListener, ws: crate::server::WsListener) -> Listeners {
        Listeners { tcp, ws: Some(ws) }
    }

    /// Starts accepting on every listener; each connection is handed to the
    /// server thread through `events`.
    pub fn start(self, events: &Sender<NetEvent>) -> std::io::Result<()> {
        self.start_with_deadlines(events, super::AdmissionDeadlines::start()?)
    }

    pub fn start_with_deadlines(
        self,
        events: &Sender<NetEvent>,
        deadlines: super::AdmissionDeadlines,
    ) -> std::io::Result<()> {
        let pending = PendingAdmissions::new(deadlines);
        #[cfg(feature = "tokio")]
        if let Some(ws) = self.ws {
            ws.start(events.clone(), pending.clone())?;
        }
        let events = events.clone();
        thread::Builder::new().spawn(move || accept_pending(self.tcp, events, pending))?;
        Ok(())
    }
}
