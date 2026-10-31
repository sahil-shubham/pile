//! The Phase 0 suite's routes (`docs/research/sync-server.md` §9), in a build with the `phase0`
//! feature only, which only the suite deploys, to a `pile-poc-*` Worker of its own. Each goes
//! straight to the R2 binding, past the gate, so the suite can show what the bucket *itself*
//! refuses, which the gate otherwise stands in front of:
//!
//! | Route | Does | Answers |
//! |---|---|---|
//! | `PUT /phase0/bypass/<name>` | the binding's `put`, no `onlyIf`, no hash | 201 `{"etag"}`, or 409 `{"refused"}` with R2's words |
//! | `DELETE /phase0/bypass/<name>` | the binding's `delete` | 204, or 409 `{"refused"}` |
//! | `POST /phase0/race/<name>` | two `put`s with `If-None-Match: *` at once, different bytes | 200 `{"a", "b"}`: `written`, `taken` or R2's words |
//! | `GET /phase0/instance` | asks the pile's Durable Object which instance it is | 200 `{"instance"}` |
//!
//! Only a request signed by an active device of the pile is answered (one Durable Object
//! request, as for any request; `instance` asks it once more). The deploy tool refuses this
//! build onto a bucket that holds devices, and its `deploy` command never builds it.

use js_sys::{Object, Reflect, Uint8Array};
use pile_protocol::api::Code;
use pile_protocol::{names, request};
use pile_server::control::Control;
use pile_server::gateway::refusal;
use pile_server::registry::{Fresh, Op, Refused};
use pile_server::{Head, Response as PileResponse};
use wasm_bindgen::JsValue;
use worker::{Env, Result};

use crate::fetch::{DoControl, into_response};
use crate::r2::{Body, R2, if_absent};

fn json(status: u16, value: serde_json::Value, now: i64) -> web_sys::Response {
    into_response(PileResponse {
        status,
        headers: vec![(pile_protocol::api::TIME, now.to_string()), ("Content-Type", "application/json".into())],
        body: Some(Body::Bytes(value.to_string().into_bytes())),
    })
}

fn refused(code: Code, message: &str, now: i64) -> web_sys::Response {
    into_response(refusal(&Refused::new(code, message), now))
}

pub async fn answer(env: &Env, head: Head, body: Body, now: i64) -> Result<web_sys::Response> {
    let signed = match request::verify(&head.method, &head.target, |name| head.header(name)) {
        Ok(signed) => signed,
        Err(_) => return Ok(refused(Code::Unsigned, "phase 0's routes are for the pile's devices", now)),
    };
    let control = DoControl::of(env)?;
    if let Err(no) = control.auth(&signed, Op::Any, Fresh::Strict, None, None, now).await {
        return Ok(into_response(refusal(&no, now)));
    }
    let rest = head.target.strip_prefix("/phase0/").unwrap_or_default();
    if (head.method.as_str(), rest) == ("GET", "instance") {
        return Ok(json(200, serde_json::json!({ "instance": control.instance().await? }), now));
    }
    let Some((what, name)) = rest.split_once('/').filter(|(_, name)| names::valid(name)) else {
        return Ok(refused(Code::NotFound, "no such phase 0 route", now));
    };
    let bucket = R2::of(env)?;
    Ok(match (head.method.as_str(), what) {
        ("PUT", "bypass") => match bucket.put(name, body.into_js(), &Object::new()).await {
            Ok(Some(written)) => json(201, serde_json::json!({ "etag": written.etag().unwrap_or_default() }), now),
            Ok(None) => json(412, serde_json::json!({}), now),
            Err(said) => json(409, serde_json::json!({ "refused": said }), now),
        },
        ("DELETE", "bypass") => match bucket.remove(name).await {
            Ok(()) => into_response(PileResponse { status: 204, headers: vec![(pile_protocol::api::TIME, now.to_string())], body: None }),
            Err(said) => json(409, serde_json::json!({ "refused": said }), now),
        },
        ("POST", "race") => {
            let put = |bytes: &'static [u8]| {
                let options = Object::new();
                Reflect::set(&options, &"onlyIf".into(), &if_absent()).expect("a plain object");
                let value: JsValue = Uint8Array::from(bytes).into();
                let bucket = &bucket;
                async move {
                    match bucket.put(name, value, &options).await {
                        Ok(Some(_)) => "written".to_owned(),
                        Ok(None) => "taken".to_owned(),
                        Err(said) => said,
                    }
                }
            };
            let (a, b) = futures::future::join(put(b"race a"), put(b"race b")).await;
            json(200, serde_json::json!({ "a": a, "b": b }), now)
        }
        _ => refused(Code::NotFound, "no such phase 0 route", now),
    })
}
