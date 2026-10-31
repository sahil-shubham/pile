//! The bucket, as the Worker's R2 binding (`BUCKET`): no key exists for it anywhere, and the
//! bytes of an object go from the request to R2 (and from R2 to the response) as JavaScript
//! streams, never copied into wasm.
//!
//! A write-once write is one `put` with `onlyIf` holding `If-None-Match: *` and the SHA-256
//! the device signed: R2 refuses the write if the name is taken (answering `null`) or if the
//! bytes aren't the ones signed, so the Worker spends no CPU hashing 32 MiB. workers-rs's
//! `Conditional` has no If-None-Match, and the binding documents that `onlyIf` may be "a
//! Headers object containing conditional headers"
//! (<https://developers.cloudflare.com/r2/api/workers/workers-api-reference/>), so this calls
//! the binding's `put` itself.

use std::io;

use js_sys::futures::JsFuture;
use js_sys::{Object, Reflect, Uint8Array};
use pile_server::{Listed, Object as Stored, Page, Put, PutError};
use wasm_bindgen::{JsCast, JsValue};
use worker::Env;
use worker_sys::{R2Bucket, R2Object, R2ObjectBody, R2Objects};

/// A body as the Worker has it: a request's or an object's stream, passed along untouched, or a
/// few bytes of JSON the server made.
pub enum Body {
    Stream(web_sys::ReadableStream),
    Bytes(Vec<u8>),
}

impl Body {
    /// What the runtime takes as a body (a `put`'s value, a response's).
    pub fn into_js(self) -> JsValue {
        match self {
            Body::Stream(stream) => stream.into(),
            Body::Bytes(bytes) => Uint8Array::from(&bytes[..]).into(),
        }
    }
}

impl pile_server::Body for Body {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        Body::Bytes(bytes)
    }

    async fn bytes(self, limit: usize) -> io::Result<Vec<u8>> {
        match self {
            Body::Bytes(bytes) if bytes.len() > limit => Err(io::Error::other("too large")),
            Body::Bytes(bytes) => Ok(bytes),
            Body::Stream(stream) => read_stream(stream, limit).await,
        }
    }
}

/// A stream's bytes, read a chunk at a time so a body past `limit` is cancelled as soon as it
/// is, never held whole.
async fn read_stream(stream: web_sys::ReadableStream, limit: usize) -> io::Result<Vec<u8>> {
    let reader: web_sys::ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
    let mut out = Vec::new();
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(js_error)?;
        if Reflect::get(&chunk, &"done".into()).map_err(js_error)?.is_truthy() {
            return Ok(out);
        }
        let value: Uint8Array = Reflect::get(&chunk, &"value".into()).map_err(js_error)?.unchecked_into();
        if out.len() + value.length() as usize > limit {
            let _ = reader.cancel();
            return Err(io::Error::other("too large"));
        }
        let start = out.len();
        out.resize(start + value.length() as usize, 0);
        value.copy_to(&mut out[start..]);
    }
}

/// What a JavaScript error says.
pub fn js_message(e: &JsValue) -> String {
    if let Some(error) = e.dyn_ref::<js_sys::Error>() {
        return String::from(error.message());
    }
    e.as_string().unwrap_or_else(|| format!("{e:?}"))
}

fn js_error(e: JsValue) -> io::Error {
    io::Error::other(js_message(&e))
}

fn set(object: &Object, key: &str, value: impl Into<JsValue>) {
    Reflect::set(object, &key.into(), &value.into()).expect("setting a property of a plain object");
}

/// The `onlyIf` of a write-once write.
pub fn if_absent() -> web_sys::Headers {
    let headers = web_sys::Headers::new().expect("Headers");
    headers.append("If-None-Match", "*").expect("a plain header");
    headers
}

/// The `BUCKET` binding.
pub struct R2 {
    bucket: R2Bucket,
}

impl R2 {
    pub fn of(env: &Env) -> worker::Result<R2> {
        let bucket = env.bucket("BUCKET")?;
        Ok(R2 { bucket: AsRef::<JsValue>::as_ref(&bucket).clone().unchecked_into() })
    }

    /// The binding's `put` as it is, with `options` (`onlyIf`, `sha256`): the object written,
    /// or `None` when a condition refused it; R2's own words if it refused otherwise. The
    /// Phase 0 suite calls it past the gate, to show what the bucket itself refuses.
    pub async fn put(&self, name: &str, value: JsValue, options: &Object) -> Result<Option<R2Object>, String> {
        let promise = self.bucket.put(name.to_owned(), value, options.into()).map_err(|e| js_message(&e))?;
        let written = JsFuture::from(promise).await.map_err(|e| js_message(&e))?;
        Ok((!written.is_null() && !written.is_undefined()).then(|| written.unchecked_into()))
    }

    /// The binding's `delete`, R2's own words if it refused.
    pub async fn remove(&self, name: &str) -> Result<(), String> {
        let promise = self.bucket.delete(name.to_owned()).map_err(|e| js_message(&e))?;
        JsFuture::from(promise).await.map(drop).map_err(|e| js_message(&e))
    }
}

/// R2's answer to a `sha256` that isn't the bytes': "The SHA-256 checksum you specified did
/// not match what we received" (error 10037), as miniflare's R2, which copies R2's errors,
/// words it; the Phase 0 suite's write of wrong bytes checks the real binding says the same.
fn is_checksum_mismatch(said: &str) -> bool {
    let said = said.to_ascii_lowercase();
    said.contains("checksum") || said.contains("sha-256") || said.contains("sha256") || said.contains("baddigest")
}

impl pile_server::Bucket for R2 {
    type Body = Body;

    fn kind(&self) -> &'static str {
        "r2"
    }

    async fn get(&self, name: &str) -> io::Result<Option<Stored<Body>>> {
        let promise = self.bucket.get(name.to_owned(), JsValue::UNDEFINED).map_err(js_error)?;
        let found = JsFuture::from(promise).await.map_err(js_error)?;
        if found.is_null() || found.is_undefined() {
            return Ok(None);
        }
        let object: R2ObjectBody = found.unchecked_into();
        Ok(Some(Stored {
            body: Body::Stream(object.body().map_err(js_error)?),
            len: object.size().map_err(js_error)? as u64,
            etag: object.etag().map_err(js_error)?,
        }))
    }

    async fn put_new(&self, name: &str, body: Body, _len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        let options = Object::new();
        set(&options, "onlyIf", if_absent());
        set(&options, "sha256", pile_protocol::hex(&sha256));
        match self.put(name, body.into_js(), &options).await {
            Ok(Some(written)) => Ok(Put::Written { etag: written.etag().map_err(js_error)? }),
            Ok(None) => Ok(Put::Taken),
            Err(said) if is_checksum_mismatch(&said) => Err(PutError::Mismatch),
            Err(said) => Err(PutError::Io(io::Error::other(said))),
        }
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        let options = Object::new();
        set(&options, "prefix", prefix);
        set(&options, "limit", limit as u32);
        if let Some(after) = after {
            set(&options, "startAfter", after);
        }
        let promise = self.bucket.list(options.into()).map_err(js_error)?;
        let listed: R2Objects = JsFuture::from(promise).await.map_err(js_error)?.unchecked_into();
        // R2's listing says each object's size; no body is read for it.
        let names = listed
            .objects()
            .map_err(js_error)?
            .iter()
            .map(|o| {
                Ok(Listed { name: o.key().map_err(js_error)?, etag: o.etag().map_err(js_error)?, size: o.size().map_err(js_error)? as u64 })
            })
            .collect::<io::Result<Vec<_>>>()?;
        let next = if listed.truncated().map_err(js_error)? { names.last().map(|l| l.name.clone()) } else { None };
        Ok(Page { names, next })
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        self.remove(name).await.map_err(io::Error::other)
    }

    /// The binding's `head`: the object's metadata, no body.
    async fn exists(&self, name: &str) -> io::Result<bool> {
        let promise = self.bucket.head(name.to_owned()).map_err(js_error)?;
        let found = JsFuture::from(promise).await.map_err(js_error)?;
        Ok(!found.is_null() && !found.is_undefined())
    }
}
