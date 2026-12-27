//! The browser's WebSocket as a [`LiveLink`]: callbacks fill a queue that
//! the app drains once a frame. One binary message is one DotaOSS frame, as on
//! every carrier. There is no dialing again here: a page that wants the
//! seat back builds a fresh link and says its `Hello` again.
//!
//! A hidden page draws no frames and so drains nothing; the [`Inbox`] folds the ticks it cannot
//! deliver, so the link stays open for as long as the server keeps the seat.

use std::cell::RefCell;
use std::rc::Rc;
use std::task::Waker;
use std::time::Duration;

use crate::Unpacker;
use dotaoss_proto::{
    ClientMsg, LEN_PREFIX, MAX_PAYLOAD_LEN, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_preamble,
};
use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{BinaryType, CloseEvent, Event, MessageEvent, Performance, WebSocket};

use crate::client::{Conn, Delivery, decode, encode};
use crate::inbox::Inbox;
use crate::{LinkEnd, LiveLink};

const MAX_SERVER_FRAME: usize = LEN_PREFIX + MAX_PAYLOAD_LEN;

fn read_buffer(buffer: js_sys::ArrayBuffer) -> std::io::Result<Vec<u8>> {
    let len = usize::try_from(buffer.byte_length()).unwrap_or(usize::MAX);
    if len > MAX_SERVER_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("WebSocket frame of {len} bytes exceeds {MAX_SERVER_FRAME}"),
        ));
    }
    Ok(Uint8Array::new(&buffer).to_vec())
}

struct Shared {
    expected_build_id: [u8; 32],
    preamble_ok: bool,
    /// The connection's compressed parts, unpacked as they come.
    unpacker: Unpacker,
    inbox: Inbox,
    /// Frames sent before the socket opened (starts with the raw 40-byte preamble).
    unopened: Vec<Vec<u8>>,
    open: bool,
    closed: bool,
    close_status: Option<u16>,
    build_mismatch: Option<crate::BuildMismatchError>,
    controls: Conn,
    waker: Option<Waker>,
    /// When the app last took the messages, and how long it had gone without before that.
    last_poll: Option<Duration>,
    away: Duration,
}

impl Shared {
    fn new(build_id: [u8; 32]) -> Self {
        Self {
            expected_build_id: build_id,
            preamble_ok: false,
            unpacker: Unpacker::new(),
            inbox: Inbox::default(),
            unopened: vec![encode_preamble(WIRE_PREAMBLE_MAGIC, build_id).to_vec()],
            open: false,
            closed: false,
            close_status: None,
            build_mismatch: None,
            controls: Conn::default(),
            waker: None,
            last_poll: None,
            away: Duration::ZERO,
        }
    }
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
        let bytes = event
            .data()
            .dyn_into::<js_sys::ArrayBuffer>()
            .map_err(|_| std::io::Error::other("a text message"))
            .and_then(read_buffer);
        let kept = match bytes {
            Ok(bytes) if !shared.preamble_ok => {
                match crate::client::verify_server_preamble(&bytes, shared.expected_build_id) {
                    Ok(()) => {
                        shared.preamble_ok = true;
                        true
                    }
                    Err(error) => {
                        shared.build_mismatch = crate::build_mismatch(&error);
                        false
                    }
                }
            }
            Ok(bytes) => decode(&bytes).is_ok_and(|message| shared.take(message, &socket)),
            Err(_) => false,
        };
        if !kept {
            shared.closed = true;
            #[expect(
                clippy::let_underscore_must_use,
                reason = "browser WebSocket may already be closed when rejecting a bad frame"
            )]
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
    /// Starts connecting to `url`; sends the raw 40-byte build preamble on
    /// open before any queued messages, and validates the server's raw 40-byte
    /// preamble before decoding any server message.
    pub fn connect(url: &str, build_id: [u8; 32]) -> std::io::Result<Self> {
        let socket = WebSocket::new(url).map_err(js_error)?;
        socket.set_binary_type(BinaryType::Arraybuffer);
        let shared = Rc::new(RefCell::new(Shared::new(build_id)));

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
        let mut incoming = Some(message);
        loop {
            match crate::client::unpack(&mut self.unpacker, || Ok(incoming.take())) {
                Ok(Some(message)) => {
                    if !self.hold(message, socket) {
                        return false;
                    }
                }
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
    }

    fn hold(&mut self, message: ServerMsg, socket: &WebSocket) -> bool {
        match self.controls.on_message(now(), &message) {
            Delivery::Consumed => true,
            Delivery::Pong => encode(&ClientMsg::Pong)
                .is_ok_and(|frame| socket.send_with_u8_array(&frame).is_ok()),
            Delivery::Application => self.inbox.push(message).is_ok(),
        }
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
        let probe = self.shared.borrow_mut().controls.probe(now());
        if let Some(probe) = probe {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a failed probe send marks the link closed, which the app reports on poll"
            )]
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
        let frame = encode(msg)?;
        let compress = matches!(msg, ClientMsg::Hello { .. })
            .then(|| encode(&ClientMsg::Compress(dotaoss_proto::Codec::Deflate)))
            .transpose()?;
        let mut shared = self.shared.borrow_mut();
        shared.controls.sent(now(), msg);
        if shared.closed {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "the WebSocket is closed",
            ));
        }
        if !shared.open {
            shared.unopened.push(frame);
            if let Some(compress_frame) = compress {
                shared.unopened.push(compress_frame);
            }
            return Ok(());
        }
        self.socket.send_with_u8_array(&frame).map_err(|error| {
            shared.closed = true;
            js_error(error)
        })?;
        if let Some(compress_frame) = compress {
            self.socket
                .send_with_u8_array(&compress_frame)
                .map_err(|error| {
                    shared.closed = true;
                    js_error(error)
                })?;
        }
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.shared.borrow().closed
    }

    fn is_connecting(&self) -> bool {
        let shared = self.shared.borrow();
        !shared.open && !shared.closed
    }

    fn ending(&self) -> Option<LinkEnd> {
        let shared = self.shared.borrow();
        if let Some(crate::BuildMismatchError { ours, theirs }) = shared.build_mismatch {
            return Some(LinkEnd::BuildMismatch { ours, theirs });
        }
        shared.close_status.map(LinkEnd::websocket_status)
    }

    fn away(&self) -> Option<Duration> {
        Some(self.shared.borrow().away)
    }

    fn ping(&self) -> Option<Duration> {
        self.shared.borrow().controls.ping()
    }

    fn pending_orders(&self) -> usize {
        self.shared.borrow().controls.receipts().pending()
    }

    fn order_latency(&self) -> Option<Duration> {
        self.shared.borrow().controls.receipts().smoothed()
    }
}

impl Drop for WebSocketLink {
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
        self.socket.set_onerror(None);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "best-effort browser WebSocket close during Drop"
        )]
        let _ = self.socket.close();
    }
}
