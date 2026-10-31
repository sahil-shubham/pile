//! The Worker's `fetch`: every request but the doorbell's goes to `pile_server::Gateway`, over
//! the R2 binding and the pile's Durable Object (`DoControl`). The doorbell's (`GET
//! /v1/events`) is checked by the gateway the same way, then handed to the object, whose
//! socket the device keeps.
//!
//! Each signed request asks the object once (its device's grant, `/auth`, which also begins a
//! manifest's change, stored as pending before it answers; or the control request itself,
//! `/call`); a manifest written or removed asks once more after the bucket's part
//! (`/manifests`). On the free plan's 100,000 Durable Object requests a day, that's about as
//! many Worker requests. A shared page's reader (`GET /p/…`) never asks the object: only the
//! bucket.

use js_sys::Uint8Array;
use pile_protocol::api::{Code, Gen};
use pile_protocol::device::DeviceId;
use pile_protocol::request::Signed;
use pile_server::control::{Call, Change, Control, Grant, wire};
use pile_server::gateway::{Route, refusal, route};
use pile_server::registry::{Fresh, Op, Refused};
use pile_server::{Gateway, Head, Request as PileRequest, Response as PileResponse};
use serde::Serialize;
use worker::{Context, Env, Method, RequestInit, Result, Stub, event};

use crate::r2::{Body, R2};

/// The server's clock, in Unix seconds.
pub fn now() -> i64 {
    (worker::Date::now().as_millis() / 1000) as i64
}

#[event(fetch)]
async fn fetch(request: web_sys::Request, env: Env, _ctx: Context) -> Result<web_sys::Response> {
    let now = now();
    let url = web_sys::Url::new(&request.url())?;
    let target = format!("{}{}", url.pathname(), url.search());
    let headers: Vec<(String, String)> = worker::Headers(request.headers()).entries().collect();
    let head = Head { method: request.method(), target, headers };
    let body = match request.body() {
        Some(stream) => Body::Stream(stream),
        None => Body::Bytes(Vec::new()),
    };
    #[cfg(feature = "cpu")]
    if head.target.starts_with("/phase0/cpu/") {
        return crate::cpu::answer(&env, &request, head, body, now).await;
    }
    #[cfg(feature = "phase0")]
    if head.target.starts_with("/phase0/") {
        return crate::phase0::answer(&env, head, body, now).await;
    }
    let gateway = Gateway {
        bucket: R2::of(&env)?,
        control: DoControl::of(&env)?,
        build: env!("CARGO_PKG_VERSION"),
        bundle: env.var("PILE_BUNDLE").ok().map(|v| v.to_string()),
    };
    if route(&head.method, &head.target) == Some(Route::Events) {
        return events(&gateway, &request, &head, now).await;
    }
    let Head { method, target, headers } = head;
    Ok(into_response(gateway.handle(PileRequest { method, target, headers, body }, now).await))
}

/// The doorbell: the request checked as any other (signed, by an active device, no body), then
/// the upgrade handed to the pile's object with the device it's for. The object's answer (101,
/// with the socket) is the Worker's.
async fn events(
    gateway: &Gateway<R2, DoControl>,
    request: &web_sys::Request,
    head: &Head,
    now: i64,
) -> Result<web_sys::Response> {
    let grant = match gateway.events(head, now).await {
        Ok(grant) => grant,
        Err(refused) => return Ok(into_response(refused)),
    };
    if !head.header("Upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket")) {
        let refused = Refused::new(Code::BadRequest, "the doorbell is a WebSocket: ask with Upgrade: websocket");
        return Ok(into_response(refusal(&refused, now)));
    }
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_headers(&request.headers());
    let upgrade = web_sys::Request::new_with_str_and_init(&format!("https://doorbell/events?device={}", grant.device), &init)?;
    let answer = gateway.control.stub.fetch_with_request(upgrade.into()).await?;
    Ok(answer.into())
}

/// The gateway's answer as the runtime takes it: a stream passed along, bytes copied once.
pub fn into_response(response: PileResponse<Body>) -> web_sys::Response {
    let headers = web_sys::Headers::new().expect("Headers");
    for (name, value) in &response.headers {
        headers.append(name, value).expect("the gateway's headers are plain");
    }
    let init = web_sys::ResponseInit::new();
    init.set_status(response.status);
    init.set_headers(&headers);
    match response.body {
        None => web_sys::Response::new_with_opt_str_and_init(None, &init),
        Some(Body::Stream(stream)) => web_sys::Response::new_with_opt_readable_stream_and_init(Some(&stream), &init),
        Some(Body::Bytes(bytes)) => {
            web_sys::Response::new_with_opt_buffer_source_and_init(Some(&Uint8Array::from(&bytes[..])), &init)
        }
    }
    .expect("a response the gateway made")
}

/// The control plane, in the pile's Durable Object: each call one small JSON request
/// (`pile_server::control::wire`).
pub struct DoControl {
    stub: Stub,
}

fn unavailable(e: impl std::fmt::Display) -> Refused {
    Refused::new(Code::Unavailable, format!("the device list didn't answer: {e}"))
}

impl DoControl {
    /// The one object of this pile's.
    pub fn of(env: &Env) -> Result<DoControl> {
        Ok(DoControl { stub: env.durable_object("DOORBELL")?.id_from_name("pile")?.get_stub()? })
    }

    async fn ask(&self, path: &str, body: &impl Serialize) -> std::result::Result<(u16, Vec<u8>), Refused> {
        let json = serde_json::to_vec(body).expect("a wire request serializes");
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_body(Some(Uint8Array::from(&json[..]).into()));
        let request = worker::Request::new_with_init(&format!("https://doorbell{path}"), &init).map_err(unavailable)?;
        let mut response = self.stub.fetch_with_request(request).await.map_err(unavailable)?;
        let bytes = response.bytes().await.map_err(unavailable)?;
        if response.status_code() != 200 {
            return Err(unavailable(String::from_utf8_lossy(&bytes)));
        }
        let answer: wire::Answer = serde_json::from_slice(&bytes).map_err(unavailable)?;
        answer.result()
    }

    /// Which instance of the object answers (the `phase0` build's `/instance`).
    #[cfg(feature = "phase0")]
    pub async fn instance(&self) -> Result<String> {
        self.stub.fetch_with_str("https://doorbell/instance").await?.text().await
    }
}

impl Control for DoControl {
    /// Answered once the object has stored the nonce it kept, and the change `begin` makes as
    /// pending: one it doesn't hear the end of is finished on its own once the bucket shows it
    /// done, so no listing is taken as current meanwhile. A `look` at the bucket's `m/`, when
    /// due, is the object's own listing, inside this one call.
    async fn auth(
        &self,
        signed: &Signed,
        op: Op<'_>,
        fresh: Fresh,
        begin: Option<(&str, Change)>,
        look: Option<Gen>,
        now: i64,
    ) -> std::result::Result<Grant, Refused> {
        let auth = wire::Auth {
            signed: signed.into(),
            op: wire::OpWire::of(op),
            write_once: match fresh {
                Fresh::WriteOnce { len } => Some(len),
                Fresh::Strict => None,
            },
            begin: begin.map(|(name, change)| wire::Begin { name: name.to_owned(), change }),
            look: look.map(|g| g.to_string()),
            now,
        };
        let (_, body) = self.ask("/auth", &auth).await?;
        let granted: wire::Granted = serde_json::from_slice(&body).map_err(unavailable)?;
        match (DeviceId::parse(&granted.device), Gen::parse(&granted.generation)) {
            (Some(device), Some(generation)) => Ok(Grant { device, generation, pending: granted.pending }),
            _ => Err(unavailable("a grant that doesn't read")),
        }
    }

    /// The generation after a manifest written or removed; `None` if the object didn't say
    /// (the change stays pending there until the bucket shows it done).
    async fn manifests_changed(&self, by: DeviceId, name: &str, written: Option<&str>, now: i64) -> Option<Gen> {
        let changed = wire::Changed { by: by.to_string(), name: name.to_owned(), written: written.map(str::to_owned), now };
        let (_, body) = self.ask("/manifests", &changed).await.ok()?;
        let text: String = serde_json::from_slice(&body).ok()?;
        Gen::parse(&text)
    }

    async fn call(&self, call: &Call, signed: &Signed, body: &[u8], now: i64) -> std::result::Result<(u16, Vec<u8>), Refused> {
        let call = wire::CallWire { call: call.clone(), signed: signed.into(), body: pile_protocol::b64(body), now };
        self.ask("/call", &call).await
    }
}
