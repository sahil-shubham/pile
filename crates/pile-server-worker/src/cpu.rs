//! The CPU experiments' routes (`docs/research/server-cpu.md`), in a build with the `cpu`
//! feature only (which brings `phase0`), deployed only by pile-sync's `tests/worker_cpu.rs` to a
//! `pile-poc-*` Worker of its own. Each route handles a request one way and answers with a body
//! padded to `tag` bytes, so the analytics' row for it (one invocation a second, its response
//! size) says which request it was and what its CPU was.
//!
//! `POST /phase0/cpu/<variant>?tag=<bytes>[&n=<times>][&key=<hex>][&id=<upload>][&part=<n>][&etags=<a,b,…>]`
//!
//! | Variant | Does with the body | Measures |
//! |---|---|---|
//! | `nothing` | nothing (none is sent) | the Worker's fixed cost: wasm entry, headers, URL, one Ed25519 check |
//! | `auth` | nothing; asks the Durable Object for the grant, as every shipped request does | one control-plane call |
//! | `verify` | nothing; checks the signature `n` more times | Ed25519 in wasm |
//! | `json` | nothing; `n` times the `/auth` request made and read back as JSON | serde_json in wasm |
//! | `burn` | nothing; `n` SHA-256s of 64 KiB in wasm | a known amount of CPU, to see the limit enforced |
//! | `copy` | read chunk by chunk and copied into wasm memory | wasm-bindgen's copies (the gateway's `Body::bytes`) |
//! | `sha-wasm` | copied into wasm, then SHA-256 in wasm | the Worker checking the hash itself |
//! | `read-js` | read chunk by chunk in JS, not copied | the JS stream reader's cost per chunk |
//! | `buffer-js` | `request.arrayBuffer()` | buffering in the runtime |
//! | `digest-js` | piped into `crypto.DigestStream` | SHA-256 by the runtime |
//! | `put` | the stream handed to the binding's `put`, no options | the passthrough |
//! | `put-sha` | the stream handed to `put` with `If-None-Match: *` and the signed SHA-256 (`R2::put_new`) | the shipped write |
//! | `put-js` | the same `put`, made in JS | the passthrough without wasm-bindgen in the way |
//! | `put-fixed` | piped through a `FixedLengthStream` into `put` | a JS-made stream of known length |
//! | `put-buffer` | `arrayBuffer()`, then `put` | buffered in the runtime, then written |
//! | `put-wasm` | copied into wasm, then `put` as a `Uint8Array` with the SHA-256 | the worst way |
//! | `get` | none sent; the object `key` streamed back (`R2`'s `get`, as the gateway) | the read |
//! | `mp-create`, `mp-part`, `mp-complete`, `mp-abort` | an R2 multipart upload, a part a request | parts of a large file |
//! | `subrequests` | nothing; `n` fetches of `cloudflare.com/cdn-cgi/trace` | which plan: Free stops at 50 subrequests, Paid at 10,000 |
//!
//! Only a request signed by an active device of the pile is answered: its signature is checked
//! each time, and the device asked of the Durable Object once per isolate (each time for
//! `auth`), so the other variants measure the body's handling and not the control plane.
//! Objects go under `x/cpu/`, which the deploy tool's undo takes back with the rest.

use std::cell::RefCell;

use js_sys::futures::JsFuture;
use js_sys::{Array, Object, Promise, Reflect, Uint8Array};
use pile_protocol::api::{Code, TIME};
use pile_protocol::request::{self, Signed};
use pile_server::control::{Control, wire};
use pile_server::gateway::refusal;
use pile_server::registry::{Fresh, Op, Refused};
use pile_server::{Bucket as _, Head, Put, Response as PileResponse};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use worker::{Env, Result};

use crate::fetch::{DoControl, into_response};
use crate::r2::{Body, R2, if_absent, js_message};

#[wasm_bindgen(inline_js = r#"
export async function read_js(stream) {
  const reader = stream.getReader();
  let n = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return n;
    n += value.byteLength;
  }
}
export async function buffer_js(request) {
  return (await request.arrayBuffer()).byteLength;
}
export async function digest_js(stream) {
  const digest = new crypto.DigestStream("SHA-256");
  await stream.pipeTo(digest);
  return new Uint8Array(await digest.digest).length;
}
export async function put_js(bucket, key, stream, sha256) {
  const written = await bucket.put(key, stream, { onlyIf: new Headers({ "If-None-Match": "*" }), sha256 });
  return written !== null;
}
export async function put_fixed_js(bucket, key, stream, len) {
  const fixed = new FixedLengthStream(len);
  const piped = stream.pipeTo(fixed.writable);
  const written = await bucket.put(key, fixed.readable);
  await piped;
  return written !== null;
}
export async function put_buffer_js(bucket, key, request) {
  const written = await bucket.put(key, await request.arrayBuffer());
  return written !== null;
}
export async function mp_create_js(bucket, key) {
  return (await bucket.createMultipartUpload(key)).uploadId;
}
export async function mp_part_js(bucket, key, id, part, stream) {
  return (await bucket.resumeMultipartUpload(key, id).uploadPart(part, stream)).etag;
}
export async function mp_complete_js(bucket, key, id, etags) {
  const parts = etags.map((etag, i) => ({ partNumber: i + 1, etag }));
  return (await bucket.resumeMultipartUpload(key, id).complete(parts)).size;
}
export async function mp_abort_js(bucket, key, id) {
  await bucket.resumeMultipartUpload(key, id).abort();
  return true;
}
export async function subrequests_js(n) {
  let made = 0;
  try {
    for (let i = 0; i < n; i++) {
      await (await fetch("https://cloudflare.com/cdn-cgi/trace")).arrayBuffer();
      made++;
    }
    return `${made}`;
  } catch (e) {
    return `${made}: ${e.message}`;
  }
}
"#)]
extern "C" {
    fn read_js(stream: &JsValue) -> Promise;
    fn buffer_js(request: &JsValue) -> Promise;
    fn digest_js(stream: &JsValue) -> Promise;
    fn put_js(bucket: &JsValue, key: &str, stream: &JsValue, sha256: &str) -> Promise;
    fn put_fixed_js(bucket: &JsValue, key: &str, stream: &JsValue, len: f64) -> Promise;
    fn put_buffer_js(bucket: &JsValue, key: &str, request: &JsValue) -> Promise;
    fn mp_create_js(bucket: &JsValue, key: &str) -> Promise;
    fn mp_part_js(bucket: &JsValue, key: &str, id: &str, part: f64, stream: &JsValue) -> Promise;
    fn mp_complete_js(bucket: &JsValue, key: &str, id: &str, etags: &JsValue) -> Promise;
    fn mp_abort_js(bucket: &JsValue, key: &str, id: &str) -> Promise;
    fn subrequests_js(n: f64) -> Promise;
}

/// A promise the snippet's functions return, awaited.
trait Settle {
    fn settle(self) -> JsFuture;
}

impl Settle for Promise {
    fn settle(self) -> JsFuture {
        JsFuture::from(self)
    }
}

thread_local! {
    /// The device the Durable Object granted in this isolate (its key, as signed).
    static GRANTED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The answer, padded with spaces to `tag` bytes.
fn answered(status: u16, said: Value, tag: usize, now: i64) -> web_sys::Response {
    let mut text = said.to_string().into_bytes();
    if text.len() < tag {
        text.resize(tag, b' ');
    }
    into_response(PileResponse {
        status,
        headers: vec![(TIME, now.to_string()), ("Content-Type", "application/json".into())],
        body: Some(Body::Bytes(text)),
    })
}

fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').filter_map(|pair| pair.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v)
}

/// Each chunk of `stream` as the runtime gives it; the bytes read.
async fn each_chunk(stream: web_sys::ReadableStream, mut f: impl FnMut(Uint8Array)) -> std::result::Result<u64, JsValue> {
    let reader: web_sys::ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
    let mut read = 0;
    loop {
        let chunk = JsFuture::from(reader.read()).await?;
        if Reflect::get(&chunk, &"done".into())?.is_truthy() {
            return Ok(read);
        }
        let value: Uint8Array = Reflect::get(&chunk, &"value".into())?.unchecked_into();
        read += u64::from(value.length());
        f(value);
    }
}

/// The body copied into wasm memory, its length known up front.
async fn copied(stream: web_sys::ReadableStream, len: usize) -> std::result::Result<Vec<u8>, JsValue> {
    let mut out = Vec::with_capacity(len);
    each_chunk(stream, |value| {
        let start = out.len();
        out.resize(start + value.length() as usize, 0);
        value.copy_to(&mut out[start..]);
    })
    .await?;
    Ok(out)
}

pub async fn answer(env: &Env, request: &web_sys::Request, head: Head, body: Body, now: i64) -> Result<web_sys::Response> {
    let refused = |code, message: &str| into_response(refusal(&Refused::new(code, message), now));
    let signed: Signed = match request::verify(&head.method, &head.target, |name| head.header(name)) {
        Ok(signed) => signed,
        Err(_) => return Ok(refused(Code::Unsigned, "the CPU routes are for the pile's devices")),
    };
    let rest = head.target.strip_prefix("/phase0/cpu/").unwrap_or_default();
    let (variant, query) = rest.split_once('?').unwrap_or((rest, ""));
    let key_b64 = signed.key.to_b64();
    let granted = GRANTED.with(|g| g.borrow().as_deref() == Some(key_b64.as_str()));
    if variant == "auth" || !granted {
        let control = DoControl::of(env)?;
        if let Err(no) = control.auth(&signed, Op::Any, Fresh::Strict, None, None, now).await {
            return Ok(into_response(refusal(&no, now)));
        }
        GRANTED.with(|g| *g.borrow_mut() = Some(key_b64));
    }
    let tag: usize = param(query, "tag").and_then(|t| t.parse().ok()).unwrap_or(0);
    let n: u32 = param(query, "n").and_then(|t| t.parse().ok()).unwrap_or(1);
    let key = format!("x/cpu/{}", param(query, "key").unwrap_or("none"));
    let len: usize = head.header("Content-Length").and_then(|l| l.parse().ok()).unwrap_or(0);
    let bucket = R2::of(env)?;
    let bucket_js: JsValue = AsRef::<JsValue>::as_ref(&env.bucket("BUCKET")?).clone();
    let stream = match body {
        Body::Stream(stream) => Some(stream),
        Body::Bytes(_) => None,
    };
    let needs_body = || refused(Code::BadRequest, "this variant reads a body");
    let said: std::result::Result<Value, String> = match variant {
        "nothing" | "auth" => Ok(json!(0)),
        "verify" => {
            let ok = (0..n).filter(|_| request::verify(&head.method, &head.target, |name| head.header(name)).is_ok()).count();
            Ok(json!(ok))
        }
        "json" => {
            let auth = wire::Auth { signed: (&signed).into(), op: wire::OpWire::of(Op::Any), write_once: None, begin: None, now };
            let mut bytes = 0;
            for _ in 0..n {
                let text = serde_json::to_vec(&auth).expect("a wire request serializes");
                let back: wire::Auth = serde_json::from_slice(&text).expect("and reads back");
                bytes += text.len() + back.signed.key.len();
            }
            Ok(json!(bytes))
        }
        "burn" => {
            let mut block = vec![7u8; 64 << 10];
            for _ in 0..n {
                let hash = pile_protocol::sha256(&block);
                block[..32].copy_from_slice(&hash);
            }
            Ok(json!(pile_protocol::hex(&block[..4])))
        }
        "copy" => match stream {
            Some(stream) => copied(stream, len).await.map(|bytes| json!(bytes.len())).map_err(|e| js_message(&e)),
            None => return Ok(needs_body()),
        },
        "sha-wasm" => match stream {
            Some(stream) => {
                copied(stream, len).await.map(|bytes| json!(pile_protocol::hex(&pile_protocol::sha256(&bytes)))).map_err(|e| js_message(&e))
            }
            None => return Ok(needs_body()),
        },
        "read-js" | "digest-js" | "put-js" | "put-fixed" | "mp-part" if stream.is_none() => return Ok(needs_body()),
        "read-js" => read_js(stream.as_ref().unwrap()).settle().await.map(|v| json!(v.as_f64())).map_err(|e| js_message(&e)),
        "buffer-js" => buffer_js(request).settle().await.map(|v| json!(v.as_f64())).map_err(|e| js_message(&e)),
        "digest-js" => digest_js(stream.as_ref().unwrap()).settle().await.map(|v| json!(v.as_f64())).map_err(|e| js_message(&e)),
        "put" => match stream {
            Some(stream) => bucket.put(&key, stream.into(), &Object::new()).await.map(|w| json!(w.is_some())),
            None => return Ok(needs_body()),
        },
        "put-sha" => match stream {
            Some(stream) => match bucket.put_new(&key, Body::Stream(stream), len as u64, signed.content_sha256).await {
                Ok(Put::Written { .. }) => Ok(json!(true)),
                Ok(Put::Taken) => Ok(json!(false)),
                Err(e) => Err(format!("{e:?}")),
            },
            None => return Ok(needs_body()),
        },
        "put-js" => put_js(&bucket_js, &key, stream.as_ref().unwrap(), &pile_protocol::hex(&signed.content_sha256))
            .settle()
            .await
            .map(|v| json!(v.as_bool()))
            .map_err(|e| js_message(&e)),
        "put-fixed" => put_fixed_js(&bucket_js, &key, stream.as_ref().unwrap(), len as f64)
            .settle()
            .await
            .map(|v| json!(v.as_bool()))
            .map_err(|e| js_message(&e)),
        "put-buffer" => {
            put_buffer_js(&bucket_js, &key, request).settle().await.map(|v| json!(v.as_bool())).map_err(|e| js_message(&e))
        }
        "put-wasm" => match stream {
            Some(stream) => match copied(stream, len).await {
                Ok(bytes) => {
                    let options = Object::new();
                    Reflect::set(&options, &"onlyIf".into(), &if_absent()).expect("a plain object");
                    Reflect::set(&options, &"sha256".into(), &pile_protocol::hex(&signed.content_sha256).into()).expect("a plain object");
                    bucket.put(&key, Uint8Array::from(&bytes[..]).into(), &options).await.map(|w| json!(w.is_some()))
                }
                Err(e) => Err(js_message(&e)),
            },
            None => return Ok(needs_body()),
        },
        "get" => {
            return Ok(match bucket.get(&key).await {
                Ok(Some(object)) => into_response(PileResponse {
                    status: 200,
                    headers: vec![
                        (TIME, now.to_string()),
                        ("Content-Length", object.len.to_string()),
                        ("Content-Type", "application/octet-stream".into()),
                    ],
                    body: Some(object.body),
                }),
                Ok(None) => refused(Code::NotFound, "no such object"),
                Err(e) => answered(500, json!({ "error": e.to_string() }), tag, now),
            });
        }
        "mp-create" => mp_create_js(&bucket_js, &key).settle().await.map(|v| json!(v.as_string())).map_err(|e| js_message(&e)),
        "mp-part" => {
            let id = param(query, "id").unwrap_or_default();
            let part: f64 = param(query, "part").and_then(|p| p.parse().ok()).unwrap_or(1.0);
            mp_part_js(&bucket_js, &key, id, part, stream.as_ref().unwrap())
                .settle()
                .await
                .map(|v| json!(v.as_string()))
                .map_err(|e| js_message(&e))
        }
        "mp-complete" => {
            let id = param(query, "id").unwrap_or_default();
            let etags: Array = param(query, "etags").unwrap_or_default().split(',').map(JsValue::from_str).collect();
            mp_complete_js(&bucket_js, &key, id, &etags).settle().await.map(|v| json!(v.as_f64())).map_err(|e| js_message(&e))
        }
        "mp-abort" => {
            let id = param(query, "id").unwrap_or_default();
            mp_abort_js(&bucket_js, &key, id).settle().await.map(|v| json!(v.as_bool())).map_err(|e| js_message(&e))
        }
        "subrequests" => subrequests_js(f64::from(n)).settle().await.map(|v| json!(v.as_string())).map_err(|e| js_message(&e)),
        _ => return Ok(refused(Code::NotFound, "no such CPU variant")),
    };
    Ok(match said {
        Ok(got) => answered(200, json!({ "variant": variant, "got": got }), tag, now),
        Err(error) => answered(500, json!({ "variant": variant, "error": error }), tag, now),
    })
}
