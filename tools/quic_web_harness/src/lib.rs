#![forbid(unsafe_code)]
//! Real `wasm32` browser harness exercising `dotaoss_delta_stream::web` in headless Chromium
//! and headless Firefox, driven by `tools/quic_browser.py`.

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::Cell;
    use std::future::Future;
    use std::rc::Rc;
    use std::task::{Context, Waker};

    use dotaoss_delta_stream::web::{self, WebSession};
    use js_sys::futures::{JsFuture, future_to_promise, spawn_local};
    use js_sys::{Object, Promise, Reflect};
    use wasm_bindgen::prelude::{JsValue, wasm_bindgen};

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = window)]
        fn nap(ms: u32) -> Promise;
    }

    fn parse_hash(hex: &str) -> Result<[u8; 32], JsValue> {
        let bytes = hex.as_bytes();
        if bytes.len() != 64 {
            return Err(JsValue::from_str("hash must be 64 hex chars"));
        }
        let mut out = [0u8; 32];
        for (index, slot) in out.iter_mut().enumerate() {
            let start = index.saturating_mul(2);
            let pair = hex
                .get(start..start.saturating_add(2))
                .ok_or_else(|| JsValue::from_str("hash slice out of bounds"))?;
            *slot =
                u8::from_str_radix(pair, 16).map_err(|_| JsValue::from_str("invalid hex byte"))?;
        }
        Ok(out)
    }

    fn set_prop(obj: &Object, key: &str, value: JsValue) -> Result<(), JsValue> {
        let _ok = Reflect::set(obj, &JsValue::from_str(key), &value)?;
        Ok(())
    }

    #[wasm_bindgen]
    pub fn core_session(url: String, hex: String) -> Promise {
        future_to_promise(async move {
            let hash = parse_hash(&hex)?;
            let session = Rc::new(web::connect(&url, Some(hash)).await?);
            let got_dg = Rc::new(Cell::new(0u32));
            let whole_streams = Rc::new(Cell::new(0u32));

            let dg_reader = session.datagrams()?;
            let dg_count = Rc::clone(&got_dg);
            spawn_local(async move {
                while let Ok(Some(bytes)) = web::next_bytes(&dg_reader).await {
                    if bytes.len() == 1_100 {
                        let next = dg_count.get().saturating_add(1);
                        dg_count.set(next);
                        if next == 50 {
                            let _slept: Result<JsValue, JsValue> = JsFuture::from(nap(400)).await;
                        }
                    }
                }
            });

            let stream_reader = session.streams()?;
            let stream_count = Rc::clone(&whole_streams);
            spawn_local(async move {
                while let Ok(Some(one)) = web::next_stream(&stream_reader).await {
                    if let Ok(body) = web::read_to_end(&one, 1 << 20).await
                        && body.len() == 50_000
                        && body.first() == Some(&1)
                    {
                        stream_count.set(stream_count.get().saturating_add(1));
                    }
                }
            });

            let (outgoing, incoming) = session.open_bi().await?;
            web::write_bytes(&outgoing, b"DOTAOSS preamble").await?;
            let echo = web::next_bytes(&incoming).await?.unwrap_or_default();
            web::finish_outgoing(&outgoing).await?;

            let closed = session.closed().await;
            // Brief settle so already-delivered stream/datagram reader tasks drain.
            let _settled: Result<JsValue, JsValue> = JsFuture::from(nap(200)).await;

            let result = Object::new();
            set_prop(
                &result,
                "echo",
                JsValue::from_str(&String::from_utf8_lossy(&echo)),
            )?;
            set_prop(
                &result,
                "datagrams",
                JsValue::from_f64(f64::from(got_dg.get())),
            )?;
            set_prop(
                &result,
                "streams",
                JsValue::from_f64(f64::from(whole_streams.get())),
            )?;
            set_prop(
                &result,
                "close_code",
                closed
                    .code
                    .map_or(JsValue::NULL, |c| JsValue::from_f64(f64::from(c))),
            )?;
            set_prop(&result, "close_reason", JsValue::from_str(&closed.reason))?;
            set_prop(
                &result,
                "close_error",
                closed
                    .error
                    .as_deref()
                    .map_or(JsValue::NULL, JsValue::from_str),
            )?;
            Ok(result.into())
        })
    }

    #[wasm_bindgen]
    pub fn wrong_hash(url: String) -> Promise {
        future_to_promise(async move {
            match web::connect(&url, Some([0u8; 32])).await {
                Ok(_) => Ok(JsValue::from_str("CONNECTED")),
                Err(error) => Ok(JsValue::from_str(&format!("refused: {error:?}"))),
            }
        })
    }

    #[wasm_bindgen]
    pub fn drop_open_after(url: String, hex: String, hold_ms: u32) -> Promise {
        future_to_promise(async move {
            let hash = parse_hash(&hex)?;
            let session: WebSession = web::connect(&url, Some(hash)).await?;
            if hold_ms > 0 {
                let _slept: Result<JsValue, JsValue> = JsFuture::from(nap(hold_ms)).await;
            }
            drop(session);
            Ok(JsValue::from_str("dropped"))
        })
    }

    #[wasm_bindgen]
    pub fn drop_dialing(url: String, hex: String) -> Result<String, JsValue> {
        let hash = parse_hash(&hex)?;
        let mut fut = Box::pin(web::connect(&url, Some(hash)));
        let pending = fut
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending();
        drop(fut);
        Ok(format!("pending={pending}, dropped"))
    }

    #[wasm_bindgen]
    pub fn close_with_code(url: String, hex: String, code: u32, reason: String) -> Promise {
        future_to_promise(async move {
            let hash = parse_hash(&hex)?;
            let session: WebSession = web::connect(&url, Some(hash)).await?;
            session.close_with(code, &reason)?;
            drop(session);
            Ok(JsValue::from_str("closed"))
        })
    }

    #[wasm_bindgen]
    pub fn hold_until_pagehide(url: String, hex: String) -> Promise {
        future_to_promise(async move {
            let hash = parse_hash(&hex)?;
            let session: WebSession = web::connect(&url, Some(hash)).await?;
            // Intentionally keep `WebSession` (and its `PageHide` listener) alive across reload
            // so the browser's `pagehide` event closes the session cleanly.
            std::mem::forget(session);
            Ok(JsValue::from_str("open"))
        })
    }
}
