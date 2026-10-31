//! The front of the server (`docs/research/sync-server.md` §4.3): one request in, one answer
//! out. It checks the signature itself (so a request from nobody costs the control plane
//! nothing), asks `Control` about the device, applies the name rules (`names`), and does the
//! bucket's part, streaming bodies through as the build gives them.
//!
//! Cheap by design, for a Worker on the free plan:
//!
//! - an object's write is one bucket write with `If-None-Match: *` and the signed SHA-256,
//!   never a read first; its read one read;
//! - a write of a name written once and never removed (`write_once_window`) is taken as old as
//!   its upload could be, without a nonce (`registry::Fresh::WriteOnce`): the server sees a
//!   request only once its body has arrived, and sent again it finds the name taken;
//! - a listing under `m/` answers 304 without touching the bucket when no manifest was
//!   written or removed since the listing whose `ETag` the device sends (`api::Gen`), and no
//!   change is pending (begun by the writing request's own `Control::auth`, not yet finished:
//!   by its end, or once the bucket shows it done), so a device looking for news costs no
//!   bucket operation when there's none; but for one listing of `m/` a pile a minute at most,
//!   the control plane's look for writing that went straight to the bucket
//!   (`control::BUCKET_CHECK`);
//! - a write or removal under `m/` says the generation after it (`api::MANIFESTS`), so the
//!   device can bring its own listing up to date instead of listing again;
//! - a listing never says anything of the server's own notes (`s/`): not their names, not a
//!   cursor among them.
//!
//! Shared pages (`p/<id>/…`, `names::ShareFile`) are the one thing anyone may read, unsigned:
//! `GET /p/<id>/` is the page, `GET /p/<id>/<image>` its images (`public_op`), never asking the
//! control plane. Each such read also asks the bucket whether the share was taken down (its
//! tombstone, `p/<id>/gone`, written once by `DELETE /v1/shares/<id>` and never removed) and
//! whether it may be indexed (`p/<id>/indexable`), so a share taken down is never served again.

use pile_protocol::api::{self, Code, Gen};
use pile_protocol::names::{self, Kind, ShareFile};
#[cfg(verus_keep_ghost)]
use pile_protocol::names::{any_share_spec, hashed_spec, kinded, manifest_spec, name_spec, probe_spec, server_spec, share_spec};
use pile_protocol::request::{self, EMPTY_SHA256, Signed, Unsigned};
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::string::StringSliceAdditionalSpecFns;

use crate::Head;
use pile_protocol::{MAX_BODY, PROTOCOLS};

use crate::control::{Call, Change, Control, Grant};
#[cfg(verus_keep_ghost)]
use crate::registry::{Prefix, prefix_post};
use crate::registry::{Fresh, Op, Refused};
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
    /// The deployed bundle's SHA-256 (hex), for `hello`: the Worker's `PILE_BUNDLE`; none
    /// natively.
    pub bundle: Option<String>,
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

/// G2: a write asks for nothing on a name that isn't pile's, or is the server's (its notes, a
/// share's tombstone); a manifest's is checked against the device's prefix (its first 35
/// bytes); the rest are the kinds pile writes: chunks, snapshots, join notes, probes, a share's
/// files.
pub open spec fn write_post(s: Seq<u8>, r: Result<Op, Denied>) -> bool {
    &&& r == Err::<Op, Denied>(Denied::BadName) <==> !kinded(s)
    &&& r matches Ok(op) ==> kinded(s) && !server_spec(s) && !share_spec(s, ShareFile::Gone)
    &&& (r matches Ok(Op::Any)) <==> kinded(s) && (hashed_spec(s, b'c') || hashed_spec(s, b'o') || hashed_spec(s, b'j')
        || probe_spec(s) || (any_share_spec(s) && !share_spec(s, ShareFile::Gone)))
    &&& r matches Ok(Op::WriteManifest(p)) ==> manifest_spec(s) && p.spec_bytes() == s.subrange(0, 35)
    &&& !(r matches Ok(Op::RemoveManifest(_)))
    &&& kinded(s) && manifest_spec(s) ==> (r matches Ok(Op::WriteManifest(_)))
}

/// G3: a removal asks only for a manifest, by its prefix (its first 35 bytes), a probe, or a
/// share's file other than its tombstone.
pub open spec fn delete_post(s: Seq<u8>, r: Result<Op, Denied>) -> bool {
    &&& r == Err::<Op, Denied>(Denied::BadName) <==> !kinded(s)
    &&& r matches Ok(op) ==> kinded(s) && !server_spec(s) && !share_spec(s, ShareFile::Gone)
    &&& (r matches Ok(Op::Any)) <==> kinded(s) && (probe_spec(s) || (any_share_spec(s) && !share_spec(s, ShareFile::Gone)))
    &&& r matches Ok(Op::RemoveManifest(p)) ==> manifest_spec(s) && p.spec_bytes() == s.subrange(0, 35)
    &&& !(r matches Ok(Op::WriteManifest(_)))
    &&& kinded(s) && manifest_spec(s) ==> (r matches Ok(Op::RemoveManifest(_)))
}

/// The names written once and never removed: chunks, snapshots, join notes.
pub open spec fn write_once_spec(s: Seq<u8>) -> bool {
    kinded(s) && (hashed_spec(s, b'c') || hashed_spec(s, b'o') || hashed_spec(s, b'j'))
}

/// The share's files a device may write over: the page, its manifest, the indexing flag.
pub open spec fn replaceable_spec(s: Seq<u8>) -> bool {
    kinded(s) && (share_spec(s, ShareFile::Page) || share_spec(s, ShareFile::Manifest) || share_spec(s, ShareFile::Indexable))
}

/// G5: what anyone may read without signing: a share's page or one of its images, nothing else.
pub open spec fn public_post(s: Seq<u8>, r: Option<ShareFile>) -> bool {
    &&& r is Some <==> kinded(s) && (share_spec(s, ShareFile::Page) || share_spec(s, ShareFile::Image))
    &&& r matches Some(f) ==> share_spec(s, f) && (f == ShareFile::Page || f == ShareFile::Image)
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
        Some(Kind::Share { file: ShareFile::Gone, .. }) => Err(Denied::ServerOnly),
        Some(Kind::Share { .. }) => Ok(Op::Any),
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
        Some(Kind::Share { file: ShareFile::Gone, .. }) => Err(Denied::Kept),
        Some(Kind::Share { .. }) => Ok(Op::Any),
        Some(Kind::Server) => Err(Denied::ServerOnly),
        Some(_) => Err(Denied::Kept),
    }
}

/// G4: whether a write of `name` is taken in the write-once window (`registry::Fresh::WriteOnce`:
/// as old as its upload, no nonce, no floor): exactly the names written once and never
/// removed.
pub fn write_once_window(name: &str) -> (w: bool)
    ensures
        w == write_once_spec(name.spec_bytes()),
{
    match names::kind(name) {
        Some(Kind::Chunk) | Some(Kind::Object) | Some(Kind::Join) => true,
        // Injected bug (`--cfg verus_bug_window_takes_manifests`): a manifest's write is taken
        // in the write-once window too, though a manifest can be removed.
        #[cfg(verus_bug_window_takes_manifests)]
        Some(Kind::Manifest { .. }) => true,
        _ => false,
    }
}

/// Whether a write of `name` without `If-None-Match: *` may take the place of what's there.
#[allow(clippy::match_like_matches_macro)] // Verus reads a `match`.
pub fn replaceable(name: &str) -> (w: bool)
    ensures
        w == replaceable_spec(name.spec_bytes()),
{
    match names::kind(name) {
        Some(Kind::Share { file: ShareFile::Page, .. }) => true,
        Some(Kind::Share { file: ShareFile::Manifest, .. }) => true,
        Some(Kind::Share { file: ShareFile::Indexable, .. }) => true,
        _ => false,
    }
}

/// What a request nobody signed may read: a share's page or one of its images.
pub fn public_op(name: &str) -> (r: Option<ShareFile>)
    ensures
        public_post(name.spec_bytes(), r),
{
    match names::kind(name) {
        Some(Kind::Share { file: ShareFile::Page, .. }) => Some(ShareFile::Page),
        Some(Kind::Share { file: ShareFile::Image, .. }) => Some(ShareFile::Image),
        // Injected bug (`--cfg verus_bug_public_reads_manifest`): a share's manifest is public.
        #[cfg(verus_bug_public_reads_manifest)]
        Some(Kind::Share { file: ShareFile::Manifest, .. }) => Some(ShareFile::Manifest),
        _ => None,
    }
}

/// G6: a share's file is served while it's there and its share has no tombstone; never after.
pub fn serve(found: bool, gone: bool) -> (served: bool)
    ensures
        served == (found && !gone),
{
    found && !gone
}

/// G7: a listing is answered 304 exactly when it's the first page of a prefix under `m/`, the
/// `ETag` it sent is the generation granted, and no change is pending; so never after a look
/// at the bucket that moved the generation (`control::looks`), whose grant isn't the one sent.
pub fn not_modified(manifests: bool, first: bool, current: bool, pending: bool) -> (n: bool)
    ensures
        n == (manifests && first && current && !pending),
{
    // Injected bug (`--cfg verus_bug_not_modified_while_pending`): 304 with a change pending.
    #[cfg(verus_bug_not_modified_while_pending)]
    let pending = false;
    manifests && first && current && !pending
}

/// N3: a removal the gateway and the registry both let through is of a manifest directly under
/// the device's own bound prefix, a probe, or a share's file other than its tombstone; never of
/// the server's notes, never of a name that isn't pile's, never of one written once.
pub proof fn removal_is_own_manifest_probe_or_share(name: Seq<u8>, bound: Option<&str>, op: Op, p: Prefix)
    requires
        delete_post(name, Ok(op)),
        prefix_post(bound, op, p),
        p is Allowed,
    ensures
        name_spec(name) && !server_spec(name) && !write_once_spec(name),
        probe_spec(name) || (any_share_spec(name) && !share_spec(name, ShareFile::Gone))
            || (manifest_spec(name) && (bound matches Some(b) && b.spec_bytes() == name.subrange(0, 35))),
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

/// N5: a write taken without its nonce (the write-once window) is of a name nothing removes or
/// writes over, so sent again it can only find the name taken (412): a replay changes nothing.
pub proof fn write_once_is_never_removed_nor_replaced(name: Seq<u8>, r: Result<Op, Denied>)
    requires
        write_once_spec(name),
        delete_post(name, r),
    ensures
        r is Err,
        !replaceable_spec(name),
{
}

/// N6: what anyone reads unsigned is a share's page or image: never the server's notes, a
/// chunk, a snapshot, a join note, a manifest, a probe, a share's manifest or its flags.
pub proof fn public_is_only_shared_pages(name: Seq<u8>, f: ShareFile)
    requires
        public_post(name, Some(f)),
    ensures
        name[0] == b'p' && name[1] == b'/',
        !server_spec(name) && !write_once_spec(name) && !manifest_spec(name) && !probe_spec(name),
        !share_spec(name, ShareFile::Manifest) && !share_spec(name, ShareFile::Indexable) && !share_spec(name, ShareFile::Gone),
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
    /// `DELETE /v1/shares/<id>`: the share taken down, for good.
    Unshare(String),
    /// Unsigned `GET` (or `HEAD`, `head`) of a shared page's `file` (`None`: its page).
    Public { id: String, file: Option<String>, head: bool },
    /// `/p/<id>`: to `/p/<id>/`, where the page's own links lead.
    PublicDir(String),
}

/// The route of `method` and `target`; `None` for one the server doesn't answer.
pub fn route(method: &str, target: &str) -> Option<Route> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if let Some(rest) = path.strip_prefix("/p/") {
        let head = match method {
            "GET" => false,
            "HEAD" => true,
            _ => return None,
        };
        return Some(match rest.split_once('/') {
            None => Route::PublicDir(rest.to_owned()),
            Some((id, "")) => Route::Public { id: id.to_owned(), file: None, head },
            Some((id, file)) => Route::Public { id: id.to_owned(), file: Some(file.to_owned()), head },
        });
    }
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
        ("DELETE", ["shares", id]) => Route::Unshare((*id).to_owned()),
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
            self.control.auth(&signed, Op::Any, Fresh::Strict, None, None, now).await
        };
        checked.await.map_err(|r| refusal(&r, now))
    }

    async fn answer(&self, request: Request<B::Body>, now: i64) -> Result<Response<B::Body>, Refused> {
        let (head, body) = request.split();
        let Some(route) = route(&head.method, &head.target) else {
            return Err(Refused::new(Code::NotFound, format!("no such request: {} {}", head.method, head.target)));
        };
        match route {
            Route::Hello => {
                let hello = api::Hello {
                    protocols: PROTOCOLS.to_vec(),
                    build: self.build.into(),
                    bundle: self.bundle.clone(),
                    features: vec!["bell".into(), "shares".into()],
                    bucket: self.bucket.kind().into(),
                    time: now,
                };
                return Ok(json_response(200, serde_json::to_vec(&hello).expect("JSON"), now));
            }
            Route::Public { id, file, head: head_only } => {
                return Ok(self.public(&id, file.as_deref(), head_only, head.header("If-None-Match")).await);
            }
            Route::PublicDir(id) => {
                let page = format!("p/{id}/index.html");
                if public_op(&page).is_none() {
                    return Ok(not_shared());
                }
                let mut moved = public_answer(301, false);
                moved.headers.push(("Location", format!("/p/{id}/")));
                return Ok(moved);
            }
            _ => {}
        }
        let signed = self.signed(&head)?;
        match route {
            Route::Hello | Route::Public { .. } | Route::PublicDir(_) => unreachable!("answered above"),
            Route::Events => Err(Refused::new(Code::BadRequest, "the doorbell is a WebSocket")),
            Route::Get(name) => {
                no_body(&signed)?;
                read_op(&name).map_err(|d| denied(d, &name))?;
                self.control.auth(&signed, Op::Any, Fresh::Strict, None, None, now).await?;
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
                // Write-once, or (a shared page's own files) in place of what's there.
                let replace = head.header("If-None-Match") != Some("*");
                if replace && !replaceable(&name) {
                    return Err(Refused::new(Code::BadRequest, "a write must be If-None-Match: *: nothing is overwritten"));
                }
                let len: u64 = head
                    .header("Content-Length")
                    .and_then(|l| l.parse().ok())
                    .ok_or_else(|| Refused::new(Code::BadRequest, "a write must say its length"))?;
                let max = if matches!(names::kind(&name), Some(Kind::Share { .. })) { MAX_SHARED } else { MAX_BODY };
                if len > max {
                    return Err(Refused::new(Code::TooLarge, format!("at most {max} bytes")));
                }
                let op = op.map_err(|d| denied(d, &name))?;
                // Checked once the body has arrived: a write-once name may be as old as its
                // upload; sent again, it finds the name taken.
                let fresh = if write_once_window(&name) { Fresh::WriteOnce { len } } else { Fresh::Strict };
                let manifest = matches!(op, Op::WriteManifest(_));
                let begin = manifest.then_some((name.as_str(), Change::Write));
                let grant = self.control.auth(&signed, op, fresh, begin, None, now).await?;
                if replace {
                    self.bucket.delete(&name).await.map_err(unavailable)?;
                }
                let put = self.bucket.put_new(&name, body, len, signed.content_sha256).await;
                // Whatever the bucket said, the pending change is finished (a generation moved
                // for nothing costs one listing); only a write rings.
                let generation = if manifest {
                    let written = match &put {
                        Ok(Put::Written { etag }) => Some(etag.as_str()),
                        _ => None,
                    };
                    self.control.manifests_changed(grant.device, &name, written, now).await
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
                let manifest = matches!(op, Op::RemoveManifest(_));
                let begin = manifest.then_some((name.as_str(), Change::Removal));
                let grant = self.control.auth(&signed, op, Fresh::Strict, begin, None, now).await?;
                let deleted = self.bucket.delete(&name).await;
                let mut response = empty(204, now);
                if manifest {
                    // Nobody needs to pull for an old manifest gone; listings must still know.
                    let generation = self.control.manifests_changed(grant.device, &name, None, now).await;
                    if let (Ok(()), Some(generation)) = (&deleted, generation) {
                        response.headers.push((api::MANIFESTS, generation.to_string()));
                    }
                }
                deleted.map_err(unavailable)?;
                Ok(response)
            }
            Route::Unshare(id) => {
                no_body(&signed)?;
                let gone = format!("p/{id}/gone");
                if !matches!(names::kind(&gone), Some(Kind::Share { file: ShareFile::Gone, .. })) {
                    return Err(bad_name());
                }
                self.control.auth(&signed, Op::Any, Fresh::Strict, None, None, now).await?;
                // The tombstone first: from the moment it's there, nothing of the share is
                // served, whatever lands later; it's never removed.
                let empty_body = B::Body::from_bytes(Vec::new());
                match self.bucket.put_new(&gone, empty_body, 0, pile_protocol::sha256(&[])).await {
                    Ok(_) => {}
                    Err(PutError::Mismatch) => return Err(Refused::new(Code::Unavailable, "the bucket refused an empty tombstone")),
                    Err(PutError::Io(e)) => return Err(unavailable(e)),
                }
                // Then the bytes nothing serves any more; a failure here is answered, and
                // sending the request again finishes it.
                for name in crate::list_all(&self.bucket, &gone[..names::SHARE_PREFIX]).await.map_err(unavailable)? {
                    if name != gone {
                        self.bucket.delete(&name).await.map_err(unavailable)?;
                    }
                }
                Ok(empty(204, now))
            }
            Route::List { prefix, after } => {
                no_body(&signed)?;
                if !names::valid_prefix(&prefix) || after.as_deref().is_some_and(|a| !names::valid(a)) {
                    return Err(bad_name());
                }
                let manifests = prefix.starts_with("m/");
                let sent = head.header("If-None-Match").and_then(Gen::parse);
                // A first page under `m/` with an ETag: the control plane may look at the
                // bucket first, for writing that didn't pass through the server.
                let look = sent.filter(|_| manifests && after.is_none());
                let grant = self.control.auth(&signed, Op::Any, Fresh::Strict, None, look, now).await?;
                if not_modified(manifests, after.is_none(), sent == Some(grant.generation), grant.pending) {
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

    /// A shared page's file, to anyone: the bucket asked at once for the file, the share's
    /// tombstone and its indexing flag. Never the control plane, never anything but a page or
    /// an image under `p/` (`public_op`), never a share taken down (`serve`).
    async fn public(&self, id: &str, file: Option<&str>, head_only: bool, if_none_match: Option<&str>) -> Response<B::Body> {
        let name = format!("p/{id}/{}", file.unwrap_or("index.html"));
        let Some(file) = public_op(&name) else {
            return not_shared();
        };
        let share = &name[..names::SHARE_PREFIX];
        let (gone, indexable) = (format!("{share}gone"), format!("{share}indexable"));
        let (object, gone, indexable) =
            futures::future::join3(self.bucket.get(&name), self.bucket.exists(&gone), self.bucket.exists(&indexable)).await;
        let (object, gone, indexable) = match (object, gone, indexable) {
            (Ok(object), Ok(gone), Ok(indexable)) => (object, gone, indexable),
            _ => {
                let mut down = public_answer(503, false);
                down.headers.push(("Content-Type", "text/plain; charset=utf-8".into()));
                down.body = Some(B::Body::from_bytes(b"The server can't reach this page right now.\n".to_vec()));
                return down;
            }
        };
        let served = serve(object.is_some(), gone);
        let Some(object) = object.filter(|_| served) else {
            return not_shared();
        };
        let etag = format!("\"{}\"", object.etag);
        let not_modified = if_none_match.is_some_and(|tags| tags.split(',').any(|t| t.trim() == etag || t.trim() == "*"));
        let mut response = public_answer(if not_modified { 304 } else { 200 }, indexable);
        response.headers.push(("ETag", etag));
        if !not_modified {
            response.headers.push(("Content-Type", content_type(&name, file).into()));
            response.headers.push(("Content-Length", object.len.to_string()));
            if !head_only {
                response.body = Some(object.body);
            }
        }
        response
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

/// The most a shared page's file may be: pages are small, images resized on the device.
pub const MAX_SHARED: u64 = 8 << 20;

/// What every answer to a shared page's reader says: no indexing unless the share allows it,
/// read again before each use (an update or a takedown shows at once), no script, no outside
/// requests, no referrer (so its unguessable address isn't handed to the sites it links to).
fn public_answer<B>(status: u16, indexable: bool) -> Response<B> {
    let mut headers = vec![
        ("Cache-Control", "no-cache".to_owned()),
        (
            "Content-Security-Policy",
            "default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
                .to_owned(),
        ),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("Referrer-Policy", "no-referrer".to_owned()),
    ];
    if !indexable {
        headers.push(("X-Robots-Tag", "noindex".to_owned()));
    }
    Response { status, headers, body: None }
}

/// A share that isn't there, or was taken down: the same answer either way.
fn not_shared<B: Body>() -> Response<B> {
    let mut response = public_answer(404, false);
    response.headers.push(("Content-Type", "text/plain; charset=utf-8".to_owned()));
    response.body = Some(B::from_bytes(b"This page isn't shared.\n".to_vec()));
    response
}

/// A shared file's type, by its kind and extension (`names::ShareFile`).
fn content_type(name: &str, file: ShareFile) -> &'static str {
    match (file, name.rsplit_once('.').map(|(_, ext)| ext)) {
        (ShareFile::Page, _) => "text/html; charset=utf-8",
        (_, Some("jpg")) => "image/jpeg",
        (_, Some("png")) => "image/png",
        (_, Some("gif")) => "image/gif",
        (_, Some("webp")) => "image/webp",
        _ => "application/octet-stream",
    }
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
        for (m, t) in [("POST", "/v1/o/c/ab"), ("GET", "/v2/hello"), ("GET", "/v1/list?prefix=a&prefix=b"), ("GET", "/v1/list?x=1"), ("DELETE", "/v1/devices"), ("PUT", "/p/x/"), ("DELETE", "/p/x/index.html")] {
            assert_eq!(route(m, t), None, "{m} {t}");
        }
        assert_eq!(route("DELETE", "/v1/shares/abc"), Some(Route::Unshare("abc".into())));
        assert_eq!(route("GET", "/p/abc/"), Some(Route::Public { id: "abc".into(), file: None, head: false }));
        assert_eq!(route("HEAD", "/p/abc/x.png?utm=1"), Some(Route::Public { id: "abc".into(), file: Some("x.png".into()), head: true }));
        assert_eq!(route("GET", "/p/abc"), Some(Route::PublicDir("abc".into())));
    }

    #[test]
    fn only_a_shares_page_and_images_are_public() {
        let id = "abcdefghijklmnopqrstuvwxyz";
        let h = "0123456789abcdef0123456789abcdef";
        assert_eq!(public_op(&format!("p/{id}/index.html")), Some(ShareFile::Page));
        assert_eq!(public_op(&format!("p/{id}/{h}.webp")), Some(ShareFile::Image));
        for private in [
            format!("p/{id}/manifest.json"),
            format!("p/{id}/indexable"),
            format!("p/{id}/gone"),
            format!("c/{h}"),
            format!("m/{h}/1"),
            "s/d/x.json".into(),
            format!("p/{id}/../c/{h}"),
        ] {
            assert_eq!(public_op(&private), None, "{private}");
        }
        // Written once and never removed: the write-once window; nothing else.
        assert!(write_once_window(&format!("c/{h}")) && write_once_window(&format!("o/{h}")) && write_once_window(&format!("j/{h}")));
        for strict in [format!("m/{h}/1"), format!("probe/{h}"), format!("p/{id}/{h}.png"), format!("p/{id}/index.html")] {
            assert!(!write_once_window(&strict), "{strict}");
        }
        // A share's own files may be written over; its images and anything else, never.
        assert!(replaceable(&format!("p/{id}/index.html")) && replaceable(&format!("p/{id}/manifest.json")) && replaceable(&format!("p/{id}/indexable")));
        assert!(!replaceable(&format!("p/{id}/{h}.png")) && !replaceable(&format!("p/{id}/gone")) && !replaceable(&format!("c/{h}")));
        // The tombstone: the server's alone, never removed.
        assert!(matches!(write_op(&format!("p/{id}/gone")), Err(Denied::ServerOnly)));
        assert!(matches!(delete_op(&format!("p/{id}/gone")), Err(Denied::Kept)));
        assert!(matches!(delete_op(&format!("p/{id}/index.html")), Ok(Op::Any)));
    }
}
