//! The front of the server (`docs/research/sync-server.md` §4.3): one request in, one answer
//! out. It checks the signature itself (so a request from nobody costs the control plane
//! nothing), asks `Control` about the device, applies the name rules (`names`), and does the
//! bucket's part, streaming bodies through as the build gives them.
//!
//! Cheap by design, for a Worker on the free plan:
//!
//! - an object's write is one bucket write with `If-None-Match: *` and the signed SHA-256,
//!   never a read first; its read one read;
//! - a listing under `m/` answers 304 without touching the bucket when no manifest was
//!   written or removed since the listing whose `ETag` the device sends (`api::Gen`), and no
//!   change is pending (begun with `Control::manifest_begin`, not yet finished: by its end,
//!   or once the bucket shows it done), so a device looking for news costs no bucket
//!   operation when there's none;
//! - a write or removal under `m/` says the generation after it (`api::MANIFESTS`), so the
//!   device can bring its own listing up to date instead of listing again;
//! - a listing never says anything of the server's own notes (`s/`): not their names, not a
//!   cursor among them.

use pile_protocol::api::{self, Code, Gen};
use pile_protocol::names::{self, Kind};
#[cfg(verus_keep_ghost)]
use pile_protocol::names::{hashed_spec, kinded, manifest_spec, name_spec, probe_spec, server_spec};
use pile_protocol::request::{self, EMPTY_SHA256, Signed, Unsigned};
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::string::StringSliceAdditionalSpecFns;

use crate::Head;
use pile_protocol::{MAX_BODY, PROTOCOLS};

use crate::control::{Call, Change, Control, Grant};
#[cfg(verus_keep_ghost)]
use crate::registry::{Prefix, prefix_post};
use crate::registry::{Op, Refused};
use crate::{Body, Bucket, Put, PutError, Request, Response};

/// The most a control request's body may be.
const MAX_CONTROL: usize = 16 << 10;
/// Names in one page of a listing.
pub const PAGE: usize = 1000;

pub struct Gateway<B, C> {
    pub bucket: B,
    pub control: C,
    /// The server's build, for `hello`.
    pub build: &'static str,
}

// ---- The gateway's decisions (specs/README.md, Verus: G1 to G3, N3) ----

verus! {

/// Why the gateway refuses a name before it asks the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    /// Not one of pile's names (`names::valid`).
    BadName,
    /// The server's own notes (`s/`).
    ServerOnly,
    /// Not a kind of name pile writes.
    NotWritten,
    /// A kind of name pile never removes.
    Kept,
}

/// G1: a device reads any of pile's names (with a kind) but the server's own notes.
pub open spec fn read_post(s: Seq<u8>, r: Result<(), Denied>) -> bool {
    &&& r is Ok <==> kinded(s) && !server_spec(s)
    &&& r == Err::<(), Denied>(Denied::BadName) <==> !kinded(s)
}

/// G2: a write asks for nothing on a name that isn't pile's, or is the server's; a manifest's
/// is checked against the device's prefix (its first 35 bytes); the rest are the kinds pile
/// writes once.
pub open spec fn write_post(s: Seq<u8>, r: Result<Op, Denied>) -> bool {
    &&& r == Err::<Op, Denied>(Denied::BadName) <==> !kinded(s)
    &&& r matches Ok(op) ==> kinded(s) && !server_spec(s)
    &&& (r matches Ok(Op::Any)) <==> kinded(s) && (hashed_spec(s, b'c') || hashed_spec(s, b'o') || hashed_spec(s, b'j') || probe_spec(s))
    &&& r matches Ok(Op::WriteManifest(p)) ==> manifest_spec(s) && p.spec_bytes() == s.subrange(0, 35)
    &&& !(r matches Ok(Op::RemoveManifest(_)))
    &&& kinded(s) && manifest_spec(s) ==> (r matches Ok(Op::WriteManifest(_)))
}

/// G3: a removal asks only for a manifest, by its prefix (its first 35 bytes), or a probe.
pub open spec fn delete_post(s: Seq<u8>, r: Result<Op, Denied>) -> bool {
    &&& r == Err::<Op, Denied>(Denied::BadName) <==> !kinded(s)
    &&& r matches Ok(op) ==> kinded(s) && !server_spec(s)
    &&& (r matches Ok(Op::Any)) <==> kinded(s) && probe_spec(s)
    &&& r matches Ok(Op::RemoveManifest(p)) ==> manifest_spec(s) && p.spec_bytes() == s.subrange(0, 35)
    &&& !(r matches Ok(Op::WriteManifest(_)))
    &&& kinded(s) && manifest_spec(s) ==> (r matches Ok(Op::RemoveManifest(_)))
}

/// Whether a device may read `name`.
pub fn read_op(name: &str) -> (r: Result<(), Denied>)
    ensures
        read_post(name.spec_bytes(), r),
{
    match names::kind(name) {
        None => Err(Denied::BadName),
        Some(Kind::Server) => Err(Denied::ServerOnly),
        Some(_) => Ok(()),
    }
}

/// What a write of `name` asks the registry for.
pub fn write_op(name: &str) -> (r: Result<Op<'_>, Denied>)
    ensures
        write_post(name.spec_bytes(), r),
{
    let k = names::kind(name);
    match k {
        None => Err(Denied::BadName),
        Some(Kind::Chunk) | Some(Kind::Object) | Some(Kind::Join) | Some(Kind::Probe) => Ok(Op::Any),
        Some(Kind::Manifest { prefix }) => Ok(Op::WriteManifest(prefix)),
        Some(Kind::Server) => Err(Denied::ServerOnly),
        Some(Kind::Other) => Err(Denied::NotWritten),
    }
}

/// What a removal of `name` asks the registry for.
pub fn delete_op(name: &str) -> (r: Result<Op<'_>, Denied>)
    ensures
        delete_post(name.spec_bytes(), r),
{
    match names::kind(name) {
        None => Err(Denied::BadName),
        Some(Kind::Manifest { prefix }) => Ok(Op::RemoveManifest(prefix)),
        Some(Kind::Probe) => Ok(Op::Any),
        // Injected bug (`--cfg verus_bug_gateway_removes_chunks`): a chunk may be removed.
        #[cfg(verus_bug_gateway_removes_chunks)]
        Some(Kind::Chunk) => Ok(Op::Any),
        Some(Kind::Server) => Err(Denied::ServerOnly),
        Some(_) => Err(Denied::Kept),
    }
}

/// N3: a removal the gateway and the registry both let through is of a manifest directly under
/// the device's own bound prefix, or of a probe; never of the server's notes, never of a name
/// that isn't pile's.
pub proof fn removal_is_own_manifest_or_probe(name: Seq<u8>, bound: Option<&str>, op: Op, p: Prefix)
    requires
        delete_post(name, Ok(op)),
        prefix_post(bound, op, p),
        p is Allowed,
    ensures
        name_spec(name) && !server_spec(name),
        probe_spec(name) || (manifest_spec(name) && (bound matches Some(b) && b.spec_bytes() == name.subrange(0, 35))),
{
}

/// N4: a manifest write the gateway and the registry both let through is under the device's own
/// bound prefix, or under the one it's binding.
pub proof fn manifest_write_is_own(name: Seq<u8>, bound: Option<&str>, prefix: &str, p: Prefix)
    requires
        write_post(name, Ok(Op::WriteManifest(prefix))),
        prefix_post(bound, Op::WriteManifest(prefix), p),
        !(p is NotTheirs),
    ensures
        manifest_spec(name),
        (bound matches Some(b) && b.spec_bytes() == name.subrange(0, 35))
            || (bound is None && (p matches Prefix::Bind(q) && q.spec_bytes() == name.subrange(0, 35))),
{
}

} // verus!

/// A `Denied` as the refusal it answers with.
fn denied(d: Denied, name: &str) -> Refused {
    match d {
        Denied::BadName => bad_name(),
        Denied::ServerOnly => server_only(),
        Denied::NotWritten => Refused::new(Code::Forbidden, format!("pile doesn't write {name}")),
        Denied::Kept => Refused::new(Code::Forbidden, format!("{name} is kept: pile never removes it")),
    }
}

/// What a request asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Hello,
    Get(String),
    Put(String),
    Delete(String),
    List { prefix: String, after: Option<String> },
    Control(Call),
    Events,
}

/// The route of `method` and `target`; `None` for one the server doesn't answer.
pub fn route(method: &str, target: &str) -> Option<Route> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let rest = path.strip_prefix("/v1/")?;
    if let Some(name) = rest.strip_prefix("o/") {
        return Some(match method {
            "GET" => Route::Get(name.to_owned()),
            "PUT" => Route::Put(name.to_owned()),
            "DELETE" => Route::Delete(name.to_owned()),
            _ => return None,
        });
    }
    let parts: Vec<&str> = rest.split('/').collect();
    Some(match (method, parts.as_slice()) {
        ("GET", ["hello"]) => Route::Hello,
        ("GET", ["list"]) => {
            let (mut prefix, mut after) = (None, None);
            for pair in query.split('&').filter(|p| !p.is_empty()) {
                match pair.split_once('=')? {
                    ("prefix", v) if prefix.is_none() => prefix = Some(v.to_owned()),
                    ("after", v) if after.is_none() => after = Some(v.to_owned()),
                    _ => return None,
                }
            }
            Route::List { prefix: prefix.unwrap_or_default(), after }
        }
        ("GET", ["events"]) => Route::Events,
        ("POST", ["invites"]) => Route::Control(Call::CreateInvite),
        ("GET", ["invites", id]) => Route::Control(Call::InviteStatus((*id).to_owned())),
        ("POST", ["invites", id, "confirm"]) => Route::Control(Call::Confirm((*id).to_owned())),
        ("POST", ["join"]) => Route::Control(Call::Join),
        ("GET", ["join", id]) => Route::Control(Call::JoinStatus((*id).to_owned())),
        ("GET", ["devices"]) => Route::Control(Call::Devices),
        ("POST", ["devices", id, "remove"]) => Route::Control(Call::Remove((*id).to_owned())),
        _ => return None,
    })
}

/// A refusal as an answer: its status, and `api::Refusal` as JSON.
pub fn refusal<B: Body>(refused: &Refused, now: i64) -> Response<B> {
    let body = api::Refusal { code: refused.code.as_str().into(), error: refused.message.clone(), time: now };
    json_response(refused.code.status(), serde_json::to_vec(&body).expect("JSON"), now)
}

fn json_response<B: Body>(status: u16, json: Vec<u8>, now: i64) -> Response<B> {
    Response {
        status,
        headers: vec![(api::TIME, now.to_string()), ("Content-Type", "application/json".into())],
        body: Some(B::from_bytes(json)),
    }
}

fn empty<B>(status: u16, now: i64) -> Response<B> {
    Response { status, headers: vec![(api::TIME, now.to_string())], body: None }
}

fn unsigned(e: Unsigned) -> Refused {
    match e {
        Unsigned::Malformed(what) => Refused::new(Code::Unsigned, format!("the request isn't signed ({what})")),
        Unsigned::BadSignature => Refused::new(Code::BadSignature, "the signature isn't this request's"),
    }
}

fn unavailable(e: std::io::Error) -> Refused {
    Refused::new(Code::Unavailable, format!("the bucket didn't answer: {e}"))
}

impl<B: Bucket, C: Control> Gateway<B, C> {
    pub async fn handle(&self, request: Request<B::Body>, now: i64) -> Response<B::Body> {
        match self.answer(request, now).await {
            Ok(response) => response,
            Err(refused) => refusal(&refused, now),
        }
    }

    fn signed(&self, head: &Head) -> Result<Signed, Refused> {
        request::verify(&head.method, &head.target, |name| head.header(name)).map_err(unsigned)
    }

    /// The device a request for the doorbell (`GET /v1/events`) comes from, for the build to
    /// open its socket; or the refusal to answer with.
    pub async fn events(&self, head: &Head, now: i64) -> Result<Grant, Response<B::Body>> {
        let checked = async {
            let signed = self.signed(head)?;
            no_body(&signed)?;
            self.control.auth(&signed, Op::Any, now).await
        };
        checked.await.map_err(|r| refusal(&r, now))
    }

    async fn answer(&self, request: Request<B::Body>, now: i64) -> Result<Response<B::Body>, Refused> {
        let (head, body) = request.split();
        let Some(route) = route(&head.method, &head.target) else {
            return Err(Refused::new(Code::NotFound, format!("no such request: {} {}", head.method, head.target)));
        };
        if route == Route::Hello {
            let hello = api::Hello {
                protocols: PROTOCOLS.to_vec(),
                build: self.build.into(),
                features: vec!["bell".into()],
                bucket: self.bucket.kind().into(),
                time: now,
            };
            return Ok(json_response(200, serde_json::to_vec(&hello).expect("JSON"), now));
        }
        let signed = self.signed(&head)?;
        match route {
            Route::Hello => unreachable!("answered above"),
            Route::Events => Err(Refused::new(Code::BadRequest, "the doorbell is a WebSocket")),
            Route::Get(name) => {
                no_body(&signed)?;
                read_op(&name).map_err(|d| denied(d, &name))?;
                self.control.auth(&signed, Op::Any, now).await?;
                match self.bucket.get(&name).await.map_err(unavailable)? {
                    Some(object) => Ok(Response {
                        status: 200,
                        headers: vec![
                            (api::TIME, now.to_string()),
                            ("ETag", format!("\"{}\"", object.etag)),
                            ("Content-Length", object.len.to_string()),
                            ("Content-Type", "application/octet-stream".into()),
                        ],
                        body: Some(object.body),
                    }),
                    None => Err(Refused::new(Code::NotFound, format!("nothing at {name}"))),
                }
            }
            Route::Put(name) => {
                let op = write_op(&name);
                if matches!(op, Err(Denied::BadName)) {
                    return Err(bad_name());
                }
                if head.header("If-None-Match") != Some("*") {
                    return Err(Refused::new(Code::BadRequest, "a write must be If-None-Match: *: nothing is overwritten"));
                }
                let len: u64 = head
                    .header("Content-Length")
                    .and_then(|l| l.parse().ok())
                    .ok_or_else(|| Refused::new(Code::BadRequest, "a write must say its length"))?;
                if len > MAX_BODY {
                    return Err(Refused::new(Code::TooLarge, format!("at most {MAX_BODY} bytes")));
                }
                let op = op.map_err(|d| denied(d, &name))?;
                let grant = self.control.auth(&signed, op, now).await?;
                let manifest = matches!(op, Op::WriteManifest(_));
                if manifest {
                    self.control.manifest_begin(grant.device, &name, Change::Write, now).await?;
                }
                let put = self.bucket.put_new(&name, body, len, signed.content_sha256).await;
                // Whatever the bucket said, the pending change is finished (a generation moved
                // for nothing costs one listing); only a write rings.
                let generation = if manifest {
                    self.control.manifests_changed(grant.device, &name, matches!(put, Ok(Put::Written { .. })), now).await
                } else {
                    None
                };
                match put {
                    Ok(Put::Written { etag }) => {
                        let mut response = empty(201, now);
                        response.headers.push(("ETag", format!("\"{etag}\"")));
                        if let Some(generation) = generation {
                            response.headers.push((api::MANIFESTS, generation.to_string()));
                        }
                        Ok(response)
                    }
                    Ok(Put::Taken) => Ok(empty(412, now)),
                    Err(PutError::Mismatch) => Err(Refused::new(Code::BadRequest, "the bytes aren't the ones signed")),
                    Err(PutError::Io(e)) => Err(unavailable(e)),
                }
            }
            Route::Delete(name) => {
                no_body(&signed)?;
                let op = delete_op(&name).map_err(|d| denied(d, &name))?;
                let grant = self.control.auth(&signed, op, now).await?;
                let manifest = matches!(op, Op::RemoveManifest(_));
                if manifest {
                    self.control.manifest_begin(grant.device, &name, Change::Removal, now).await?;
                }
                let deleted = self.bucket.delete(&name).await;
                let mut response = empty(204, now);
                if manifest {
                    // Nobody needs to pull for an old manifest gone; listings must still know.
                    let generation = self.control.manifests_changed(grant.device, &name, false, now).await;
                    if let (Ok(()), Some(generation)) = (&deleted, generation) {
                        response.headers.push((api::MANIFESTS, generation.to_string()));
                    }
                }
                deleted.map_err(unavailable)?;
                Ok(response)
            }
            Route::List { prefix, after } => {
                no_body(&signed)?;
                if !names::valid_prefix(&prefix) || after.as_deref().is_some_and(|a| !names::valid(a)) {
                    return Err(bad_name());
                }
                let grant = self.control.auth(&signed, Op::Any, now).await?;
                let manifests = prefix.starts_with("m/");
                if manifests
                    && after.is_none()
                    && !grant.pending
                    && head.header("If-None-Match").and_then(Gen::parse) == Some(grant.generation)
                {
                    let mut response = empty(304, now);
                    response.headers.push(("ETag", format!("\"{}\"", grant.generation)));
                    return Ok(response);
                }
                let listed = self.page(&prefix, after).await.map_err(unavailable)?;
                let mut response = json_response(200, serde_json::to_vec(&listed).expect("JSON"), now);
                if manifests {
                    response.headers.push(("ETag", format!("\"{}\"", grant.generation)));
                }
                Ok(response)
            }
            Route::Control(call) => {
                let bytes = body
                    .bytes(MAX_CONTROL)
                    .await
                    .map_err(|_| Refused::new(Code::TooLarge, format!("at most {MAX_CONTROL} bytes")))?;
                if pile_protocol::sha256(&bytes) != signed.content_sha256 {
                    return Err(Refused::new(Code::BadRequest, "the body isn't the one signed"));
                }
                let (status, json) = self.control.call(&call, &signed, &bytes, now).await?;
                Ok(json_response(status, json, now))
            }
        }
    }

    /// One page of a listing, the server's notes left out: none of `s/` is listed, and the
    /// cursor (`next`) is never one of its names, so a listing says nothing of them, not even
    /// how many there are or what they're called.
    async fn page(&self, prefix: &str, after: Option<String>) -> std::io::Result<api::ListPage> {
        if prefix.starts_with(SERVER) {
            return Ok(api::ListPage { names: Vec::new(), next: None });
        }
        // A cursor inside `s/` isn't one this server gave: start past them.
        let mut after = after.map(|a| if a.starts_with(SERVER) { PAST_SERVER.to_owned() } else { a });
        loop {
            let page = self.bucket.list(prefix, after.as_deref(), PAGE).await?;
            let names: Vec<api::Listed> = page
                .names
                .into_iter()
                .filter(|(n, _)| !n.starts_with(SERVER))
                .map(|(name, etag)| api::Listed { name, etag })
                .collect();
            let next = match page.next {
                // The page ends inside `s/`: from its last name of anyone else's, or, if it had
                // none, past `s/` at once.
                Some(next) if next.starts_with(SERVER) => match names.last() {
                    Some(last) => Some(last.name.clone()),
                    None => {
                        after = Some(PAST_SERVER.to_owned());
                        continue;
                    }
                },
                next => next,
            };
            return Ok(api::ListPage { names, next });
        }
    }
}

/// Where the server's own notes are.
const SERVER: &str = "s/";
/// Past every name under `s/`: names are lowercase letters, digits, `.`, `-`, `_` and `/`
/// (`names::valid`), all before `~`.
const PAST_SERVER: &str = "s/~";

fn no_body(signed: &Signed) -> Result<(), Refused> {
    if pile_protocol::hex(&signed.content_sha256) != EMPTY_SHA256 {
        return Err(Refused::new(Code::BadRequest, "this request has no body"));
    }
    Ok(())
}

fn bad_name() -> Refused {
    Refused::new(Code::BadRequest, "that isn't a name pile uses")
}

fn server_only() -> Refused {
    Refused::new(Code::Forbidden, "the server's own notes are its alone")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_read_and_anything_else_isnt_answered() {
        assert_eq!(route("GET", "/v1/hello"), Some(Route::Hello));
        assert_eq!(route("PUT", "/v1/o/c/ab"), Some(Route::Put("c/ab".into())));
        assert_eq!(
            route("GET", "/v1/list?prefix=m/&after=m/x"),
            Some(Route::List { prefix: "m/".into(), after: Some("m/x".into()) })
        );
        assert_eq!(route("GET", "/v1/list"), Some(Route::List { prefix: String::new(), after: None }));
        assert_eq!(route("POST", "/v1/devices/abc/remove"), Some(Route::Control(Call::Remove("abc".into()))));
        for (m, t) in [("POST", "/v1/o/c/ab"), ("GET", "/v2/hello"), ("GET", "/v1/list?prefix=a&prefix=b"), ("GET", "/v1/list?x=1"), ("DELETE", "/v1/devices")] {
            assert_eq!(route(m, t), None, "{m} {t}");
        }
    }
}
