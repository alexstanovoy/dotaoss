//! WebTransport as a browser offers it, for a page that listens.
//!
//! A page receives datagrams and unidirectional streams and opens one bidirectional control stream.
//! It never sends datagrams, so no datagram writer is opened here. Every call into the browser uses
//! `catch` so JS exceptions never abort WebAssembly. Closure is detected strictly from `closed`,
//! and a `pagehide` handler closes the session promptly on navigation or reload.

use std::cell::Cell;

use js_sys::futures::{JsFuture, spawn_local};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::{JsValue, wasm_bindgen};

/// How many datagrams the browser buffers while the page is busy. Default is one unless raised.
pub const WAITING_DATAGRAMS: u32 = 256;

#[wasm_bindgen]
extern "C" {
    /// The browser's `WebTransport` session with a server.
    #[derive(Clone)]
    #[wasm_bindgen(js_name = WebTransport)]
    pub type Session;

    #[wasm_bindgen(constructor, catch, js_class = "WebTransport")]
    fn new(url: &str, options: &JsValue) -> Result<Session, JsValue>;

    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport")]
    fn ready(this: &Session) -> Result<Promise, JsValue>;

    /// Settles when the session ends, with `closeCode` and `reason` or a transport error.
    /// Closure must be read from `closed` alone across Chromium and Firefox.
    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport")]
    pub fn closed(this: &Session) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport")]
    fn datagrams(this: &Session) -> Result<Datagrams, JsValue>;

    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport", js_name = incomingUnidirectionalStreams)]
    fn incoming_streams(this: &Session) -> Result<Readable, JsValue>;

    #[wasm_bindgen(method, catch, js_class = "WebTransport", js_name = createBidirectionalStream)]
    fn create_bidirectional_stream(this: &Session) -> Result<Promise, JsValue>;

    /// Ends the session cleanly. Without calling this on `pagehide`, Firefox can keep a departed
    /// page's session alive on the server for minutes.
    #[wasm_bindgen(method, catch, js_class = "WebTransport")]
    pub fn close(this: &Session) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch, js_class = "WebTransport", js_name = close)]
    fn close_with_info(this: &Session, info: &JsValue) -> Result<(), JsValue>;

    type Datagrams;

    #[wasm_bindgen(method, getter, catch)]
    fn readable(this: &Datagrams) -> Result<Readable, JsValue>;

    type BidirectionalStream;

    #[wasm_bindgen(method, getter, catch)]
    fn readable(this: &BidirectionalStream) -> Result<Readable, JsValue>;

    #[wasm_bindgen(method, getter, catch)]
    fn writable(this: &BidirectionalStream) -> Result<Writable, JsValue>;

    /// A readable stream of bytes, datagrams, or server-opened streams.
    pub type Readable;

    #[wasm_bindgen(method, catch, js_name = getReader)]
    fn get_reader(this: &Readable) -> Result<Incoming, JsValue>;

    /// A writable stream for the bidirectional control stream (never used for datagrams).
    pub type Writable;

    #[wasm_bindgen(method, catch, js_name = getWriter)]
    fn get_writer(this: &Writable) -> Result<Outgoing, JsValue>;

    /// Reader over a [`Readable`].
    pub type Incoming;

    #[wasm_bindgen(method, catch)]
    fn read(this: &Incoming) -> Result<Promise, JsValue>;

    /// Writer over a [`Writable`] control stream.
    pub type Outgoing;

    #[wasm_bindgen(method, catch)]
    fn write(this: &Outgoing, chunk: &Uint8Array) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn close(this: &Outgoing) -> Result<Promise, JsValue>;
}

/// Reason a browser WebTransport session ended, read strictly from `WebTransport.closed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    pub code: Option<u32>,
    pub reason: String,
    pub error: Option<String>,
}

/// RAII listener that sends `WebTransport.close()` when the browser fires `pagehide`.
pub struct PageHide {
    target: JsValue,
    listener: Closure<dyn FnMut()>,
}

impl Drop for PageHide {
    fn drop(&mut self) {
        if let Ok(remove) = Reflect::get(&self.target, &"removeEventListener".into())
            && let Ok(func) = remove.dyn_into::<Function>()
        {
            let _removed = func.call2(
                &self.target,
                &"pagehide".into(),
                self.listener.as_ref().unchecked_ref(),
            );
        }
    }
}

/// An open browser WebTransport session paired with its automatic `pagehide` goodbye listener.
///
/// Dropping a `WebSession` closes the browser session (unless already closed via [`Self::close`]
/// or [`Self::close_with`]) and removes its `pagehide` listener, preventing ghost sessions.
pub struct WebSession {
    session: Session,
    _pagehide: Option<PageHide>,
    ready: bool,
    closed: Cell<bool>,
}

impl Drop for WebSession {
    fn drop(&mut self) {
        if self.closed.get() {
            return;
        }
        if self.ready {
            let _closed = self.session.close();
            return;
        }
        // Calling `WebTransport.close()` synchronously while still connecting can race Firefox's
        // background handshake and leave a ghost session open on the server, and rejects `closed`.
        // Hand the session and its `pagehide` guard to a microtask that closes cleanly once
        // `ready` settles (or swallows the error if the handshake failed).
        let session = self.session.clone();
        let pagehide = self._pagehide.take();
        if let Ok(ready) = session.ready() {
            let closed = session.closed().ok();
            if let Some(ref promise) = closed {
                ignore_rejection(promise);
            }
            spawn_local(async move {
                let _pagehide = pagehide;
                if JsFuture::from(ready).await.is_ok() {
                    let _closed = session.close();
                } else if let Some(promise) = closed {
                    let _closed = JsFuture::from(promise).await;
                }
            });
        } else {
            let _closed = session.close();
        }
    }
}

impl WebSession {
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn datagrams(&self) -> Result<Incoming, JsValue> {
        datagrams(&self.session)
    }

    pub fn streams(&self) -> Result<Incoming, JsValue> {
        streams(&self.session)
    }

    pub async fn open_bi(&self) -> Result<(Outgoing, Incoming), JsValue> {
        open_bi(&self.session).await
    }

    pub async fn closed(&self) -> Closed {
        wait_closed(&self.session).await
    }

    pub fn close(&self) -> Result<(), JsValue> {
        let result = self.session.close();
        if result.is_ok() {
            self.closed.set(true);
        }
        result
    }

    pub fn close_with(&self, code: u32, reason: &str) -> Result<(), JsValue> {
        let result = close_with(&self.session, code, reason);
        if result.is_ok() {
            self.closed.set(true);
        }
        result
    }
}

/// Attaches a built-in no-op rejection handler so a rejected browser promise never triggers an
/// unhandled rejection event if the Rust future awaiting it is dropped early.
fn ignore_rejection(promise: &Promise) {
    if let Ok(catch_fn) = Reflect::get(promise, &"catch".into())
        && let Ok(catch_fn) = catch_fn.dyn_into::<Function>()
        && let Ok(noop) = Reflect::get(&js_sys::global(), &"Object".into())
    {
        let _handled = catch_fn.call1(promise, &noop);
    }
}

/// Opens a browser WebTransport session, raises its incoming datagram buffer to
/// [`WAITING_DATAGRAMS`] immediately after construction, registers a `pagehide` goodbye handler,
/// and awaits `ready`.
///
/// An RAII close guard is attached immediately after `new WebTransport(...)`, so early errors or
/// dropping/cancelling the returned future while dialing closes the session instead of leaving a
/// ghost session in the browser.
pub async fn connect(url: &str, certificate: Option<[u8; 32]>) -> Result<WebSession, JsValue> {
    let session = Session::new(url, &options(certificate)?)?;
    let mut web = WebSession {
        session,
        _pagehide: None,
        ready: false,
        closed: Cell::new(false),
    };
    let datagrams = web.session.datagrams()?;
    // Chromium uses `incomingMaxBufferedDatagrams`; Firefox uses `incomingHighWaterMark`.
    for name in ["incomingMaxBufferedDatagrams", "incomingHighWaterMark"] {
        let key = JsValue::from_str(name);
        if Reflect::has(&datagrams, &key)? {
            set(&datagrams, name, &WAITING_DATAGRAMS.into())?;
        }
    }
    let closed_promise = web.session.closed()?;
    ignore_rejection(&closed_promise);
    web._pagehide = close_on_pagehide(&web.session).ok();
    if let Err(error) = JsFuture::from(web.session.ready()?).await {
        web.closed.set(true);
        // Consume `closed` rejection so the browser never reports an unhandled rejection.
        let _closed = JsFuture::from(closed_promise).await;
        return Err(error);
    }
    web.ready = true;
    Ok(web)
}

/// Registers a `pagehide` listener on `globalThis` that calls `session.close()`.
pub fn close_on_pagehide(session: &Session) -> Result<PageHide, JsValue> {
    let target: JsValue = js_sys::global().into();
    let add = Reflect::get(&target, &"addEventListener".into())?
        .dyn_into::<Function>()
        .map_err(|_| JsValue::from_str("globalThis has no addEventListener"))?;
    let handle: Session = session.clone();
    let listener = Closure::<dyn FnMut()>::new(move || {
        let _closed = handle.close();
    });
    add.call2(
        &target,
        &"pagehide".into(),
        listener.as_ref().unchecked_ref(),
    )?;
    Ok(PageHide { target, listener })
}

/// Closes a session with an application close code and UTF-8 reason.
pub fn close_with(session: &Session, code: u32, reason: &str) -> Result<(), JsValue> {
    let info = Object::new();
    set(&info, "closeCode", &code.into())?;
    set(&info, "reason", &reason.into())?;
    session.close_with_info(&info.into())
}

/// Waits for the session's `closed` promise and returns the code/reason or transport error.
pub async fn wait_closed(session: &Session) -> Closed {
    let Ok(promise) = session.closed() else {
        return Closed {
            code: None,
            reason: String::new(),
            error: Some("closed getter threw".to_owned()),
        };
    };
    match JsFuture::from(promise).await {
        Ok(info) => {
            let code = Reflect::get(&info, &"closeCode".into())
                .ok()
                .and_then(|value| value.as_f64())
                .and_then(js_number_to_u32);
            let reason = Reflect::get(&info, &"reason".into())
                .ok()
                .and_then(|value| value.as_string())
                .unwrap_or_default();
            Closed {
                code,
                reason,
                error: None,
            }
        }
        Err(error) => Closed {
            code: None,
            reason: String::new(),
            error: Some(
                error
                    .as_string()
                    .or_else(|| {
                        Reflect::get(&error, &"message".into())
                            .ok()
                            .and_then(|v| v.as_string())
                    })
                    .unwrap_or_else(|| "session closed with error".to_owned()),
            ),
        },
    }
}

#[allow(
    clippy::float_arithmetic,
    reason = "JS numbers arrive as f64; convert non-negative finite integers without arithmetic"
)]
fn js_number_to_u32(value: f64) -> Option<u32> {
    if !value.is_finite() || value < 0.0 || value > f64::from(u32::MAX) {
        return None;
    }
    Some(value as u32)
}

fn options(certificate: Option<[u8; 32]>) -> Result<JsValue, JsValue> {
    let options = Object::new();
    set(&options, "congestionControl", &"low-latency".into())?;
    if let Some(hash) = certificate {
        let entry = Object::new();
        set(&entry, "algorithm", &"sha-256".into())?;
        set(&entry, "value", &Uint8Array::from(hash.as_slice()))?;
        set(&options, "serverCertificateHashes", &Array::of1(&entry))?;
    }
    Ok(options.into())
}

fn set(target: &JsValue, name: &str, value: &JsValue) -> Result<(), JsValue> {
    if Reflect::set(target, &name.into(), value)? {
        Ok(())
    } else {
        Err(JsValue::from_str("the browser refuses a setting"))
    }
}

/// Incoming datagram reader (no writer is opened; pages never send datagrams).
pub fn datagrams(session: &Session) -> Result<Incoming, JsValue> {
    session.datagrams()?.readable()?.get_reader()
}

/// Incoming server-initiated unidirectional stream reader.
pub fn streams(session: &Session) -> Result<Incoming, JsValue> {
    session.incoming_streams()?.get_reader()
}

/// Opens the bidirectional control stream and returns its writer and reader.
pub async fn open_bi(session: &Session) -> Result<(Outgoing, Incoming), JsValue> {
    let value = JsFuture::from(session.create_bidirectional_stream()?).await?;
    let stream = value.unchecked_into::<BidirectionalStream>();
    let writer = stream.writable()?.get_writer()?;
    let reader = stream.readable()?.get_reader()?;
    Ok((writer, reader))
}

/// Writes a byte slice to an [`Outgoing`] control stream.
pub async fn write_bytes(outgoing: &Outgoing, bytes: &[u8]) -> Result<(), JsValue> {
    let chunk = Uint8Array::from(bytes);
    let _: JsValue = JsFuture::from(outgoing.write(&chunk)?).await?;
    Ok(())
}

/// Finishes an [`Outgoing`] control stream cleanly.
pub async fn finish_outgoing(outgoing: &Outgoing) -> Result<(), JsValue> {
    let _: JsValue = JsFuture::from(outgoing.close()?).await?;
    Ok(())
}

async fn next(incoming: &Incoming) -> Result<Option<JsValue>, JsValue> {
    let step: JsValue = JsFuture::from(incoming.read()?).await?;
    if Reflect::get(&step, &"done".into())?.is_truthy() {
        return Ok(None);
    }
    Reflect::get(&step, &"value".into()).map(Some)
}

/// The next datagram, or the next bytes of a stream; none at its end.
pub async fn next_bytes(incoming: &Incoming) -> Result<Option<Vec<u8>>, JsValue> {
    match next(incoming).await? {
        Some(value) => Ok(Some(value.dyn_into::<Uint8Array>()?.to_vec())),
        None => Ok(None),
    }
}

/// The next stream that the server opens; none when the session is over.
pub async fn next_stream(incoming: &Incoming) -> Result<Option<Incoming>, JsValue> {
    match next(incoming).await? {
        Some(value) => value.unchecked_into::<Readable>().get_reader().map(Some),
        None => Ok(None),
    }
}

/// All of a stream, which may have at most `limit` bytes.
pub async fn read_to_end(incoming: &Incoming, limit: usize) -> Result<Vec<u8>, JsValue> {
    let mut all = Vec::new();
    while let Some(bytes) = next_bytes(incoming).await? {
        if all.len().saturating_add(bytes.len()) > limit {
            return Err(JsValue::from_str("a stream is over its limit"));
        }
        all.extend_from_slice(&bytes);
    }
    Ok(all)
}
