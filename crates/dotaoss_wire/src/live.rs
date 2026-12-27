use std::task::Waker;
use std::time::Duration;

use dotaoss_proto::{ClientMsg, ServerMsg};

/// A live match link that can be polled without waiting for new messages.
pub trait LiveLink {
    /// Replace the notification target if the transport supports it. A wake tells the caller
    /// to poll for messages or observe a connection state change.
    fn set_waker(&mut self, _waker: Waker) {}

    /// Everything that arrived since the last call, without waiting.
    fn poll(&mut self) -> Vec<ServerMsg>;
    /// Sends one message upstream; a failure marks the link closed.
    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()>;
    fn is_closed(&self) -> bool;
    /// Whether the initial connection is still opening.
    fn is_connecting(&self) -> bool {
        false
    }
    /// The available reason for a closed link.
    fn ending(&self) -> Option<LinkEnd> {
        None
    }
    /// How long the app went without taking this link's messages before its latest take (a window in the
    /// background draws no frames), if the link keeps count: the likely cause of a link the server let go
    /// of unheard.
    fn away(&self) -> Option<Duration> {
        None
    }
    /// Whether the connection broke and is being made again; the app keeps
    /// going meanwhile.
    fn is_redialing(&self) -> bool {
        false
    }
    /// The smoothed round trip to the server, once measured (see
    /// [`PingMeter`](crate::PingMeter)); none for a link that does not time it.
    fn ping(&self) -> Option<Duration> {
        None
    }
    /// Orders sent that the server has not yet said it received.
    fn pending_orders(&self) -> usize {
        0
    }
    /// The smoothed time from sending an order to hearing it was received, once one was.
    fn order_latency(&self) -> Option<Duration> {
        None
    }
}

/// Why a game connection ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEnd {
    WebSocketIdle,
    WebSocketClosed(u16),
    /// Seconds the caller went without draining the link before it broke.
    WindowAway {
        secs: u32,
    },
    /// The remote peer's raw 40-byte preamble carried a different `BUILD_ID`.
    BuildMismatch {
        ours: [u8; 32],
        theirs: [u8; 32],
    },
}

#[cfg(any(all(feature = "native", not(target_arch = "wasm32")), feature = "web"))]
impl LinkEnd {
    pub fn websocket_status(code: u16) -> Self {
        if code == dotaoss_proto::WEBSOCKET_IDLE_CLOSE {
            Self::WebSocketIdle
        } else {
            Self::WebSocketClosed(code)
        }
    }
}

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
impl<B: crate::Build> LiveLink for crate::socket::Net<B> {
    fn set_waker(&mut self, waker: Waker) {
        crate::socket::Net::set_waker(self, waker);
    }

    fn poll(&mut self) -> Vec<ServerMsg> {
        crate::socket::Net::poll(self)
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        crate::transport::Transport::send(self, msg)?;
        if matches!(msg, ClientMsg::Hello { .. }) {
            crate::transport::Transport::send(
                self,
                &ClientMsg::Compress(dotaoss_proto::Codec::Deflate),
            )?;
        }
        Ok(())
    }

    fn is_closed(&self) -> bool {
        crate::socket::Net::is_closed(self)
    }

    fn ending(&self) -> Option<LinkEnd> {
        if let Some(crate::BuildMismatchError { ours, theirs }) = self.build_mismatch() {
            return Some(LinkEnd::BuildMismatch { ours, theirs });
        }
        self.websocket_close_status().map(LinkEnd::websocket_status)
    }

    fn is_redialing(&self) -> bool {
        crate::socket::Net::is_redialing(self)
    }

    fn ping(&self) -> Option<Duration> {
        crate::socket::Net::ping(self)
    }

    fn pending_orders(&self) -> usize {
        crate::socket::Net::pending_orders(self)
    }

    fn order_latency(&self) -> Option<Duration> {
        crate::socket::Net::order_latency(self)
    }
}
