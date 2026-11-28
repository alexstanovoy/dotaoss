//! The browser's WebSocket as a [`LiveLink`]: callbacks fill a queue that
//! the app drains once a frame. One binary message is one bota frame, as on
//! every carrier. There is no dialing again here: a page that wants the
//! seat back builds a fresh link and says its `Hello` again.
//!
//! A hidden page draws no frames and so drains nothing; the [`Inbox`] folds the ticks it cannot
//! deliver, so the link stays open for as long as the server keeps the seat.

use std::cell::RefCell;
use std::rc::Rc;
use std::task::Waker;
use std::time::Duration;

use bota_proto::{
    ClientMsg, LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN, MAX_PAYLOAD_LEN, ServerMsg, Unpacker,
    encode_frame_to_vec,
};
use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{BinaryType, CloseEvent, Event, MessageEvent, Performance, WebSocket};

use crate::inbox::Inbox;
use crate::ping::PingMeter;
use crate::receipts::OrderReceipts;
use crate::ws_frame::decode;
use crate::{LinkEnd, LiveLink};

const MAX_SERVER_FRAME: usize = LEN_PREFIX + MAX_PAYLOAD_LEN;
const MAX_CLIENT_FRAME: usize = LEN_PREFIX + MAX_CLIENT_PAYLOAD_LEN;

fn decode_buffer(buffer: js_sys::ArrayBuffer) -> std::io::Result<ServerMsg> {
    let len = usize::try_from(buffer.byte_length()).unwrap_or(usize::MAX);
    if len > MAX_SERVER_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("WebSocket frame of {len} bytes exceeds {MAX_SERVER_FRAME}"),
        ));
    }
    let bytes = Uint8Array::new(&buffer).to_vec();
    decode(&bytes)
}

#[derive(Default)]
struct Shared {
    /// The connection's compressed parts, unpacked as they come.
    unpacker: Unpacker,
    inbox: Inbox,
    /// Frames sent before the socket opened.
    unopened: Vec<Vec<u8>>,
    open: bool,
    closed: bool,
    close_status: Option<u16>,
    /// The round trip, timed with probes and their echoes.
    meter: PingMeter,
    /// The orders sent and their receipts.
    receipts: OrderReceipts,
    waker: Option<Waker>,
    /// When the app last took the messages, and how long it had gone without before that.
    last_poll: Option<Duration>,
    away: Duration,
}

fn notify(shared: std::cell::RefMut<'_, Shared>) {
    let waker = shared.waker.clone();
    drop(shared);
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Monotonic time since the current window or worker's time origin.
#[expect(
    clippy::float_arithmetic,
    reason = "the browser's clock is fractional milliseconds; this only turns them into a Duration"
)]
fn now() -> Duration {
    Reflect::get(&js_sys::global(), &"performance".into())
        .ok()
        .and_then(|value| value.dyn_into::<Performance>().ok())
        .and_then(|performance| Duration::try_from_secs_f64(performance.now() / 1000.0).ok())
        .unwrap_or_default()
}

fn on_message_handler(
    shared: Rc<RefCell<Shared>>,
    socket: WebSocket,
) -> Closure<dyn FnMut(MessageEvent)> {
    Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let mut shared = shared.borrow_mut();
        let received = shared.inbox.received();
        let message = event
            .data()
            .dyn_into::<js_sys::ArrayBuffer>()
            .map_err(|_| std::io::Error::other("a text message"))
            .and_then(decode_buffer);
        let kept = message.is_ok_and(|message| shared.take(message, &socket));
        if !kept {
            shared.closed = true;
            let _ = socket.close();
        }
        if !kept || shared.inbox.received() != received {
            notify(shared);
        }
    })
}

/// A live match over a browser WebSocket (`ws://` or `wss://`).
pub struct WebSocketLink {
    socket: WebSocket,
    shared: Rc<RefCell<Shared>>,
    // Held so the callbacks live as long as the socket.
    _on_open: Closure<dyn FnMut(Event)>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
    _on_error: Closure<dyn FnMut(Event)>,
}

impl WebSocketLink {
    /// Starts connecting to `url`; messages sent meanwhile wait for the
    /// socket to open.
    pub fn connect(url: &str) -> std::io::Result<Self> {
        let socket = WebSocket::new(url).map_err(js_error)?;
        socket.set_binary_type(BinaryType::Arraybuffer);
        let shared = Rc::new(RefCell::new(Shared::default()));

        let on_open = {
            let (shared, socket) = (Rc::clone(&shared), socket.clone());
            Closure::<dyn FnMut(Event)>::new(move |_| {
                let mut shared = shared.borrow_mut();
                shared.open = true;
                for frame in std::mem::take(&mut shared.unopened) {
                    if socket.send_with_u8_array(&frame).is_err() {
                        shared.closed = true;
                    }
                }
                if shared.closed {
                    notify(shared);
                }
            })
        };
        let on_message = on_message_handler(Rc::clone(&shared), socket.clone());
        let closer = |shared: &Rc<RefCell<Shared>>| {
            let shared = Rc::clone(shared);
            move || {
                let mut shared = shared.borrow_mut();
                if !shared.closed {
                    shared.closed = true;
                    notify(shared);
                }
            }
        };
        let fail = closer(&shared);
        let on_close = {
            let shared = Rc::clone(&shared);
            Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
                let mut shared = shared.borrow_mut();
                shared.close_status = Some(event.code());
                shared.closed = true;
            })
        };
        let on_error = Closure::<dyn FnMut(Event)>::new(move |_| fail());

        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        socket.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        Ok(Self {
            socket,
            shared,
            _on_open: on_open,
            _on_message: on_message,
            _on_close: on_close,
            _on_error: on_error,
        })
    }
}

impl Shared {
    /// Takes in a message off the socket and every message it unpacks to:
    /// pings answered, the rest held for the app. False when the stream is
    /// broken or the app has fallen behind by more than the inbox can fold: the link closes.
    fn take(&mut self, message: ServerMsg, socket: &WebSocket) -> bool {
        let mut next = match self.unpacker.take(message) {
            Ok(next) => next,
            Err(_) => return false,
        };
        loop {
            let message = match next.take() {
                Some(message) => message,
                None => match self.unpacker.next_message() {
                    Ok(Some(message)) => message,
                    Ok(None) => return true,
                    Err(_) => return false,
                },
            };
            if !self.hold(message, socket) {
                return false;
            }
        }
    }

    fn hold(&mut self, message: ServerMsg, socket: &WebSocket) -> bool {
        if let ServerMsg::OrderReceived { seq, tick, .. } = message {
            self.receipts.received(seq, tick, now());
            return true;
        }
        if let ServerMsg::Echo { id } = message {
            self.meter.echoed(id, now());
            return true;
        }
        if matches!(message, ServerMsg::Ping) {
            let pong = encode_frame_to_vec(&ClientMsg::Pong).unwrap_or_default();
            return socket.send_with_u8_array(&pong).is_ok();
        }
        self.inbox.push(message).is_ok()
    }
}

fn js_error(error: wasm_bindgen::JsValue) -> std::io::Error {
    std::io::Error::other(format!("WebSocket: {error:?}"))
}

impl LiveLink for WebSocketLink {
    fn set_waker(&mut self, waker: Waker) {
        self.shared.borrow_mut().waker = Some(waker.clone());
        waker.wake();
    }

    fn poll(&mut self) -> Vec<ServerMsg> {
        let probe = self.shared.borrow_mut().meter.probe(now());
        if let Some(probe) = probe {
            // A failed send marks the link closed, which the app reports.
            let _ = self.send(&probe);
        }
        let mut shared = self.shared.borrow_mut();
        let at = now();
        if let Some(last) = shared.last_poll {
            shared.away = at.saturating_sub(last);
        }
        shared.last_poll = Some(at);
        shared.inbox.take_all()
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        let frame = encode_frame_to_vec(msg).map_err(std::io::Error::other)?;
        // Match native `socket/frames.rs`: the server closes a connection on oversize frames.
        if frame.len() > MAX_CLIENT_FRAME {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "client message of {} bytes is over the limit",
                    frame.len() - LEN_PREFIX
                ),
            ));
        }
        let mut shared = self.shared.borrow_mut();
        if let ClientMsg::Order { seq, .. } = msg {
            shared.receipts.sent(*seq, now());
        }
        if shared.closed {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "the WebSocket is closed",
            ));
        }
        if !shared.open {
            shared.unopened.push(frame);
            return Ok(());
        }
        self.socket.send_with_u8_array(&frame).map_err(|error| {
            shared.closed = true;
            js_error(error)
        })
    }

    fn is_closed(&self) -> bool {
        self.shared.borrow().closed
    }

    fn is_connecting(&self) -> bool {
        let shared = self.shared.borrow();
        !shared.open && !shared.closed
    }

    fn ending(&self) -> Option<LinkEnd> {
        self.shared
            .borrow()
            .close_status
            .map(LinkEnd::websocket_status)
    }

    fn away(&self) -> Option<Duration> {
        Some(self.shared.borrow().away)
    }

    fn ping(&self) -> Option<Duration> {
        self.shared.borrow().meter.ping()
    }

    fn pending_orders(&self) -> usize {
        self.shared.borrow().receipts.pending()
    }

    fn order_latency(&self) -> Option<Duration> {
        self.shared.borrow().receipts.smoothed()
    }
}

impl Drop for WebSocketLink {
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
        self.socket.set_onerror(None);
        let _ = self.socket.close();
    }
}
