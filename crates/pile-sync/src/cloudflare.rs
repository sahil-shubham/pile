//! Signing in with Cloudflare to make this device's bucket (`docs/research/sync-release.md` §2.2):
//! OAuth's Authorization Code flow with PKCE, the browser coming back to a loopback address
//! (RFC 8252 §7.3) on pile's own port and path, `REDIRECT`, then a few calls on the account the
//! person picks:
//!
//! 1. the bucket: a new one (`pile-<8 letters>`), or one that's there and empty;
//! 2. an account API token for that bucket only (*Workers R2 Storage Bucket Item Write*), named
//!    for this device: R2's S3 API takes its id as the access key and the SHA-256 of its value
//!    as the secret, since it takes no OAuth token. The bucket is listed with it, whole;
//! 3. last, a lock on `c/` and `o/` (chunks and snapshots, never removed or replaced), so a
//!    leaked key can at worst remove manifests, which the devices write again.
//!
//! Recovering (`Session::recover`) takes, in place of 1, a bucket that holds a pile, with its
//! recovery words' key (`phrase`), which must open it; the token made to look is removed again
//! if it doesn't, and a bucket that was there is never removed.
//!
//! A step that fails takes back the ones before (`Session::undo`). The OAuth token is revoked
//! as soon as that's done (`Session::revoke`); pile keeps only the bucket's key, in the
//! Keychain, as for any bucket.
//!
//! Adding or removing a device asks again, each time (`SignIn::consent`, the token scope
//! alone): the Mac mints the new device a token of its own for the bucket
//! (`Session::invite`), which goes in that device's link, or deletes a device's token
//! (`Session::remove`). No refresh token is kept, so nothing on the Mac can make or delete
//! tokens between those moments. A token whose making can't be confirmed is looked for and
//! removed; one pile can't make sure of is named, for the dashboard (`Failure::LeftBehind`).
//! An add is described before its token is made (`Session::prepare_invite`, which the caller
//! keeps), so a token made as pile quits can be found and removed later (`Session::clean_up`).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rusty_s3::UrlStyle;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::connection::{Connection, Invite, Kit, Minted, Unfinished, opens_pile, r2_endpoint};
use crate::crypto::Keys;
use crate::store::{S3Store, Store, agent};

/// What pile asks Cloudflare for: the accounts (to pick one), R2 (to make the bucket and lock
/// it), and making account tokens (the bucket's key). No `offline_access`: nothing outlives
/// the sign-in.
pub const SCOPES: [&str; 3] = [
    "account-settings.read",
    "workers-r2.write",
    "account-api-tokens.write",
];

/// What adding or removing a device asks for: account tokens (the device's key), and R2 (to
/// lock the devices' notes on a bucket locked before they were, `Session::lock_history`); the
/// account and the bucket are the connection's.
pub const DEVICE_SCOPES: [&str; 2] = ["account-api-tokens.write", "workers-r2.write"];

/// What finishing a move onto pile's server asks for (`crate::moving`): deleting the bucket's
/// tokens pile made, nothing else.
pub const TOKEN_SCOPES: [&str; 1] = ["account-api-tokens.write"];

/// The port the browser comes back to: one, fixed, as Cloudflare matches a client's redirect
/// exactly. Unassigned at IANA (47101–47556, checked 2026-10-25), not Wrangler's 8976, and
/// below macOS's ephemeral ports (49152–65535), so no outgoing connection holds it.
pub const PORT: u16 = 47321;

/// The path the browser comes back to on the loopback address: pile's, not a generic one.
pub const CALLBACK: &str = "/pile/oauth/callback";

/// The redirect URL to register on pile's OAuth client.
pub const REDIRECT: &str = "http://127.0.0.1:47321/pile/oauth/callback";

/// The permission group a device's token gets, on its bucket only.
const BUCKET_ITEM_WRITE: &str = "Workers R2 Storage Bucket Item Write";

/// Where Cloudflare is: the real one (`Cloudflare::new`), or a test's stand-in.
#[derive(Clone, Debug)]
pub struct Cloudflare {
    /// The OAuth client's id (a public client: PKCE, no secret).
    pub client_id: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    /// The REST API's base, `…/client/v4`.
    pub api: String,
    /// The loopback port the browser comes back to (`PORT`); a test's stand-in uses 0, any
    /// free one.
    pub port: u16,
    /// The S3 endpoint of an account's buckets, when not R2's: a test's stand-in (a plain-http
    /// fake S3, or a `file://` folder).
    pub s3_endpoint: Option<String>,
    /// Where every Worker answers, when not on workers.dev: a test's stand-in.
    pub workers_dev: Option<String>,
}

impl Cloudflare {
    pub fn new(client_id: &str) -> Cloudflare {
        Cloudflare {
            client_id: client_id.to_owned(),
            authorize: "https://dash.cloudflare.com/oauth2/auth".into(),
            token: "https://dash.cloudflare.com/oauth2/token".into(),
            revoke: "https://dash.cloudflare.com/oauth2/revoke".into(),
            api: "https://api.cloudflare.com/client/v4".into(),
            port: PORT,
            s3_endpoint: None,
            workers_dev: None,
        }
    }

    /// pile's OAuth client, if this build has one: `PILE_CLOUDFLARE_CLIENT_ID` in the
    /// environment, else as it was when pile was built. `PILE_CLOUDFLARE_PORT` changes the
    /// port, should 47321 be taken for good on this Mac (the client's redirect must name it).
    pub fn configured() -> Option<Cloudflare> {
        let id = std::env::var("PILE_CLOUDFLARE_CLIENT_ID")
            .ok()
            .or_else(|| option_env!("PILE_CLOUDFLARE_CLIENT_ID").map(str::to_owned))
            .filter(|id| !id.trim().is_empty())?;
        let mut cloudflare = Cloudflare::new(id.trim());
        cloudflare.port = port_setting(
            std::env::var("PILE_CLOUDFLARE_PORT")
                .ok()
                .or_else(|| option_env!("PILE_CLOUDFLARE_PORT").map(str::to_owned)),
        );
        Some(cloudflare)
    }
}

/// Why signing in or making the bucket stopped, as people read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Cancelled,
    TimedOut,
    /// The browser came back from a sign-in that isn't this one.
    StateMismatch,
    /// Cloudflare's page didn't give pile access: the person said no, or Cloudflare refused.
    Denied(String),
    /// Signed in, but without these scopes.
    MissingScopes(Vec<String>),
    /// R2 isn't on for the account yet.
    NoR2,
    /// The bucket picked holds a pile already: its recovery words, or a device that syncs it,
    /// bring it here.
    BucketInUse(String),
    /// The bucket picked holds something else: pile locks what it writes against removal, so
    /// it takes only an empty bucket.
    BucketNotEmpty(String),
    /// Recovering: the recovery words don't open the pile in this bucket.
    WrongWords(String),
    /// Recovering: this bucket holds no pile.
    NoPile(String),
    /// Another program (or another pile signing in) holds the port Cloudflare comes back to;
    /// no other will do, as the client's redirect names this one.
    PortBusy(u16),
    Network(String),
    Api(String),
    /// The connection's key was entered by hand (the S3 section), not made by pile: there's
    /// no account to make another device's key in, so its link carries this one's.
    NotMinted,
    /// A key pile made may still be in the account, and pile couldn't make sure it's gone:
    /// its name, and what went wrong.
    LeftBehind {
        name: String,
        why: String,
    },
    /// The device's name leaves its key's name longer than Cloudflare takes: at most this
    /// many characters fit.
    NameTooLong(usize),
    /// Setting up pile's server: the account has no workers.dev subdomain, which pile never
    /// makes or changes.
    NoSubdomain,
    /// pile's server, put up or updated, didn't answer as the one uploaded in time: where,
    /// and what it last said.
    NotAnswering(String),
    /// Updating pile's server: none of the accounts signed in to has its Worker.
    NoWorker(String),
}

impl Failure {
    /// Whether the way on is a bucket made by hand (the S3 section), not signing in again.
    pub fn use_s3_instead(&self) -> bool {
        matches!(self, Failure::MissingScopes(_))
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Cancelled => write!(f, "Sign-in cancelled."),
            Failure::TimedOut => write!(
                f,
                "Cloudflare didn't come back to pile in time. Sign in again when you're ready."
            ),
            Failure::StateMismatch => write!(
                f,
                "The browser came back from a different sign-in, so pile ignored it. Sign in again."
            ),
            Failure::PortBusy(port) => write!(
                f,
                "Something else on this Mac is using port {port} (another pile signing in, or \
                 another app), where Cloudflare sends you back to pile. Close it and sign in \
                 again."
            ),
            Failure::Denied(why) => write!(f, "Cloudflare didn't give pile access ({why})."),
            Failure::MissingScopes(scopes) => write!(
                f,
                "Cloudflare signed in without letting pile {}. Make the bucket and its key in \
                 the dashboard instead, and enter them under \"Another S3 bucket…\".",
                scopes
                    .iter()
                    .map(|s| match s.as_str() {
                        "account-settings.read" => "see your accounts",
                        "workers-r2.write" => "make R2 buckets",
                        "account-api-tokens.write" =>
                            "make the bucket's key (an account API token)",
                        "workers-scripts.edit" => "update pile's server (a Worker)",
                        "workers-scripts.admin" => "create pile's server (a Worker)",
                        other => other,
                    })
                    .collect::<Vec<_>>()
                    .join(", or ")
            ),
            Failure::NoR2 => write!(
                f,
                "R2 isn't on for this account yet. Turn it on in the dashboard (R2 → Overview, \
                 free up to 10 GB), then sign in again."
            ),
            Failure::BucketInUse(bucket) => write!(
                f,
                "{bucket} already holds a pile. If it's yours and the devices that synced it \
                 are gone, choose Recover with your recovery words… under the sign-in button. \
                 If one of them still works, add this device from there (Settings → Add a \
                 device…)."
            ),
            Failure::WrongWords(bucket) => write!(
                f,
                "These words don't open the pile in {bucket}. Check them against the kit for \
                 this bucket, or pick another bucket. Nothing was changed."
            ),
            Failure::NoPile(bucket) => write!(
                f,
                "{bucket} doesn't hold a pile. Pick the bucket your kit names. Nothing was \
                 changed."
            ),
            Failure::BucketNotEmpty(bucket) => write!(
                f,
                "{bucket} isn't empty. pile locks what it writes there against removal, so it \
                 takes only an empty bucket: pick another, or a new one."
            ),
            Failure::Network(e) => write!(f, "Couldn't reach Cloudflare ({e})."),
            Failure::Api(e) => write!(f, "Cloudflare said: {e}"),
            Failure::NotMinted => write!(
                f,
                "This bucket's key was entered by hand (under \"Another S3 bucket…\"), so pile \
                 can't make a key for each device: a link carries this device's own key."
            ),
            Failure::NameTooLong(room) => write!(
                f,
                "That name is too long: the device's key is named after it, and Cloudflare takes \
                 key names up to {TOKEN_NAME_MAX} characters, which leaves {room} for the device's \
                 name."
            ),
            Failure::LeftBehind { name, why } => write!(
                f,
                "{why} pile couldn't make sure the key \"{name}\" is gone: if the dashboard \
                 lists it (Manage Account → Account API Tokens), delete it there."
            ),
            Failure::NoSubdomain => write!(
                f,
                "This account has no workers.dev address yet, where pile's server would answer. \
                 Pick one in the dashboard (Workers & Pages → your subdomain), then try again. \
                 Nothing was made."
            ),
            Failure::NotAnswering(why) => write!(
                f,
                "pile's server didn't answer in time ({why}). Nothing of it was kept; try again \
                 in a minute."
            ),
            Failure::NoWorker(name) => write!(
                f,
                "None of the accounts you signed in to has pile's server ({name}). Sign in to \
                 the account you set it up on."
            ),
        }
    }
}

/// A sign-in under way: the browser has Cloudflare's page; this waits for it to come back.
pub struct SignIn {
    cloudflare: Cloudflare,
    listener: TcpListener,
    verifier: String,
    state: String,
    redirect: String,
    /// What it asked for; a token granted less is refused.
    scopes: &'static [&'static str],
}

impl SignIn {
    /// Signing in to make the bucket (`SCOPES`): listens on the loopback address and gives the
    /// page to open in the browser.
    pub fn start(cloudflare: &Cloudflare) -> Result<(SignIn, String), Failure> {
        SignIn::asking(cloudflare, &SCOPES)
    }

    /// Asking to add or remove a device (`DEVICE_SCOPES`), as `start` does.
    pub fn consent(cloudflare: &Cloudflare) -> Result<(SignIn, String), Failure> {
        SignIn::asking(cloudflare, &DEVICE_SCOPES)
    }

    /// Asking to delete the bucket's old tokens as a move onto pile's server finishes
    /// (`TOKEN_SCOPES`), as `start` does.
    pub fn tokens(cloudflare: &Cloudflare) -> Result<(SignIn, String), Failure> {
        SignIn::asking(cloudflare, &TOKEN_SCOPES)
    }

    fn asking(
        cloudflare: &Cloudflare,
        scopes: &'static [&'static str],
    ) -> Result<(SignIn, String), Failure> {
        let listener = TcpListener::bind(("127.0.0.1", cloudflare.port)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                Failure::PortBusy(cloudflare.port)
            } else {
                Failure::Network(format!(
                    "can't listen on 127.0.0.1:{}: {e}",
                    cloudflare.port
                ))
            }
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| Failure::Network(e.to_string()))?
            .port();
        let redirect = format!("http://127.0.0.1:{port}{CALLBACK}");
        let verifier = base64url(&random::<32>()?);
        let state = base64url(&random::<16>()?);
        let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
        let url = format!(
            "{}?{}",
            cloudflare.authorize,
            form(&[
                ("response_type", "code"),
                ("client_id", &cloudflare.client_id),
                ("redirect_uri", &redirect),
                ("scope", &scopes.join(" ")),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ])
        );
        Ok((
            SignIn {
                cloudflare: cloudflare.clone(),
                listener,
                verifier,
                state,
                redirect,
                scopes,
            },
            url,
        ))
    }

    /// The address the browser comes back to.
    pub fn redirect(&self) -> &str {
        &self.redirect
    }

    /// Waits for the browser to come back (until `cancel` is set or `timeout` passes), checks
    /// it's this sign-in's, and trades the code for a token. The listener closes as soon as the
    /// browser is back (or the wait ends). A cancel that comes while the code is being traded
    /// revokes the token it gets: nobody is left to use it.
    pub fn finish(self, cancel: &AtomicBool, timeout: Duration) -> Result<Session, Failure> {
        let code = self.wait(cancel, timeout)?;
        let SignIn {
            cloudflare,
            listener,
            verifier,
            redirect,
            scopes,
            ..
        } = self;
        drop(listener);
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        let http = agent();
        let response = http
            .post(&cloudflare.token)
            .content_type("application/x-www-form-urlencoded")
            .send(form(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &redirect),
                ("client_id", &cloudflare.client_id),
                ("code_verifier", &verifier),
            ]))
            .map_err(|e| Failure::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let body: Value = response
            .into_body()
            .read_to_string()
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let Some(token) = body["access_token"].as_str().filter(|_| status == 200) else {
            return Err(Failure::Denied(oauth_error(&body, status)));
        };
        let session = Session {
            cloudflare,
            token: token.to_owned(),
            http,
        };
        if cancel.load(Ordering::Relaxed) {
            session.revoke();
            return Err(Failure::Cancelled);
        }
        // Cloudflare says which scopes it granted; one left out is known now, not at the call
        // that needs it.
        if let Some(granted) = body["scope"].as_str() {
            let granted: Vec<&str> = granted.split_whitespace().collect();
            let missing: Vec<String> = scopes
                .iter()
                .filter(|s| !granted.contains(s))
                .map(|s| (*s).to_owned())
                .collect();
            if !missing.is_empty() {
                session.revoke();
                return Err(Failure::MissingScopes(missing));
            }
        }
        Ok(session)
    }

    fn wait(&self, cancel: &AtomicBool, timeout: Duration) -> Result<String, Failure> {
        self.listener
            .set_nonblocking(true)
            .map_err(|e| Failure::Network(e.to_string()))?;
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(Failure::TimedOut);
            }
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(e) => return Err(Failure::Network(e.to_string())),
            };
            let Some((method, target)) = request_target(&mut stream) else {
                continue;
            };
            let (path, query) = target.split_once('?').unwrap_or((&target, ""));
            if method != "GET" || path != CALLBACK {
                // A favicon, or anything else the browser (or anything local) asks for.
                reply(&mut stream, 404, "Not here.");
                continue;
            }
            let params = parse_form(query);
            let param = |name: &str| {
                params
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.as_str())
            };
            if param("state") != Some(self.state.as_str()) {
                reply(
                    &mut stream,
                    400,
                    "This isn't the sign-in pile started. Go back to pile and sign in again.",
                );
                return Err(Failure::StateMismatch);
            }
            if let Some(error) = param("error") {
                reply(
                    &mut stream,
                    200,
                    "pile didn't get access. You can close this tab and go back to pile.",
                );
                let why = param("error_description").unwrap_or(error);
                return Err(Failure::Denied(why.to_owned()));
            }
            let Some(code) = param("code").filter(|c| !c.is_empty()) else {
                reply(
                    &mut stream,
                    400,
                    "Cloudflare sent no code. Go back to pile.",
                );
                return Err(Failure::Denied("no code came back".into()));
            };
            reply(
                &mut stream,
                200,
                "Signed in. You can close this tab and go back to pile.",
            );
            return Ok(code.to_owned());
        }
    }
}

/// A Cloudflare account the person can make buckets in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
}

/// Which bucket to sync through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bucket {
    /// A new one, named `pile-<8 letters>`.
    New,
    Existing(String),
}

/// What `Session::make` made.
#[derive(Debug)]
pub struct Made {
    /// The bucket and this device's key for it, with a new encryption key.
    pub connection: Connection,
    /// Whether `c/` and `o/` are locked; why not, if not (the bucket works either way).
    pub locked: Result<(), String>,
    /// How to take it all back, should keeping the connection fail (`Session::undo`).
    pub undo: Undo,
}

/// What `Session::make` changed in the account, to take back.
#[derive(Clone, Debug)]
pub struct Undo {
    account: String,
    bucket: String,
    /// The bucket is pile's own, made by this sign-in.
    created: bool,
    /// The token minted for this device, and its name.
    token: Option<String>,
    token_name: Option<String>,
    /// The bucket's lock rules before pile set its own, if it did.
    rules_before: Option<Vec<Value>>,
}

/// Signed in: the OAuth token, until `revoke`.
pub struct Session {
    cloudflare: Cloudflare,
    token: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Session {
    pub fn accounts(&self) -> Result<Vec<Account>, Failure> {
        let mut out = Vec::new();
        for page in 1.. {
            let body = self.call("GET", &format!("/accounts?per_page=50&page={page}"), None)?;
            let result = body["result"].as_array().cloned().unwrap_or_default();
            out.extend(result.iter().filter_map(|a| {
                Some(Account {
                    id: a["id"].as_str()?.to_owned(),
                    name: a["name"].as_str().unwrap_or_default().to_owned(),
                })
            }));
            let total = body["result_info"]["total_pages"].as_u64().unwrap_or(1);
            if result.is_empty() || page >= total {
                break;
            }
        }
        Ok(out)
    }

    /// The account's buckets, by name.
    pub fn buckets(&self, account: &str) -> Result<Vec<String>, Failure> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut path = format!("/accounts/{account}/r2/buckets?per_page=1000");
            if let Some(cursor) = &cursor {
                path.push_str(&format!("&cursor={}", encode(cursor)));
            }
            let body = self.call("GET", &path, None).map_err(no_r2)?;
            out.extend(
                body["result"]["buckets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["name"].as_str().map(str::to_owned)),
            );
            match body["result_info"]["cursor"]
                .as_str()
                .filter(|c| !c.is_empty())
            {
                Some(next) if cursor.as_deref() != Some(next) => cursor = Some(next.to_owned()),
                _ => break,
            }
        }
        out.sort();
        Ok(out)
    }

    /// Makes (or takes) the bucket and mints this device's key for it, named
    /// `pile · <device> · <date> · <id>` (`token_name`, the device's name shortened to fit);
    /// waits for the key to work (a new token takes a moment on R2)
    /// and, for a bucket that was there, that it's empty; then, last, locks its history. A
    /// step that fails takes back what came before it (`undo`): no token, bucket or lock is
    /// left for a bucket pile didn't take.
    pub fn make(
        &self,
        account: &str,
        bucket: &Bucket,
        device: &str,
        date: &str,
    ) -> Result<Made, Failure> {
        self.take(account, bucket, device, date, None)
    }

    /// Brings back the pile in `bucket` with its recovery words' key (`phrase::key`), when the
    /// devices that synced it are gone: mints this device's key for the bucket as `make` does,
    /// named as `adding` says (`prepare_recovery`, which the caller keeps first, so a token
    /// made just as pile quits can be found later), then requires a pile there that `master`
    /// opens (`opens_pile`), and locks its history as for any bucket that was there. Anything
    /// else takes the new key back again (`NoPile`, `WrongWords`; `LeftBehind` if it couldn't
    /// be removed); the bucket itself is never removed. The connection's kit is saved: the
    /// words were just typed.
    pub fn recover(
        &self,
        account: &str,
        bucket: &str,
        master: &[u8; 32],
        adding: &Unfinished,
        date: &str,
    ) -> Result<Made, Failure> {
        self.take(
            account,
            &Bucket::Existing(bucket.to_owned()),
            &adding.device,
            date,
            Some((master, &adding.name)),
        )
    }

    fn take(
        &self,
        account: &str,
        bucket: &Bucket,
        device: &str,
        date: &str,
        recovering: Option<(&[u8; 32], &str)>,
    ) -> Result<Made, Failure> {
        let endpoint = match &self.cloudflare.s3_endpoint {
            Some(endpoint) => endpoint.clone(),
            None => r2_endpoint(account).map_err(|e| Failure::Api(e.to_string()))?,
        };
        let name = match bucket {
            Bucket::Existing(name) => name.clone(),
            Bucket::New => {
                let name = new_bucket_name()?;
                self.call(
                    "POST",
                    &format!("/accounts/{account}/r2/buckets"),
                    Some(json!({ "name": name })),
                )
                .map_err(no_r2)?;
                name
            }
        };
        let mut undo = Undo {
            account: account.to_owned(),
            bucket: name.clone(),
            created: *bucket == Bucket::New,
            token: None,
            token_name: None,
            rules_before: None,
        };
        let made = self.mint(&mut undo, &endpoint, device, date, recovering);
        let connection = match made {
            Ok(connection) => connection,
            // Taken back; a token that couldn't be removed is named, for the dashboard.
            Err(failure) => {
                return Err(match self.undo(&undo) {
                    Ok(()) => failure,
                    Err(Failure::LeftBehind { name, why }) => Failure::LeftBehind {
                        name,
                        why: format!(
                            "{} {why}",
                            failure.to_string().trim_end_matches(" Nothing was changed.")
                        ),
                    },
                    Err(other) => other,
                });
            }
        };
        let locked = self.lock(&mut undo);
        Ok(Made {
            connection,
            locked,
            undo,
        })
    }

    /// The token for `undo.bucket` and the connection through it, once it works and the
    /// bucket is one pile takes: an empty one, or, recovering (a pile's key and the token's
    /// name, `prepare_recovery`), one holding the pile that key opens. What it makes goes in
    /// `undo`.
    fn mint(
        &self,
        undo: &mut Undo,
        endpoint: &str,
        device: &str,
        date: &str,
        recovering: Option<(&[u8; 32], &str)>,
    ) -> Result<Connection, Failure> {
        let (account, name) = (undo.account.clone(), undo.bucket.clone());
        let token_name = match recovering {
            Some((_, named)) => named.to_owned(),
            // The computer's name, as much of it as the token's name has room for.
            None => {
                let short: String = device.chars().take(device_name_room(date)).collect();
                token_name(&short, date, &add_id()?)
            }
        };
        let master = recovering.map(|(master, _)| master);
        let (id, secret) = self.new_token(&account, &name, &token_name)?;
        undo.token = Some(id.clone());
        undo.token_name = Some(token_name.clone());
        let mut connection = Connection::s3(
            &r2_endpoint(&account).map_err(|e| Failure::Api(e.to_string()))?,
            "auto",
            &name,
            &id,
            &secret,
        )
        .map_err(|e| Failure::Api(e.to_string()))?;
        connection.endpoint = endpoint.to_owned();
        connection.minted = Some(Minted {
            account,
            name: token_name,
        });
        // Everything in it, whatever the prefix: pile locks `c/` and `o/` for good, so it
        // takes no bucket that holds anything but its own pile.
        let held = self.usable(&connection, "")?;
        let pile = held
            .iter()
            .any(|n| n.starts_with("m/") || n.starts_with("j/"));
        let Some(master) = master else {
            if pile {
                return Err(Failure::BucketInUse(name));
            }
            if !held.is_empty() {
                return Err(Failure::BucketNotEmpty(name));
            }
            return Ok(connection);
        };
        if !pile {
            return Err(Failure::NoPile(name));
        }
        let connection = connection.with_master(master);
        let opens = opens_pile(self.store_of(&connection)?.as_ref(), &Keys::new(master))
            .map_err(|e| Failure::Api(e.to_string()))?;
        if !opens {
            return Err(Failure::WrongWords(name));
        }
        Ok(Connection {
            kit: Some(Kit {
                saved: date.to_owned(),
                device: device.to_owned(),
            }),
            ..connection
        })
    }

    /// Mints a token named `name` for `bucket` alone (*Workers R2 Storage Bucket Item Write*:
    /// reading and writing its objects, nothing on the account): its id, and the S3 secret
    /// made from its value. Should Cloudflare's answer be lost on the way, the token of that
    /// name (no other has it: `token_name`'s id) is looked for and removed, so no key is left
    /// that no device holds; if pile can't tell, it says which name to look for.
    fn new_token(
        &self,
        account: &str,
        bucket: &str,
        name: &str,
    ) -> Result<(String, String), Failure> {
        let group = self
            .call(
                "GET",
                &format!(
                    "/accounts/{account}/tokens/permission_groups?name={}",
                    encode(BUCKET_ITEM_WRITE)
                ),
                None,
            )
            .map_err(tokens_scope)?;
        let Some(group) = group["result"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|g| g["name"].as_str() == Some(BUCKET_ITEM_WRITE))
            .and_then(|g| g["id"].as_str())
        else {
            return Err(Failure::Api(format!(
                "no \"{BUCKET_ITEM_WRITE}\" permission for account tokens"
            )));
        };
        let made = self.call(
            "POST",
            &format!("/accounts/{account}/tokens"),
            Some(json!({
                "name": name,
                "policies": [{
                    "effect": "allow",
                    "resources": {
                        format!("com.cloudflare.edge.r2.bucket.{account}_default_{bucket}"): "*"
                    },
                    "permission_groups": [{ "id": group }],
                }],
            })),
        );
        let token = match made {
            Ok(token) => token,
            Err(failure @ Failure::Network(_)) => {
                return Err(self.lost_answer(account, name, failure));
            }
            Err(failure) => return Err(tokens_scope(failure)),
        };
        let id = token["result"]["id"].as_str().filter(|id| !id.is_empty());
        match (id, token["result"]["value"].as_str()) {
            (Some(id), Some(value)) => Ok((id.to_owned(), hex(&Sha256::digest(value.as_bytes())))),
            (Some(id), None) => Err(self.take_back(
                account,
                id,
                name,
                Failure::Api("the new token came back without its value".into()),
            )),
            (None, _) => Err(self.lost_answer(
                account,
                name,
                Failure::Api("the new token came back without its id".into()),
            )),
        }
    }

    /// The ids of the account's tokens named `name`.
    fn tokens_named(&self, account: &str, name: &str) -> Result<Vec<String>, Failure> {
        Ok(self.tokens(account)?.into_iter().filter(|(_, n)| n == name).map(|(id, _)| id).collect())
    }

    /// The account's tokens: (id, name).
    pub fn tokens(&self, account: &str) -> Result<Vec<(String, String)>, Failure> {
        let mut out = Vec::new();
        for page in 1.. {
            let body = self.call(
                "GET",
                &format!("/accounts/{account}/tokens?per_page=50&page={page}"),
                None,
            )?;
            let result = body["result"].as_array().cloned().unwrap_or_default();
            out.extend(result.iter().filter_map(|t| {
                Some((t["id"].as_str()?.to_owned(), t["name"].as_str().unwrap_or_default().to_owned()))
            }));
            let total = body["result_info"]["total_pages"].as_u64().unwrap_or(1);
            if result.is_empty() || page >= total {
                break;
            }
        }
        Ok(out)
    }

    /// Making the token `name` failed without saying what it made: one of that name (none but
    /// that attempt's has it) is removed. `failure`, or, if pile can't make sure, which name to
    /// look for.
    fn lost_answer(&self, account: &str, name: &str, failure: Failure) -> Failure {
        let left = |why: String| Failure::LeftBehind {
            name: name.to_owned(),
            why,
        };
        let Ok(now) = self.tokens_named(account, name) else {
            return left(failure.to_string());
        };
        for id in &now {
            if let Err(e) = self.remove(account, id) {
                return left(format!("{failure} {e}"));
            }
        }
        failure
    }

    /// `failure` came after the token `id` was made: it's removed, as no device will hold
    /// it. `failure`, or, if the token couldn't be removed, which one to look for.
    fn take_back(&self, account: &str, id: &str, name: &str, failure: Failure) -> Failure {
        match self.remove(account, id) {
            Ok(()) => failure,
            Err(e) => Failure::LeftBehind {
                name: name.to_owned(),
                why: format!("{failure} {e}"),
            },
        }
    }

    /// Another device's own token for the bucket `from` syncs through (this device's
    /// connection, one pile minted), as `prepare_invite` named it, and the connection that
    /// device joins with: `from`'s bucket and encryption key, that token, and nothing of
    /// `from`'s own key or of the devices it added. Returned once the token works (R2 takes a
    /// moment to know a new one); a failure after it was made removes it.
    pub fn invite(&self, from: &Connection, adding: &Unfinished) -> Result<Invited, Failure> {
        let Some(minted) = &from.minted else {
            return Err(Failure::NotMinted);
        };
        let account = &minted.account;
        let name = adding.name.clone();
        let (id, secret) = self.new_token(account, &from.bucket, &name)?;
        let connection = Connection {
            key_id: id.clone(),
            secret,
            minted: Some(Minted {
                account: account.clone(),
                name: name.clone(),
            }),
            invites: Vec::new(),
            unfinished: Vec::new(),
            ..from.clone()
        };
        // A listing only of the devices' notes: it's the key working that's asked, not what
        // the bucket holds.
        if let Err(failure) = self.usable(&connection, "j/") {
            return Err(self.take_back(account, &id, &name, failure));
        }
        Ok(Invited {
            connection,
            invite: Invite {
                token: id,
                name,
                device: adding.device.clone(),
            },
        })
    }

    /// Removes what an add that didn't finish (`adding`, kept in `from`) may have left: the
    /// token bearing its name, whose id no other of pile's tokens has (`token_name`), unless
    /// it's `from`'s own, one it added (`from.invites`) or one in `known` (the devices' tokens
    /// on the bucket). How many went. If the tokens can't be listed, which name to look for.
    pub fn clean_up(
        &self,
        from: &Connection,
        adding: &Unfinished,
        known: &[String],
    ) -> Result<usize, Failure> {
        let Some(minted) = &from.minted else {
            return Err(Failure::NotMinted);
        };
        let account = &minted.account;
        let now = self
            .tokens_named(account, &adding.name)
            .map_err(|e| Failure::LeftBehind {
                name: adding.name.clone(),
                why: format!("pile couldn't list the account's keys ({e})."),
            })?;
        let left = now.iter().filter(|id| {
            **id != from.key_id
                && !known.contains(id)
                && !from.invites.iter().any(|i| &i.token == *id)
        });
        let mut removed = 0;
        for id in left {
            self.remove(account, id).map_err(|e| Failure::LeftBehind {
                name: adding.name.clone(),
                why: format!("pile couldn't remove it ({e})."),
            })?;
            removed += 1;
        }
        Ok(removed)
    }

    /// Deletes the token `token` from `account`: the device holding it can't reach the bucket
    /// from its next request. Nothing in the bucket changes. A token that's gone already
    /// (removed before, or in the dashboard) counts as removed.
    pub fn remove(&self, account: &str, token: &str) -> Result<(), Failure> {
        let (status, body) = self.send(
            "DELETE",
            &format!("/accounts/{account}/tokens/{token}"),
            None,
        )?;
        if status == 404 || (200..300).contains(&status) && body["success"].as_bool() != Some(false)
        {
            return Ok(());
        }
        Err(api_error("DELETE", &format!("/accounts/{account}/tokens/{token}"), status, &body).into())
    }

    /// A key to `bucket` alone, named `name`, in place of `bucket`'s own in `connection` (same
    /// pile's key), once it works: what `make` mints, without making, checking or locking the
    /// bucket. For rehearsing a move on a scratch bucket (`crates/pile/examples/rehearse_mint.rs`);
    /// finishing the move deletes it as it would a device's. Taken back if it doesn't work.
    pub fn rekey(&self, account: &str, connection: &Connection, name: &str) -> Result<Connection, Failure> {
        let (id, secret) = self.new_token(account, &connection.bucket, name)?;
        let rekeyed = Connection {
            key_id: id.clone(),
            secret,
            minted: Some(Minted { account: account.to_owned(), name: name.to_owned() }),
            ..connection.clone()
        };
        if let Err(failure) = self.usable(&rekeyed, "m/") {
            return Err(self.take_back(account, &id, name, failure));
        }
        Ok(rekeyed)
    }

    /// Takes back what `make` did (best effort; each step is tried): the bucket's lock rules
    /// as they were, the token, and a bucket this sign-in made. `LeftBehind`, naming the token,
    /// if it couldn't be removed.
    pub fn undo(&self, undo: &Undo) -> Result<(), Failure> {
        let Undo {
            account, bucket, ..
        } = undo;
        if let Some(rules) = &undo.rules_before {
            let path = format!("/accounts/{account}/r2/buckets/{bucket}/lock");
            if let Err(e) = self.call("PUT", &path, Some(json!({ "rules": rules }))) {
                eprintln!("pile: couldn't take back the lock on {bucket}: {e}");
            }
        }
        let mut left = Ok(());
        if let Some(token) = &undo.token
            && let Err(e) = self.remove(account, token)
        {
            left = Err(Failure::LeftBehind {
                name: undo.token_name.clone().unwrap_or_else(|| token.clone()),
                why: format!("pile couldn't remove it ({e})."),
            });
        }
        if undo.created
            && let Err(e) = self.call(
                "DELETE",
                &format!("/accounts/{account}/r2/buckets/{bucket}"),
                None,
            )
        {
            eprintln!("pile: couldn't remove the bucket {bucket}: {e}");
        }
        left
    }

    /// Lists the bucket (names under `prefix`) through `connection` until the new key works
    /// (R2 takes a moment to know a new token), for up to half a minute. A stand-in's
    /// plain-http or folder endpoint is reached as it is; pile's own connections take https
    /// only.
    fn usable(&self, connection: &Connection, prefix: &str) -> Result<Vec<String>, Failure> {
        let store = self.store_of(connection)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match store.list(prefix) {
                Ok(names) => return Ok(names),
                Err(e) if Instant::now() >= deadline => {
                    return Err(Failure::Api(format!(
                        "the bucket's new key doesn't work: {e}"
                    )));
                }
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        }
    }

    /// The bucket through `connection`: a stand-in's plain-http or folder endpoint as it is.
    fn store_of(&self, connection: &Connection) -> Result<Box<dyn Store>, Failure> {
        if connection.endpoint.starts_with("file://") {
            connection.store()
        } else {
            S3Store::new(
                &connection.endpoint,
                connection.region(),
                if connection.virtual_host {
                    UrlStyle::VirtualHost
                } else {
                    UrlStyle::Path
                },
                &connection.bucket,
                &connection.key_id,
                &connection.secret,
            )
            .map(|s| Box::new(s) as Box<dyn Store>)
        }
        .map_err(|e| Failure::Api(e.to_string()))
    }

    /// Locks `c/`, `o/` and `j/` for good (`PILE_LOCKS`). The bucket's other rules stay
    /// (setting the rules replaces them all); a rule under pile's id stays only if it's exactly
    /// pile's (enabled, that prefix, indefinite), else pile's takes its place. The rules before
    /// go in `undo`.
    fn lock(&self, undo: &mut Undo) -> Result<(), String> {
        let path = format!("/accounts/{}/r2/buckets/{}/lock", undo.account, undo.bucket);
        let before: Vec<Value> = match self.call("GET", &path, None) {
            Ok(body) => body["result"]["rules"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
            // A new bucket has none to keep.
            Err(_) if undo.created => Vec::new(),
            Err(e) => return Err(e.to_string()),
        };
        let rules = with_pile_locks(&before);
        if rules == before {
            return Ok(());
        }
        // Kept before the call: one that went through though its answer was lost is taken
        // back too.
        undo.rules_before = Some(before);
        self.call("PUT", &path, Some(json!({ "rules": rules })))
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// Locks the history of the bucket `from` syncs through as `lock` does, if it isn't all
    /// locked yet: a bucket locked before the devices' notes (`j/`) were gets their rule, at
    /// the next add or remove. Nothing to take back: pile's rules only ever join a bucket's.
    pub fn lock_history(&self, from: &Connection) -> Result<(), String> {
        let Some(minted) = &from.minted else {
            return Ok(());
        };
        let path = format!(
            "/accounts/{}/r2/buckets/{}/lock",
            minted.account, from.bucket
        );
        let before: Vec<Value> =
            self.call("GET", &path, None).map_err(|e| e.to_string())?["result"]["rules"]
                .as_array()
                .cloned()
                .unwrap_or_default();
        let rules = with_pile_locks(&before);
        if rules == before {
            return Ok(());
        }
        self.call("PUT", &path, Some(json!({ "rules": rules })))
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// Ends the sign-in: the token stops working, whether or not this device could say so
    /// (it's dropped either way, and Cloudflare's access tokens expire on their own).
    pub fn revoke(&self) {
        let sent = self
            .http
            .post(&self.cloudflare.revoke)
            .content_type("application/x-www-form-urlencoded")
            .send(form(&[
                ("token", &self.token),
                ("token_type_hint", "access_token"),
                ("client_id", &self.cloudflare.client_id),
            ]));
        match sent {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => eprintln!(
                "pile: Cloudflare didn't revoke the sign-in: HTTP {}",
                r.status()
            ),
            Err(e) => eprintln!("pile: couldn't revoke the Cloudflare sign-in: {e}"),
        }
    }

    /// One API call: its `result` envelope, or what Cloudflare said went wrong.
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Failure> {
        let (status, body) = self.send(method, path, body)?;
        if (200..300).contains(&status) && body["success"].as_bool() != Some(false) {
            return Ok(body);
        }
        Err(api_error(method, path, status, &body).into())
    }

    /// One API call's status and body, whatever it said; an error only if no answer came.
    fn send(&self, method: &str, path: &str, body: Option<Value>) -> Result<(u16, Value), Failure> {
        let url = format!("{}{path}", self.cloudflare.api);
        let auth = format!("Bearer {}", self.token);
        let sent = match (method, body) {
            ("GET", _) => self.http.get(&url).header("Authorization", &auth).call(),
            ("DELETE", _) => self.http.delete(&url).header("Authorization", &auth).call(),
            ("PUT", body) => self
                .http
                .put(&url)
                .header("Authorization", &auth)
                .content_type("application/json")
                .send(body.unwrap_or(Value::Null).to_string()),
            (_, body) => self
                .http
                .post(&url)
                .header("Authorization", &auth)
                .content_type("application/json")
                .send(body.unwrap_or(Value::Null).to_string()),
        };
        let response = sent.map_err(|e| Failure::Network(format!("{e}, asking {method} {}", path.split('?').next().unwrap_or(path))))?;
        let status = response.status().as_u16();
        let body: Value = response
            .into_body()
            .read_to_string()
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        Ok((status, body))
    }
}

/// What `Session::invite` made: the connection the new device joins with (its link), and the
/// token, for this device to remember (`Connection::invites`).
#[derive(Debug)]
pub struct Invited {
    pub connection: Connection,
    pub invite: Invite,
}

/// The most characters Cloudflare takes in a token's name.
pub const TOKEN_NAME_MAX: usize = 120;

/// What a token pile mints is named in Cloudflare: `pile · <device> · <date> · <id>`, `id`
/// four random letters and digits kept before the token is made (`add_id`), so no two of
/// pile's tokens share a name and the one an add made is found by it alone (a lost answer,
/// `Session::clean_up`), never another Mac's for a device of the same name.
pub fn token_name(device: &str, date: &str, id: &str) -> String {
    format!("pile · {device} · {date} · {id}")
}

/// How many characters of a device's name a token's name (`token_name`) has room for.
pub fn device_name_room(date: &str) -> usize {
    TOKEN_NAME_MAX.saturating_sub(token_name("", date, "0000").chars().count())
}

/// What adding `device` on `date` to the bucket `from` syncs through will make, before
/// Cloudflare is asked: the token's name, with a new id. Refused when `from`'s key isn't one
/// pile made, or the name leaves the token's name too long for Cloudflare. The caller keeps it
/// (`Connection::unfinished`) before `Session::invite`, so a token made just as pile quits can
/// be found later (`Session::clean_up`).
pub fn prepare_invite(from: &Connection, device: &str, date: &str) -> Result<Unfinished, Failure> {
    if from.minted.is_none() {
        return Err(Failure::NotMinted);
    }
    let room = device_name_room(date);
    if device.chars().count() > room {
        return Err(Failure::NameTooLong(room));
    }
    Ok(Unfinished {
        name: token_name(device, date, &add_id()?),
        device: device.to_owned(),
    })
}

/// What recovering on this device (`device`, on `date`) will make, before Cloudflare is asked:
/// its token's name, with a new id (the device's name shortened to fit). The caller keeps it
/// before `Session::recover`, so a token made just as pile quits can be found and removed
/// later (`Session::clean_up`, once a connection to that account is kept).
pub fn prepare_recovery(device: &str, date: &str) -> Result<Unfinished, Failure> {
    let device: String = device.chars().take(device_name_room(date)).collect();
    Ok(Unfinished {
        name: token_name(&device, date, &add_id()?),
        device,
    })
}

/// What Cloudflare said to `method path`, from a refusal's body.
fn api_error(method: &str, path: &str, status: u16, body: &Value) -> ApiError {
    let errors: Vec<(i64, String)> = body["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            (
                e["code"].as_i64().unwrap_or(0),
                e["message"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    // The query aside: it says nothing of what was refused, and can be long.
    let call = format!("{method} {}", path.split('?').next().unwrap_or(path));
    ApiError { call, status, errors }
}

/// An API call Cloudflare refused: which (its method and path, as pile asked it), and what it
/// said, so a refusal always says which call it was.
struct ApiError {
    call: String,
    status: u16,
    errors: Vec<(i64, String)>,
}

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Failure {
        let said: Vec<String> = e
            .errors
            .iter()
            .map(|(code, message)| format!("{message} ({code})"))
            .collect();
        let said = if said.is_empty() {
            format!("HTTP {}", e.status)
        } else {
            format!("HTTP {}: {}", e.status, said.join("; "))
        };
        Failure::Api(format!("{said}, to {}", e.call))
    }
}

/// The rules pile locks its history with, for good: chunks, snapshots, and the devices' notes
/// (`j/`: who took each token, and which were removed), so a link stays used once used.
const PILE_LOCKS: [(&str, &str); 3] = [
    ("pile-chunks", "c/"),
    ("pile-objects", "o/"),
    ("pile-joins", "j/"),
];

/// `rules` with pile's locks in. A rule under one of pile's ids counts only if it's exactly
/// pile's (on, that prefix, indefinite); one that's off, on another prefix or for a time is
/// replaced. The bucket's other rules stay as they are; rules that are already right come
/// back unchanged.
fn with_pile_locks(rules: &[Value]) -> Vec<Value> {
    let exact = |rule: &Value, id: &str, prefix: &str| {
        rule["id"] == id
            && rule["enabled"] == true
            && rule["prefix"] == prefix
            && rule["condition"]["type"] == "Indefinite"
    };
    let right = PILE_LOCKS.iter().all(|(id, prefix)| {
        let mut same = rules.iter().filter(|r| r["id"] == *id);
        same.next().is_some_and(|r| exact(r, id, prefix)) && same.next().is_none()
    });
    if right {
        return rules.to_vec();
    }
    let mut out: Vec<Value> = rules
        .iter()
        .filter(|r| PILE_LOCKS.iter().all(|(id, _)| r["id"] != *id))
        .cloned()
        .collect();
    out.extend(PILE_LOCKS.map(|(id, prefix)| {
        json!({
            "id": id,
            "enabled": true,
            "prefix": prefix,
            "condition": { "type": "Indefinite" },
        })
    }));
    out
}

/// R2 off for the account says so (error 10042, "Please enable R2 through the Cloudflare
/// Dashboard").
fn no_r2(failure: Failure) -> Failure {
    match &failure {
        Failure::Api(said) if said.contains("(10042)") || said.contains("enable R2") => {
            Failure::NoR2
        }
        _ => failure,
    }
}

/// A refusal to list permission groups or make a token is the token scope missing.
fn tokens_scope(failure: Failure) -> Failure {
    match failure {
        Failure::Api(said) if said.starts_with("HTTP 401") || said.starts_with("HTTP 403") => {
            Failure::MissingScopes(vec!["account-api-tokens.write".into()])
        }
        other => other,
    }
}

fn oauth_error(body: &Value, status: u16) -> String {
    match (body["error"].as_str(), body["error_description"].as_str()) {
        (_, Some(description)) => description.to_owned(),
        (Some(error), None) => error.to_owned(),
        _ => format!("HTTP {status}"),
    }
}

/// `pile-` and eight random lowercase letters and digits.
fn new_bucket_name() -> Result<String, Failure> {
    Ok(format!("pile-{}", random_name::<8>()?))
}

/// Four random lowercase letters and digits: what tells one of pile's token names from
/// another of the same device and day (`token_name`).
fn add_id() -> Result<String, Failure> {
    random_name::<4>()
}

fn random_name<const N: usize>() -> Result<String, Failure> {
    const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    Ok(random::<N>()?
        .iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect())
}

fn random<const N: usize>() -> Result<[u8; N], Failure> {
    let mut bytes = [0u8; N];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| Failure::Network(format!("no randomness: {e}")))?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Base64url without padding (RFC 7636's encoding for PKCE).
fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Percent-encodes everything but RFC 3986's unreserved characters.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let digit = |b: u8| (b as char).to_digit(16);
                match (digit(bytes[i + 1]), digit(bytes[i + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high * 16 + low) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_form(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode(k), decode(v))
        })
        .collect()
}

/// The method and target of the request on `stream` (`GET`, `/pile/oauth/callback?code=…`),
/// from its first line.
fn request_target(stream: &mut TcpStream) -> Option<(String, String)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let head = String::from_utf8_lossy(&head);
    let mut parts = head.lines().next()?.split_whitespace();
    Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
}

/// The port `PILE_CLOUDFLARE_PORT` names, if it's one (not 0: the redirect must be fixed);
/// else `PORT`.
fn port_setting(value: Option<String>) -> u16 {
    value
        .and_then(|p| p.trim().parse::<u16>().ok())
        .filter(|p| *p != 0)
        .unwrap_or(PORT)
}

fn reply(stream: &mut TcpStream, status: u16, text: &str) {
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>pile</title>\
         <body style=\"font:16px -apple-system,sans-serif;margin:4em auto;max-width:28em\">\
         <p>{text}</p>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status} OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
}

#[cfg(test)]
mod tests;
mod worker;

pub use worker::{Installed, ONTO_SCOPES, READY_WITHIN, SERVER_SCOPES, ServerUndo, UPDATE_SCOPES, worker_of};
