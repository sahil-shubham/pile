//! Putting pile's own server on the person's Cloudflare account, from Settings
//! (`docs/research/sync-server.md`, "In the app"): one consent (`SERVER_SCOPES`), then
//!
//! 1. the account's workers.dev subdomain, read (never made or changed: none, and nothing is made);
//! 2. a new bucket, `pile-<8 letters and digits>`, and a Worker of the same name, the name free
//!    among the account's scripts;
//! 3. the Worker, uploaded from the bundle pile.app carries (`server_bundle`), bound to that
//!    bucket (`BUCKET`), its own Durable Object (`DOORBELL`), a setup code's verifier for this
//!    device (`PILE_SETUP`, a secret the dashboard doesn't show, good for an hour), the build and
//!    the bundle's hash (`PILE_BUILD`, `PILE_BUNDLE`);
//! 4. its workers.dev address turned on, and waited for until it says it runs this bundle;
//! 5. the history locked (`c/`, `o/`, as for a bucket pile makes).
//!
//! The caller then joins this device with the setup code (`ServerStore::setup`) and revokes the
//! sign-in: nothing outlives it. A step that fails takes back what came before
//! (`Session::take_back_server`).
//!
//! Updating (`UPDATE_SCOPES`, one consent each time) uploads a newer bundle over the Worker the
//! connection names, its bindings kept but the setup code (long spent), and waits for it to
//! say it runs it.

use std::time::{Duration, Instant};

use pile_protocol::api::Hello;
use pile_protocol::invite::{self, Invite};
use serde_json::{Value, json};

use super::{Failure, Session, SignIn, Undo, new_bucket_name, no_r2, random_name};
use crate::server_bundle::ServerBundle;

/// What setting up pile's server asks for: the accounts (to pick one, and its workers.dev
/// subdomain), R2 (the bucket and its lock), and Worker scripts (uploading pile's server).
pub const SERVER_SCOPES: [&str; 3] = ["account-settings.read", "workers-r2.write", "workers-scripts.edit"];

/// What updating pile's server asks for: the accounts (to find the Worker's) and Worker scripts.
pub const UPDATE_SCOPES: [&str; 2] = ["account-settings.read", "workers-scripts.edit"];

/// How long a setup code lasts: the device that made it uses it at once.
pub const SETUP_LIFETIME: i64 = 3600;

/// How long a new or updated Worker may take to answer as the one uploaded.
pub const READY_WITHIN: Duration = Duration::from_secs(90);

impl SignIn {
    /// Signing in to set up pile's server (`SERVER_SCOPES`), as `start` does.
    pub fn server(cloudflare: &super::Cloudflare) -> Result<(SignIn, String), Failure> {
        SignIn::asking(cloudflare, &SERVER_SCOPES)
    }

    /// Asking to update pile's server (`UPDATE_SCOPES`).
    pub fn update(cloudflare: &super::Cloudflare) -> Result<(SignIn, String), Failure> {
        SignIn::asking(cloudflare, &UPDATE_SCOPES)
    }
}

/// pile's server, put up: its address and the code its first device joins with.
#[derive(Debug)]
pub struct Installed {
    pub url: String,
    /// The Worker's name, and its bucket's.
    pub name: String,
    pub setup: Invite,
    /// Whether the history is locked; why not, if not (the server works either way).
    pub locked: Result<(), String>,
    /// How to take it back, should this device not join it (`Session::take_back_server`).
    pub undo: ServerUndo,
}

/// What setting up pile's server made, to take back.
#[derive(Clone, Debug, Default)]
pub struct ServerUndo {
    account: String,
    name: String,
    bucket: bool,
    script: bool,
}

/// The setup code's verifier as the Worker's `PILE_SETUP` binding carries it
/// (`pile_server::registry::Setup`'s text: `<id hex>.<verifier base64url>.<expires>`).
fn setup_text(setup: &Invite, expires: i64) -> String {
    format!("{}.{}.{expires}", pile_protocol::hex(&setup.id), pile_protocol::b64(&setup.verifier()))
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The Worker's bindings: its bucket, doorbell, build and bundle, and the setup code's verifier
/// when there is one (the first upload).
fn bindings(bucket: &str, bundle: &ServerBundle, setup: Option<String>) -> Vec<Value> {
    let mut out = vec![
        json!({ "type": "r2_bucket", "name": "BUCKET", "bucket_name": bucket }),
        json!({ "type": "durable_object_namespace", "name": "DOORBELL", "class_name": crate::server_bundle::DOORBELL_CLASS }),
        json!({ "type": "plain_text", "name": "PILE_BUILD", "text": env!("CARGO_PKG_VERSION") }),
        json!({ "type": "plain_text", "name": "PILE_BUNDLE", "text": bundle.sha256 }),
    ];
    if let Some(text) = setup {
        out.push(json!({ "type": "secret_text", "name": "PILE_SETUP", "text": text }));
    }
    out
}

/// The Worker's name and the account's subdomain, from a workers.dev address
/// (`https://<name>.<subdomain>.workers.dev`).
pub fn worker_of(url: &str) -> Option<(String, String)> {
    let host = url.strip_prefix("https://")?.split('/').next()?;
    let rest = host.strip_suffix(".workers.dev")?;
    let (name, subdomain) = rest.split_once('.')?;
    (!name.is_empty() && !subdomain.is_empty() && !subdomain.contains('.')).then(|| (name.to_owned(), subdomain.to_owned()))
}

impl Session {
    /// The account's workers.dev subdomain, if it has one. Only ever read.
    pub fn subdomain(&self, account: &str) -> Result<Option<String>, Failure> {
        match self.send("GET", &format!("/accounts/{account}/workers/subdomain"), None)? {
            (200, body) => Ok(body["result"]["subdomain"].as_str().filter(|s| !s.is_empty()).map(str::to_owned)),
            (404, _) => Ok(None),
            (status, body) => Err(super::api_error(status, &body).into()),
        }
    }

    /// The account's Worker scripts, by name.
    fn scripts(&self, account: &str) -> Result<Vec<String>, Failure> {
        let body = self.call("GET", &format!("/accounts/{account}/workers/scripts"), None)?;
        Ok(body["result"].as_array().into_iter().flatten().filter_map(|s| s["id"].as_str().map(str::to_owned)).collect())
    }

    /// Where a Worker named `name` answers: `https://<name>.<subdomain>.workers.dev`, or a
    /// test's stand-in.
    fn worker_url(&self, name: &str, subdomain: &str) -> String {
        match &self.cloudflare.workers_dev {
            Some(url) => url.clone(),
            None => format!("https://{name}.{subdomain}.workers.dev"),
        }
    }

    /// Puts pile's server up on `account` from `bundle` (see the module doc). On a failure,
    /// what was made is taken back before this returns.
    pub fn install_server(&self, account: &str, bundle: &ServerBundle) -> Result<Installed, Failure> {
        let subdomain = self.subdomain(account)?.ok_or(Failure::NoSubdomain)?;
        let scripts = self.scripts(account)?;
        let name = loop {
            let name = new_bucket_name()?;
            if !scripts.contains(&name) {
                break name;
            }
        };
        let url = self.worker_url(&name, &subdomain);
        let mut undo = ServerUndo { account: account.to_owned(), name: name.clone(), ..ServerUndo::default() };
        match self.put_up(&mut undo, &url, bundle) {
            Ok(setup) => {
                let mut lock = Undo {
                    account: account.to_owned(),
                    bucket: name,
                    created: true,
                    token: None,
                    token_name: None,
                    rules_before: None,
                };
                let locked = self.lock(&mut lock);
                Ok(Installed { url, name: undo.name.clone(), setup, locked, undo })
            }
            Err(failure) => {
                self.take_back_server(&undo);
                Err(failure)
            }
        }
    }

    fn put_up(&self, undo: &mut ServerUndo, url: &str, bundle: &ServerBundle) -> Result<Invite, Failure> {
        let account = undo.account.clone();
        let name = undo.name.clone();
        // Counted as made before the answer: one that went through though its answer didn't
        // is taken back too.
        undo.bucket = true;
        self.call("POST", &format!("/accounts/{account}/r2/buckets"), Some(json!({ "name": name }))).map_err(no_r2)?;
        let setup = Invite::generate(url, invite::SETUP).map_err(|e| Failure::Api(e.to_string()))?;
        let text = setup_text(&setup, unix_now() + SETUP_LIFETIME);
        undo.script = true;
        self.upload(&account, &name, bundle, bindings(&name, bundle, Some(text)), true)?;
        self.call("POST", &format!("/accounts/{account}/workers/scripts/{name}/subdomain"), Some(json!({ "enabled": true })))?;
        self.wait_ready(url, bundle)?;
        Ok(setup)
    }

    fn upload(&self, account: &str, name: &str, bundle: &ServerBundle, bindings: Vec<Value>, first: bool) -> Result<(), Failure> {
        let boundary = format!("pile-{}", random_name::<24>()?);
        let (content_type, body) = bundle.upload(bindings, first, &boundary);
        let url = format!("{}/accounts/{account}/workers/scripts/{name}", self.cloudflare.api);
        let response = self
            .http
            .put(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .content_type(&content_type)
            .send(&body[..])
            .map_err(|e| Failure::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let said: Value = response.into_body().read_to_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        if (200..300).contains(&status) && said["success"].as_bool() != Some(false) {
            Ok(())
        } else {
            Err(super::api_error(status, &said).into())
        }
    }

    /// Asks `<url>/v1/hello` until it answers as pile's server running `bundle` does.
    fn wait_ready(&self, url: &str, bundle: &ServerBundle) -> Result<(), Failure> {
        let deadline = Instant::now() + READY_WITHIN;
        loop {
            let last = match self.http.get(&format!("{url}/v1/hello")).call() {
                Ok(mut response) if response.status() == 200 => {
                    match response.body_mut().read_to_vec().ok().and_then(|b| serde_json::from_slice::<Hello>(&b).ok()) {
                        Some(hello) if hello.bundle.as_deref() == Some(bundle.sha256.as_str()) => return Ok(()),
                        Some(_) => "it still runs another build".to_owned(),
                        None => "its answer isn't pile's server's".to_owned(),
                    }
                }
                Ok(response) => format!("HTTP {}", response.status()),
                Err(e) => e.to_string(),
            };
            if Instant::now() >= deadline {
                return Err(Failure::NotAnswering(format!("{url}: {last}")));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// Takes back what `install_server` made (best effort): the Worker (its Durable Object
    /// goes with it), then the bucket, which Cloudflare removes only while it's empty.
    pub fn take_back_server(&self, undo: &ServerUndo) {
        let ServerUndo { account, name, .. } = undo;
        if undo.script
            && let Err(e) = self.call("DELETE", &format!("/accounts/{account}/workers/scripts/{name}?force=true"), None)
        {
            eprintln!("pile: couldn't remove the Worker {name}: {e}");
        }
        if undo.bucket
            && let Err(e) = self.call("DELETE", &format!("/accounts/{account}/r2/buckets/{name}"), None)
        {
            eprintln!("pile: couldn't remove the bucket {name}: {e}");
        }
    }

    /// Uploads `bundle` over the Worker `name` (pile's server, answering at `url`) on whichever
    /// of the signed-in accounts has it, keeping its bindings but the spent setup code, and
    /// waits for it to say it runs it. Its bucket is the one of the same name, as
    /// `install_server` made them.
    pub fn update_server(&self, name: &str, url: &str, bundle: &ServerBundle) -> Result<(), Failure> {
        let name = name.to_owned();
        let mut found = None;
        for account in self.accounts()? {
            if self.scripts(&account.id)?.contains(&name) {
                found = Some(account.id);
                break;
            }
        }
        let account = found.ok_or_else(|| Failure::NoWorker(name.clone()))?;
        self.upload(&account, &name, bundle, bindings(&name, bundle, None), false)?;
        self.wait_ready(url, bundle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setup_binding_reads_as_the_worker_reads_it() {
        let setup = Invite::generate("https://pile-abcdefgh.someone.workers.dev", invite::SETUP).unwrap();
        let read = pile_server::registry::Setup::parse(&setup_text(&setup, 1_800_000_000)).unwrap();
        assert_eq!((read.id, read.verifier, read.expires), (setup.id, setup.verifier(), 1_800_000_000));
    }

    #[test]
    fn a_workers_dev_address_names_its_worker() {
        assert_eq!(worker_of("https://pile-abcd1234.example.workers.dev"), Some(("pile-abcd1234".into(), "sahil".into())));
        for not in ["http://pile-a.example.workers.dev", "https://pile-a.workers.dev", "https://pile.example.com", "https://a.b.c.workers.dev"] {
            assert_eq!(worker_of(not), None, "{not}");
        }
    }
}
