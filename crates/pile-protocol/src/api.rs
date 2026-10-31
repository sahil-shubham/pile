//! What travels as JSON between a device and the server, and the doorbell's events
//! (`docs/research/sync-server.md` §4.3, §4.7). Keys, proofs and sealed blobs are base64url;
//! device ids and hashes hex; times Unix seconds.
//!
//! | Request | Signed by | Body → answer |
//! |---|---|---|
//! | `GET /v1/hello` | nobody | → `Hello` |
//! | `PUT /v1/o/<name>`, `If-None-Match: *` | a device | the bytes → 201, or 412 if the name is taken; a share's page, manifest and flag also without the header, in place |
//! | `GET /v1/o/<name>` | a device | → the bytes, or 404 |
//! | `DELETE /v1/o/<name>` | a device | → 204 |
//! | `DELETE /v1/shares/<id>` | a device | → 204: the share taken down for good |
//! | `GET /p/<id>/`, `GET /p/<id>/<image>` (and `HEAD`) | anyone | → a shared page or its image, or 404 |
//! | `GET /v1/list?prefix=…&after=…` | a device | → `ListPage`; `If-None-Match` with the `ETag` a listing under `m/` gave → 304 if no manifest changed |
//! | `POST /v1/invites` | a device | `NewInvite` → 201 |
//! | `GET /v1/invites/<id>` | the device that made it | → `InviteStatus` |
//! | `POST /v1/invites/<id>/confirm` | that device | `Confirm` → 200 |
//! | `POST /v1/join` | the joining device's new key | `Join` → `Joined` |
//! | `GET /v1/join/<id>` | that key | → `JoinStatus` |
//! | `GET /v1/devices` | a device | → `Devices` |
//! | `POST /v1/devices/<id>/remove` | a device | → `Devices` |
//! | `GET /v1/events` (WebSocket) | a device | → `Event`s |
//!
//! Every answer carries `Pile-Time` (the server's clock); a refusal is a `Refusal`. A write or
//! removal under `m/` answers `Pile-Manifests`: the manifests' generation after it, which a
//! device that had listed them at the one before can apply to its listing instead of listing
//! again.

use serde::{Deserialize, Serialize};

/// The server's clock, on every answer.
pub const TIME: &str = "Pile-Time";
/// The manifests' generation after a write or removal under `m/`.
pub const MANIFESTS: &str = "Pile-Manifests";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub protocols: Vec<u32>,
    /// The server's build (its crate version).
    pub build: String,
    /// The lowercase hex SHA-256 of the bundle the Worker was deployed with; none natively.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<String>,
    /// `bell` (the doorbell).
    pub features: Vec<String>,
    /// Where it keeps the bucket: `folder`, `s3`, `r2`.
    pub bucket: String,
    pub time: i64,
}

/// Why the server said no. `code` is one of `Code`'s; `error` says it for people.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub error: String,
    pub time: i64,
}

/// What a refusal can be, and its HTTP status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// A signature header missing or malformed.
    Unsigned,
    BadSignature,
    /// Signed too far from the server's time (it's in the refusal, to sign with next time).
    Stale,
    Replayed,
    /// A key the server doesn't know as a device.
    UnknownDevice,
    /// A device that was removed; `error` says when and by which.
    Removed,
    /// Not this device's to do: another's manifests, the server's own notes.
    Forbidden,
    NotFound,
    /// A write without `If-None-Match: *`, or a body over `MAX_BODY`, or one whose bytes aren't
    /// the signed hash.
    BadRequest,
    TooLarge,
    /// An invite past its time.
    Expired,
    /// An invite someone else joined with.
    Used,
    /// An invite that took too many wrong proofs.
    Dead,
    WrongProof,
    /// Waiting for the inviting device to confirm.
    Pending,
    /// The bucket didn't answer.
    Unavailable,
    /// Another active device publishes under the manifest prefix this device's writer has (the
    /// same writer joined again as a new device): remove that one to publish here.
    PrefixHeld,
}

impl Code {
    pub const ALL: [Code; 17] = [
        Code::Unsigned,
        Code::BadSignature,
        Code::Stale,
        Code::Replayed,
        Code::UnknownDevice,
        Code::Removed,
        Code::Forbidden,
        Code::NotFound,
        Code::BadRequest,
        Code::TooLarge,
        Code::Expired,
        Code::Used,
        Code::Dead,
        Code::WrongProof,
        Code::Pending,
        Code::Unavailable,
        Code::PrefixHeld,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Code::Unsigned => "unsigned",
            Code::BadSignature => "bad-signature",
            Code::Stale => "stale",
            Code::Replayed => "replayed",
            Code::UnknownDevice => "unknown-device",
            Code::Removed => "removed",
            Code::Forbidden => "forbidden",
            Code::NotFound => "not-found",
            Code::BadRequest => "bad-request",
            Code::TooLarge => "too-large",
            Code::Expired => "expired",
            Code::Used => "used",
            Code::Dead => "dead",
            Code::WrongProof => "wrong-proof",
            Code::Pending => "pending",
            Code::Unavailable => "unavailable",
            Code::PrefixHeld => "prefix-held",
        }
    }

    pub fn parse(code: &str) -> Option<Code> {
        Code::ALL.into_iter().find(|c| c.as_str() == code)
    }

    pub fn status(self) -> u16 {
        match self {
            Code::Unsigned | Code::BadSignature | Code::Stale | Code::Replayed => 401,
            Code::UnknownDevice | Code::Removed | Code::Forbidden | Code::WrongProof => 403,
            Code::NotFound => 404,
            Code::BadRequest => 400,
            Code::TooLarge => 413,
            Code::Expired | Code::Dead => 410,
            Code::Used | Code::PrefixHeld => 409,
            Code::Pending => 202,
            Code::Unavailable => 503,
        }
    }
}

/// One page of a listing, sorted, at most 1,000 names, each with its ETag and size; `next` is the
/// `after` for the next page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct ListPage {
    pub names: Vec<Listed>,
    pub next: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// What tells this object from another written in its place later.
    pub etag: String,
    /// Its length in bytes, as the bucket lists it (no body is read for it). A server from before
    /// sizes were listed leaves it out, which reads as 0.
    #[serde(default)]
    pub size: u64,
}

/// An invite, as the inviting device gives it to the server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewInvite {
    pub id: String,
    /// `Invite::verifier`.
    pub verifier: String,
    /// `invite::HAS_KEY`; `SETUP` isn't for a device to make.
    pub flags: u8,
    /// When it stops working: at most `invite::LIFETIME` from now.
    pub expires: i64,
    /// The new device's name as people know it, sealed with the encryption key: the server
    /// keeps it for the device list without being able to read it.
    pub name: String,
}

/// A device joining with an invite. Its device key is the one the request is signed with.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub invite: String,
    /// The one-time X25519 key the encryption key is to be sealed to.
    pub hpke: String,
    /// `Invite::join_proof`, for the server.
    pub proof: String,
    /// `Invite::confirm_proof`, for the inviting device.
    pub confirm: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JoinState {
    /// The inviting device hasn't confirmed yet.
    Pending,
    /// A device of this server's.
    Active,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub device: String,
    pub state: JoinState,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JoinStatus {
    pub state: JoinState,
    /// The encryption key sealed to the joining device (`handover`), once confirmed; none for
    /// an invite whose device has the key.
    pub sealed: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InviteState {
    Open,
    Claimed,
    Confirmed,
    Expired,
    Dead,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InviteStatus {
    pub state: InviteState,
    pub claim: Option<Claim>,
}

/// Who joined with an invite, for the inviting device to check (`Invite::confirms`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub device: String,
    pub key: String,
    pub hpke: String,
    pub confirm: String,
    pub at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    /// `handover::seal`'s; none for an invite whose device has the key.
    pub sealed: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Devices {
    pub devices: Vec<Device>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub key: String,
    pub added: i64,
    /// The device that invited it; none for the first.
    pub by: Option<String>,
    /// Sealed with the encryption key (`NewInvite::name`); empty for the first.
    pub name: String,
    pub removed: Option<Removal>,
    /// The manifest prefix (`m/<32 hex>/`) it publishes under, once it has published: its
    /// writer's, so a device joining again for the same writer can find the one holding it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub at: i64,
    pub by: String,
}

/// What the doorbell says. Nothing about what changed beyond its kind: no page, no name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    /// A device published (or removed an old manifest): the others pull. `by` is the device,
    /// or `BY_BUCKET` for writing the server found in the bucket that didn't pass through it.
    Manifests { generation: String, by: String },
    /// Someone joined with an invite: the device that made it confirms.
    Joining { invite: String },
    /// A device was added.
    Added { device: String },
    /// A device was removed: every device is told.
    Removed { device: String, by: String },
}

/// `Event::Manifests`' `by` for manifests written or removed straight in the bucket (a device
/// still on a bucket connection), which the server noticed on its own.
pub const BY_BUCKET: &str = "bucket";

/// The manifests' generation: which server run (`epoch`) and how many writes and removals
/// under `m/` since. A device holding a listing at one generation knows the next is only its
/// own write if the server answers the one after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gen {
    pub epoch: u64,
    pub count: u64,
}

impl Gen {
    pub fn parse(text: &str) -> Option<Gen> {
        let (epoch, count) = text.trim_matches('"').split_once('.')?;
        Some(Gen {
            epoch: u64::from_str_radix(epoch, 16).ok()?,
            count: count.parse().ok()?,
        })
    }

    pub fn next(self) -> Gen {
        Gen {
            count: self.count + 1,
            ..self
        }
    }
}

impl std::fmt::Display for Gen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:x}.{}", self.epoch, self.count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_reads_back_and_events_say_their_kind() {
        for code in Code::ALL {
            assert_eq!(Code::parse(code.as_str()), Some(code));
        }
        let event = Event::Manifests { generation: "a.3".into(), by: "d".into() };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, r#"{"event":"manifests","generation":"a.3","by":"d"}"#);
        assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), event);
        let g = Gen::parse("\"ff.7\"").unwrap();
        assert_eq!((g.epoch, g.count, g.next().to_string()), (255, 7, "ff.8".into()));
        assert_eq!(Gen::parse("7"), None);
    }

    #[test]
    fn a_listing_says_sizes_and_one_from_an_older_server_reads_as_size_zero() {
        let listed = Listed { name: "c/x".into(), etag: "e".into(), size: 4194321 };
        let json = serde_json::to_string(&listed).unwrap();
        assert_eq!(json, r#"{"name":"c/x","etag":"e","size":4194321}"#);
        assert_eq!(serde_json::from_str::<Listed>(&json).unwrap(), listed);
        let older: ListPage = serde_json::from_str(r#"{"names":[{"name":"c/x","etag":"e"}],"next":null}"#).unwrap();
        assert_eq!(older.names, [Listed { size: 0, ..listed }]);
    }
}
