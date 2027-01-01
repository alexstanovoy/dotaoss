//! WebTransport as a browser offers it, for a page that listens.
//!
//! A page gets datagrams and streams and sends nothing but its control stream, so there is no writer for datagrams here. Every call
//! into the browser may throw, and none of them can end the program.

use js_sys::futures::JsFuture;
use js_sys::{Array, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::{JsValue, wasm_bindgen};

/// How many datagrams the browser keeps while the page does something else. It keeps one unless it is asked.
pub const WAITING_DATAGRAMS: u32 = 256;

#[wasm_bindgen]
extern "C" {
    /// The browser's session with a server.
    #[wasm_bindgen(js_name = WebTransport)]
    pub type Session;

    #[wasm_bindgen(constructor, catch, js_class = "WebTransport")]
    fn new(url: &str, options: &JsValue) -> Result<Session, JsValue>;

    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport")]
    fn ready(this: &Session) -> Result<Promise, JsValue>;

    /// Settles when the session is over, with the code and the reason. Nothing else tells its end in every browser.
    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport")]
    pub fn closed(this: &Session) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport")]
    fn datagrams(this: &Session) -> Result<Datagrams, JsValue>;

    #[wasm_bindgen(method, getter, catch, js_class = "WebTransport", js_name = incomingUnidirectionalStreams)]
    fn incoming_streams(this: &Session) -> Result<Readable, JsValue>;

    /// Ends the session. The server of a page that goes without this may not notice for minutes.
    #[wasm_bindgen(method, catch, js_class = "WebTransport")]
    pub fn close(this: &Session) -> Result<(), JsValue>;

    type Datagrams;

    #[wasm_bindgen(method, getter, catch)]
    fn readable(this: &Datagrams) -> Result<Readable, JsValue>;

    /// A stream of the browser: of bytes, of datagrams or of streams.
    pub type Readable;

    #[wasm_bindgen(method, catch, js_name = getReader)]
    fn get_reader(this: &Readable) -> Result<Incoming, JsValue>;

    /// Hands out what comes on a [`Readable`].
    pub type Incoming;

    #[wasm_bindgen(method, catch)]
    fn read(this: &Incoming) -> Result<Promise, JsValue>;
}

/// Opens a session, and waits until it stands. A certificate that no authority signed is named by its SHA-256.
pub async fn connect(url: &str, certificate: Option<[u8; 32]>) -> Result<Session, JsValue> {
    let session = Session::new(url, &options(certificate)?)?;
    let datagrams = session.datagrams()?;
    // Chromium knows the first name, Firefox the second.
    for name in ["incomingMaxBufferedDatagrams", "incomingHighWaterMark"] {
        set(&datagrams, name, &WAITING_DATAGRAMS.into())?;
    }
    JsFuture::from(session.ready()?).await?;
    Ok(session)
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

/// The datagrams of a session.
pub fn datagrams(session: &Session) -> Result<Incoming, JsValue> {
    session.datagrams()?.readable()?.get_reader()
}

/// The streams that the server opens in a session.
pub fn streams(session: &Session) -> Result<Incoming, JsValue> {
    session.incoming_streams()?.get_reader()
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
