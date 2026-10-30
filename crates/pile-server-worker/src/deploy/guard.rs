//! The one way this tool reaches Cloudflare: `Guarded::call` with an `Action`.
//!
//! It runs on Sahil's main Cloudflare account, which holds other sites and the bucket his
//! journal syncs through (`pile-j0urnal1`). The token it needs (*Workers Scripts Edit*, *Workers
//! R2 Storage Edit*) is account-wide: it could replace or delete any Worker, any bucket. So the
//! token alone keeps nothing safe; **this guard is what keeps his other Workers and buckets
//! out of reach**, by construction rather than by care:
//!
//! - an `Action` names the resource kind, its name and the verb (`Verb`); the client builds the
//!   method and path from it. There's no free-form path, so there's no call this module
//!   doesn't know the target of;
//! - every named resource an action touches (a bucket, a script; a script's bindings, as
//!   `Bind`) must be `pile-poc-<lowercase letters, digits, ->` (`is_poc`), or the call is
//!   refused **before anything is sent**. Reads of a named resource too. Account-level reads
//!   are their own actions: the workers.dev subdomain, the buckets *whose names contain
//!   `pile-poc-`* (Cloudflare filters; the callers filter again), the scripts, the Durable
//!   Object namespaces;
//! - the workers.dev subdomain is only ever read: no action can create or change it;
//! - a bucket lock may only be an `Age` rule of at most a day (`MAX_LOCK_AGE`); `Indefinite`
//!   and dates are refused, so no test can leave an object nobody may delete;
//! - a script's bindings are a closed set: its own R2 bucket (a `pile-poc-*` one), its own
//!   Durable Object class (whose namespace Cloudflare names after the script, and which no
//!   other script's binding can reach without naming that script, which `Binding` can't
//!   express) and plain text;
//! - every call sent is counted (`calls`), so a run can say what it cost;
//! - the credentials (`Credentials`) are `Secret`s: their `Debug` and `Display` say
//!   `[redacted]`, and anything Cloudflare or the network says is scrubbed of them before it
//!   becomes a `Failure`. They're never printed, logged or written.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use super::bundle::Module;

/// Every name this tool makes, binds or removes starts so.
pub const PREFIX: &str = "pile-poc-";

/// The longest lock a POC bucket may get: a day (R2's bucket locks take any age,
/// <https://developers.cloudflare.com/r2/buckets/bucket-locks/>).
pub const MAX_LOCK_AGE: u64 = 86_400;

/// Cloudflare's REST API.
pub const API: &str = "https://api.cloudflare.com/client/v4";

/// Whether `name` is one of the POC's: `pile-poc-` and at least one lowercase letter, digit or
/// `-`, at most 63 characters (a bucket's and a Worker's limit). `pile-j0urnal1`, `pile-api`,
/// `Pile-poc-x` and `pile-poc-` aren't.
pub fn is_poc(name: &str) -> bool {
    name.len() <= 63
        && name
            .strip_prefix(PREFIX)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

/// A credential. It says `[redacted]` however it's shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Where the credentials came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Environment,
    File(PathBuf),
    /// Some from each.
    Both(PathBuf),
}

/// The account and an API token for it, as `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_API_TOKEN`
/// give them. The account id is kept as secret as the token: it's in every path, and nothing
/// here needs to show it.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub account: Secret,
    pub token: Secret,
    pub source: Source,
}

/// What the token needs, for the person making it.
pub const PERMISSIONS: &str = "Account · Workers Scripts · Edit, Account · Workers R2 Storage · Edit, \
     Account · Account Analytics · Read (the Phase 0 suite's CPU time; optional)";

/// The credentials aren't all there: which, and where they were looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub account: bool,
    pub token: bool,
    /// Set but not well formed (never shown).
    pub malformed: Vec<&'static str>,
    pub file: PathBuf,
    pub file_found: bool,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut missing = Vec::new();
        if self.account {
            missing.push("CLOUDFLARE_ACCOUNT_ID");
        }
        if self.token {
            missing.push("CLOUDFLARE_API_TOKEN");
        }
        if !missing.is_empty() {
            writeln!(
                f,
                "No Cloudflare credentials: {} {} set in the environment, and {} {}.",
                missing.join(" and "),
                if missing.len() == 1 { "isn't" } else { "aren't" },
                self.file.display(),
                if self.file_found { "doesn't have them either" } else { "doesn't exist" },
            )?;
        }
        for what in &self.malformed {
            writeln!(f, "{what} is set but isn't well formed (its value isn't shown).")?;
        }
        write!(
            f,
            "Put these in {} (KEY=value lines, chmod 600), or in the environment:\n  \
             CLOUDFLARE_ACCOUNT_ID=<the account's id: 32 hex digits>\n  \
             CLOUDFLARE_API_TOKEN=<an account API token>\n\
             The token needs: {PERMISSIONS}.",
            self.file.display()
        )
    }
}

/// `KEY=value` lines; blank lines, `#` comments and a leading `export ` are fine, as are
/// quotes around the value.
fn read_env_file(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(value);
            Some((key.trim().to_owned(), value.to_owned()))
        })
        .collect()
}

impl Credentials {
    /// `~/.config/pile-poc/cloudflare.env`.
    pub fn default_file() -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".config/pile-poc/cloudflare.env")
    }

    /// From the environment, else from `default_file`.
    pub fn load() -> Result<Credentials, Missing> {
        Credentials::from_sources(|key| std::env::var(key).ok(), &Credentials::default_file())
    }

    /// Each from `env`, else from `file`.
    pub fn from_sources(env: impl Fn(&str) -> Option<String>, file: &Path) -> Result<Credentials, Missing> {
        let text = std::fs::read_to_string(file).ok();
        let lines = text.as_deref().map(read_env_file).unwrap_or_default();
        let from_file = |key: &str| lines.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        let get = |key: &str| match env(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
            Some(value) => Some((value, false)),
            None => from_file(key).filter(|v| !v.is_empty()).map(|v| (v, true)),
        };
        let account = get("CLOUDFLARE_ACCOUNT_ID");
        let token = get("CLOUDFLARE_API_TOKEN");
        let mut malformed = Vec::new();
        if let Some((account, _)) = &account
            && !(account.len() == 32 && account.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            malformed.push("CLOUDFLARE_ACCOUNT_ID");
        }
        if let Some((token, _)) = &token
            && !token.bytes().all(|b| b.is_ascii_graphic())
        {
            malformed.push("CLOUDFLARE_API_TOKEN");
        }
        match (account, token) {
            (Some((account, a_file)), Some((token, t_file))) if malformed.is_empty() => Ok(Credentials {
                account: Secret(account.to_ascii_lowercase()),
                token: Secret(token),
                source: match (a_file, t_file) {
                    (false, false) => Source::Environment,
                    (true, true) => Source::File(file.to_owned()),
                    _ => Source::Both(file.to_owned()),
                },
            }),
            (account, token) => Err(Missing {
                account: account.is_none(),
                token: token.is_none(),
                malformed,
                file: file.to_owned(),
                file_found: text.is_some(),
            }),
        }
    }
}

/// What an action does to what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Read,
    Create,
    Modify,
    /// A script's binding to it.
    Bind,
    Lock,
    Delete,
}

/// What kind of thing a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bucket,
    Script,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::Bucket => "bucket",
            Kind::Script => "Worker",
        })
    }
}

/// When a lock rule lets go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    /// This many seconds after each object was written.
    Age(u64),
    /// At this date (RFC 3339).
    Date(String),
    Indefinite,
}

/// One of a bucket's lock rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockRule {
    pub id: String,
    pub prefix: String,
    pub condition: Condition,
}

impl LockRule {
    fn json(&self) -> Value {
        let condition = match &self.condition {
            Condition::Age(seconds) => json!({ "type": "Age", "maxAgeSeconds": seconds }),
            Condition::Date(date) => json!({ "type": "Date", "date": date }),
            Condition::Indefinite => json!({ "type": "Indefinite" }),
        };
        json!({ "id": self.id, "enabled": true, "prefix": self.prefix, "condition": condition })
    }
}

/// A script's binding: what the Worker reaches, by the name its code uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    R2 { name: String, bucket: String },
    /// A class of the script's own: the namespace is the script's.
    DurableObject { name: String, class: String },
    PlainText { name: String, text: String },
    /// Text the dashboard doesn't show (a `secret_text` binding).
    SecretText { name: String, text: Secret },
}

impl Binding {
    fn json(&self) -> Value {
        match self {
            Binding::R2 { name, bucket } => json!({ "type": "r2_bucket", "name": name, "bucket_name": bucket }),
            Binding::DurableObject { name, class } => {
                json!({ "type": "durable_object_namespace", "name": name, "class_name": class })
            }
            Binding::PlainText { name, text } => json!({ "type": "plain_text", "name": name, "text": text }),
            Binding::SecretText { name, text } => json!({ "type": "secret_text", "name": name, "text": text.expose() }),
        }
    }
}

/// A script, as uploaded: its modules and how it runs.
#[derive(Clone, Debug)]
pub struct Upload {
    pub main_module: String,
    pub compatibility_date: String,
    pub bindings: Vec<Binding>,
    /// The Durable Object classes it adds, SQLite-backed (the free plan's kind), under this
    /// migration tag.
    pub migration: Option<(String, Vec<String>)>,
    pub modules: Vec<Module>,
}

impl Upload {
    /// The upload's `metadata` part.
    pub fn metadata(&self) -> Value {
        let mut metadata = json!({
            "main_module": self.main_module,
            "compatibility_date": self.compatibility_date,
            "bindings": self.bindings.iter().map(Binding::json).collect::<Vec<_>>(),
        });
        if let Some((tag, classes)) = &self.migration {
            metadata["migrations"] = json!({ "new_tag": tag, "new_sqlite_classes": classes });
        }
        metadata
    }

    /// The multipart body and its boundary: the metadata, then each module as its own part.
    fn multipart(&self) -> Result<(String, Vec<u8>), Failure> {
        let boundary = format!("pile-poc-{}", pile_protocol::hex(&random::<16>()?));
        let mut body = Vec::new();
        let mut part = |name: &str, content_type: &str, bytes: &[u8]| {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{name}\"\r\n\
                     Content-Type: {content_type}\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        };
        part("metadata", "application/json", self.metadata().to_string().as_bytes());
        for module in &self.modules {
            part(&module.name, module.content_type, &module.bytes);
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        Ok((boundary, body))
    }
}

/// Everything this tool asks of Cloudflare.
#[derive(Clone, Debug)]
pub enum Action<'a> {
    /// The account's workers.dev subdomain (`<it>.workers.dev`).
    ReadSubdomain,
    /// The account's buckets whose names contain `pile-poc-`, a page.
    ListBuckets { cursor: Option<&'a str> },
    /// The account's Worker scripts.
    ListScripts,
    /// The account's Durable Object namespaces, a page.
    ListNamespaces { page: u32 },
    CreateBucket(&'a str),
    /// Whether the bucket is there (its settings).
    ReadBucket(&'a str),
    ReadLock(&'a str),
    /// Replaces the bucket's lock rules (none: unlocked).
    SetLock { bucket: &'a str, rules: &'a [LockRule] },
    ListObjects { bucket: &'a str, prefix: Option<&'a str>, cursor: Option<&'a str> },
    GetObject { bucket: &'a str, key: &'a str },
    DeleteObject { bucket: &'a str, key: &'a str },
    DeleteBucket(&'a str),
    /// Creates the script, or replaces it.
    UploadScript { script: &'a str, upload: &'a Upload },
    /// The script's own `<script>.<subdomain>.workers.dev` route, on.
    EnableWorkersDev(&'a str),
    /// The script and the Durable Object namespaces it implements.
    DeleteScript(&'a str),
    /// The script's invocations between two times (RFC 3339), one row a second and outcome:
    /// requests, errors, CPU time (sum, quantiles, max, min), wall time, response body sizes,
    /// the sampling interval (GraphQL Analytics, `workersInvocationsAdaptive`).
    Invocations { script: &'a str, since: &'a str, until: &'a str },
}

impl Action<'_> {
    /// Each named thing the action touches, and how.
    pub fn touches(&self) -> Vec<(Verb, Kind, &str)> {
        use Action::*;
        match self {
            ReadSubdomain | ListBuckets { .. } | ListScripts | ListNamespaces { .. } => Vec::new(),
            CreateBucket(b) => vec![(Verb::Create, Kind::Bucket, b)],
            ReadBucket(b) => vec![(Verb::Read, Kind::Bucket, b)],
            ReadLock(b) => vec![(Verb::Read, Kind::Bucket, b)],
            SetLock { bucket, .. } => vec![(Verb::Lock, Kind::Bucket, bucket)],
            ListObjects { bucket, .. } | GetObject { bucket, .. } => vec![(Verb::Read, Kind::Bucket, bucket)],
            DeleteObject { bucket, .. } | DeleteBucket(bucket) => vec![(Verb::Delete, Kind::Bucket, bucket)],
            UploadScript { script, upload } => {
                let mut touched = vec![(Verb::Create, Kind::Script, *script)];
                touched.extend(upload.bindings.iter().filter_map(|b| match b {
                    Binding::R2 { bucket, .. } => Some((Verb::Bind, Kind::Bucket, bucket.as_str())),
                    Binding::DurableObject { .. } | Binding::PlainText { .. } | Binding::SecretText { .. } => None,
                }));
                touched
            }
            EnableWorkersDev(s) => vec![(Verb::Modify, Kind::Script, s)],
            DeleteScript(s) => vec![(Verb::Delete, Kind::Script, s)],
            Invocations { script, .. } => vec![(Verb::Read, Kind::Script, script)],
        }
    }

    /// Why the guard refuses it, if it does.
    pub fn refusal(&self) -> Option<String> {
        for (verb, kind, name) in self.touches() {
            if !is_poc(name) {
                return Some(format!("{verb:?} the {kind} {name:?}: only {PREFIX}* names are this tool's"));
            }
        }
        if let Action::SetLock { bucket, rules } = self {
            for rule in *rules {
                match rule.condition {
                    Condition::Age(seconds) if (1..=MAX_LOCK_AGE).contains(&seconds) => {}
                    ref other => {
                        return Some(format!(
                            "a lock on {bucket} that's {other:?}: only an Age of at most {MAX_LOCK_AGE} s, so \
                             nothing stays undeletable for longer than a day"
                        ));
                    }
                }
            }
        }
        None
    }
}

/// Why a call didn't do what it asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The guard said no; nothing was sent.
    Refused(String),
    /// No answer came.
    Network(String),
    /// Cloudflare answered no: the HTTP status, and its errors (code, message).
    Api { status: u16, errors: Vec<(i64, String)> },
}

impl Failure {
    pub fn status(&self) -> Option<u16> {
        match self {
            Failure::Api { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Refused(why) => write!(f, "refused before anything was sent: {why}"),
            Failure::Network(e) => write!(f, "couldn't reach Cloudflare ({e})"),
            Failure::Api { status, errors } if errors.is_empty() => write!(f, "Cloudflare said HTTP {status}"),
            Failure::Api { status, errors } => {
                let said: Vec<String> = errors.iter().map(|(code, message)| format!("{message} ({code})")).collect();
                write!(f, "Cloudflare said HTTP {status}: {}", said.join("; "))
            }
        }
    }
}

impl std::error::Error for Failure {}

/// What Cloudflare answered.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub bytes: Vec<u8>,
    /// The body as JSON; `null` if it isn't.
    pub json: Value,
}

impl Answer {
    /// The envelope's `result`.
    pub fn result(&self) -> &Value {
        &self.json["result"]
    }

    /// The envelope's `result_info` (pages, cursors).
    pub fn info(&self) -> &Value {
        &self.json["result_info"]
    }
}

fn random<const N: usize>() -> Result<[u8; N], Failure> {
    let mut bytes = [0u8; N];
    getrandom::getrandom(&mut bytes).map_err(|e| Failure::Network(format!("no randomness: {e}")))?;
    Ok(bytes)
}

/// Whether `url` is plain http to this machine: `http://`, then exactly `127.0.0.1` or
/// `localhost` and a port, then nothing but a path. Read as a URL is (the authority ends at the
/// first `/`), so `127.0.0.1.example.com`, `127.0.0.1:1@example.com` and the like aren't.
pub fn on_this_machine(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    if !rest.bytes().all(|b| b.is_ascii_graphic()) || rest.contains(['\\', '?', '#']) {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or_default();
    let Some((host, port)) = authority.split_once(':') else {
        return false;
    };
    matches!(host, "127.0.0.1" | "localhost") && port.parse::<u16>().is_ok_and(|p| p > 0) && !port.starts_with('+')
}

/// Percent-encodes all but RFC 3986's unreserved characters, and `/` too unless `slashes`
/// (an object's key goes in its path with its slashes as they are, per the API's reference).
fn encode(text: &str, slashes: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') || (slashes && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

enum Payload {
    None,
    Json(Value),
    Multipart(String, Vec<u8>),
}

/// The only client: every call is an `Action`, checked before it's sent, counted once sent.
pub struct Guarded {
    api: String,
    credentials: Credentials,
    http: ureq::Agent,
    calls: AtomicU64,
}

impl fmt::Debug for Guarded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Guarded").field("api", &self.api).field("calls", &self.calls()).finish_non_exhaustive()
    }
}

/// An HTTPS client with the system's trust store, answering every status as a response.
pub(crate) fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into()
}

impl Guarded {
    /// Cloudflare's API.
    pub fn new(credentials: Credentials) -> Guarded {
        Guarded { api: API.into(), credentials, http: agent(), calls: AtomicU64::new(0) }
    }

    /// A stand-in for Cloudflare on this machine (tests): `http://127.0.0.1:<port>/…` or
    /// `http://localhost:<port>/…` only, the host read as the URL's own (no user info, nothing
    /// after it), so the token can't be sent anywhere but Cloudflare or here.
    pub fn stand_in(api: &str, credentials: Credentials) -> Result<Guarded, Failure> {
        if !on_this_machine(api) {
            return Err(Failure::Refused(format!("{api:?} isn't Cloudflare or a stand-in on this machine")));
        }
        Ok(Guarded { api: api.trim_end_matches('/').into(), credentials, http: agent(), calls: AtomicU64::new(0) })
    }

    /// The calls sent so far (refused ones never are).
    pub fn calls(&self) -> u64 {
        self.calls.load(Ordering::Relaxed)
    }

    /// `text` without the credentials in it.
    fn scrub(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for secret in [&self.credentials.token, &self.credentials.account] {
            if !secret.expose().is_empty() {
                text = text.replace(secret.expose(), "[redacted]");
            }
        }
        text
    }

    fn request(&self, action: &Action) -> Result<(&'static str, String, Payload), Failure> {
        use Action::*;
        let a = format!("/accounts/{}", self.credentials.account.expose());
        let cursor = |c: &Option<&str>| c.map(|c| format!("&cursor={}", encode(c, false))).unwrap_or_default();
        Ok(match action {
            ReadSubdomain => ("GET", format!("{a}/workers/subdomain"), Payload::None),
            ListBuckets { cursor: c } => {
                ("GET", format!("{a}/r2/buckets?name_contains={PREFIX}&per_page=1000{}", cursor(c)), Payload::None)
            }
            ListScripts => ("GET", format!("{a}/workers/scripts"), Payload::None),
            ListNamespaces { page } => {
                ("GET", format!("{a}/workers/durable_objects/namespaces?per_page=1000&page={page}"), Payload::None)
            }
            CreateBucket(b) => ("POST", format!("{a}/r2/buckets"), Payload::Json(json!({ "name": b }))),
            ReadBucket(b) => ("GET", format!("{a}/r2/buckets/{b}"), Payload::None),
            ReadLock(b) => ("GET", format!("{a}/r2/buckets/{b}/lock"), Payload::None),
            SetLock { bucket, rules } => (
                "PUT",
                format!("{a}/r2/buckets/{bucket}/lock"),
                Payload::Json(json!({ "rules": rules.iter().map(LockRule::json).collect::<Vec<_>>() })),
            ),
            ListObjects { bucket, prefix, cursor: c } => {
                let prefix = prefix.map(|p| format!("&prefix={}", encode(p, false))).unwrap_or_default();
                ("GET", format!("{a}/r2/buckets/{bucket}/objects?per_page=1000{prefix}{}", cursor(c)), Payload::None)
            }
            GetObject { bucket, key } => ("GET", format!("{a}/r2/buckets/{bucket}/objects/{}", encode(key, true)), Payload::None),
            DeleteObject { bucket, key } => {
                ("DELETE", format!("{a}/r2/buckets/{bucket}/objects/{}", encode(key, true)), Payload::None)
            }
            DeleteBucket(b) => ("DELETE", format!("{a}/r2/buckets/{b}"), Payload::None),
            UploadScript { script, upload } => {
                let (boundary, body) = upload.multipart()?;
                ("PUT", format!("{a}/workers/scripts/{script}"), Payload::Multipart(boundary, body))
            }
            EnableWorkersDev(s) => ("POST", format!("{a}/workers/scripts/{s}/subdomain"), Payload::Json(json!({ "enabled": true }))),
            DeleteScript(s) => ("DELETE", format!("{a}/workers/scripts/{s}?force=true"), Payload::None),
            Invocations { script, since, until } => {
                let query = "query Invocations($account: string, $script: string, $since: string, $until: string) { \
                     viewer { accounts(filter: {accountTag: $account}) { \
                     workersInvocationsAdaptive(limit: 2000, orderBy: [datetime_ASC], filter: {scriptName: $script, datetime_geq: $since, datetime_leq: $until}) { \
                     sum { requests errors cpuTimeUs responseBodySize } quantiles { cpuTimeP50 cpuTimeP99 } \
                     max { cpuTime wallTime responseBodySize } min { cpuTime responseBodySize } avg { sampleInterval } \
                     dimensions { datetime status } } } } }";
                let variables =
                    json!({ "account": self.credentials.account.expose(), "script": script, "since": since, "until": until });
                ("POST", "/graphql".to_owned(), Payload::Json(json!({ "query": query, "variables": variables })))
            }
        })
    }

    /// Sends `action` if the guard allows it: Cloudflare's answer, or why not.
    pub fn call(&self, action: &Action) -> Result<Answer, Failure> {
        if let Some(why) = action.refusal() {
            return Err(Failure::Refused(why));
        }
        let (method, path, payload) = self.request(action)?;
        let url = format!("{}{path}", self.api);
        let auth = format!("Bearer {}", self.credentials.token.expose());
        self.calls.fetch_add(1, Ordering::Relaxed);
        let sent = match (method, payload) {
            ("GET", _) => self.http.get(&url).header("Authorization", &auth).call(),
            ("DELETE", _) => self.http.delete(&url).header("Authorization", &auth).call(),
            (method, payload) => {
                let (content_type, body) = match payload {
                    Payload::None => ("application/json".to_owned(), Vec::new()),
                    Payload::Json(value) => ("application/json".to_owned(), value.to_string().into_bytes()),
                    Payload::Multipart(boundary, body) => (format!("multipart/form-data; boundary={boundary}"), body),
                };
                let request = if method == "PUT" { self.http.put(&url) } else { self.http.post(&url) };
                request.header("Authorization", &auth).content_type(&content_type).send(&body[..])
            }
        };
        let mut response = sent.map_err(|e| Failure::Network(self.scrub(&e.to_string())))?;
        let status = response.status().as_u16();
        let bytes = response
            .body_mut()
            .with_config()
            .limit(pile_protocol::MAX_BODY)
            .read_to_vec()
            .map_err(|e| Failure::Network(self.scrub(&e.to_string())))?;
        let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if (200..300).contains(&status) && json["success"].as_bool() != Some(false) {
            return Ok(Answer { status, bytes, json });
        }
        let errors = json["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| (e["code"].as_i64().unwrap_or(0), self.scrub(e["message"].as_str().unwrap_or_default())))
            .collect();
        Err(Failure::Api { status, errors })
    }
}
