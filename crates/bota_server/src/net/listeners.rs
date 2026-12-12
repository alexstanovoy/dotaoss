//! Where a server takes its connections from.

use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::thread;

use crate::net::{
    FrameStream, MAX_PENDING_CONNECTIONS, NetEvent, conn::accept_pending,
    pending::PendingAdmissions,
};

/// The connections of one match, from listeners or a finite set of byte streams.
pub struct Listeners {
    incoming: Incoming,
    #[cfg(feature = "websocket")]
    ws: Option<crate::net::WsListener>,
}

enum Incoming {
    Tcp(TcpListener),
    Streams(Vec<Box<dyn FrameStream>>),
}

impl From<TcpListener> for Listeners {
    fn from(tcp: TcpListener) -> Listeners {
        Listeners {
            incoming: Incoming::Tcp(tcp),
            #[cfg(feature = "websocket")]
            ws: None,
        }
    }
}

impl Listeners {
    /// Feed a bounded batch through the same admission path as accepted sockets.
    /// The host consumes each stream independently until its input ends.
    pub fn in_memory(streams: Vec<Box<dyn FrameStream>>) -> std::io::Result<Self> {
        if streams.len() > MAX_PENDING_CONNECTIONS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "{} streams exceed the pending limit {MAX_PENDING_CONNECTIONS}",
                    streams.len()
                ),
            ));
        }
        Ok(Self {
            incoming: Incoming::Streams(streams),
            #[cfg(feature = "websocket")]
            ws: None,
        })
    }

    /// The TCP listener with a WebSocket listener beside it.
    #[cfg(feature = "websocket")]
    pub fn with_websocket(tcp: TcpListener, ws: crate::net::WsListener) -> Listeners {
        Listeners {
            incoming: Incoming::Tcp(tcp),
            ws: Some(ws),
        }
    }

    /// Starts accepting on every listener; each connection is handed to the
    /// server thread through `events`.
    pub fn start(self, events: &Sender<NetEvent>) -> std::io::Result<()> {
        self.start_with_deadlines(events, super::AdmissionDeadlines::start()?)
    }

    pub(crate) fn start_with_deadlines(
        self,
        events: &Sender<NetEvent>,
        deadlines: super::AdmissionDeadlines,
    ) -> std::io::Result<()> {
        let pending = PendingAdmissions::new(deadlines);
        #[cfg(feature = "websocket")]
        if let Some(ws) = self.ws {
            ws.start(events.clone(), pending.clone())?;
        }
        match self.incoming {
            Incoming::Tcp(listener) => {
                let events = events.clone();
                thread::Builder::new().spawn(move || accept_pending(listener, events, pending))?;
            }
            Incoming::Streams(streams) => {
                for stream in streams {
                    if let Some(admission) = pending.take(stream.peer()) {
                        events
                            .send(NetEvent::Connected(admission.stream(stream)))
                            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
                    }
                }
            }
        }
        Ok(())
    }
}
