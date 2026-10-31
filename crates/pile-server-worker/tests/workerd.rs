//! The release bundle run in workerd (Miniflare, as `npx wrangler` installs it), with its
//! Durable Object's real storage: what only the Worker build does, which the native server and
//! `pile-server`'s tests can't show. Needs Node and Miniflare: `PILE_MINIFLARE` (the package's
//! folder), or the one under `~/.npm/_npx/*/node_modules/miniflare`.
//!
//! `cargo test -p pile-server-worker --test workerd -- --ignored --nocapture`

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pile_protocol::device::DeviceKey;
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::{self, Invite};
use pile_protocol::{api, b64, request, sha256};
use pile_server::registry::Setup;
use pile_server_worker::deploy::bundle;

/// Starts Miniflare on the bundle's modules (as `deploy` uploads them: `shim.js` the main
/// module, `DOORBELL` the SQLite-backed `Doorbell`, `BUCKET` an R2 bucket), and prints its URL.
/// The options in Miniflare 4's shape, converted where the installed one is 5.
const DRIVER: &str = r#"
const fs = require("fs");
const path = require("path");
const miniflare = require(process.env.MINIFLARE);
(async () => {
  const dir = process.env.MODULES;
  const files = fs.readdirSync(dir, { recursive: true })
    .filter((f) => f.endsWith(".js") || f.endsWith(".wasm"))
    .sort((a, b) => (b === "shim.js") - (a === "shim.js"));
  const options = {
    host: "127.0.0.1",
    port: 0,
    modules: files.map((f) => ({ type: f.endsWith(".wasm") ? "CompiledWasm" : "ESModule", path: path.join(dir, f) })),
    modulesRoot: dir,
    compatibilityDate: process.env.COMPATIBILITY_DATE,
    durableObjects: { DOORBELL: { className: "Doorbell", useSQLite: true } },
    r2Buckets: ["BUCKET"],
    bindings: { PILE_SETUP: process.env.PILE_SETUP, PILE_BUILD: "workerd-test" },
  };
  const convert = miniflare.convertV4MiniflareOptions;
  const mf = new miniflare.Miniflare(convert ? convert(options) : options);
  const url = await mf.ready;
  console.log(url.href);
  process.stdin.on("end", () => mf.dispose().then(() => process.exit(0)));
  process.stdin.resume();
})().catch((e) => { console.error(e); process.exit(1); });
"#;

fn miniflare() -> PathBuf {
    if let Some(dir) = std::env::var_os("PILE_MINIFLARE") {
        return dir.into();
    }
    let npx = PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".npm/_npx");
    std::fs::read_dir(&npx)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().path().join("node_modules/miniflare"))
        .find(|p| p.join("package.json").is_file())
        .expect("Miniflare: set PILE_MINIFLARE, or `npx wrangler --version` once")
}

/// The Worker running in workerd, until dropped.
struct Workerd {
    child: Child,
    url: String,
    _modules: tempfile::TempDir,
}

impl Drop for Workerd {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

fn start(setup: &Setup) -> Workerd {
    let bundle = bundle::build(true, &[]).unwrap();
    let modules = tempfile::tempdir().unwrap();
    for module in &bundle.modules {
        let path = modules.path().join(&module.name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &module.bytes).unwrap();
    }
    let driver = modules.path().join("driver.cjs");
    std::fs::write(&driver, DRIVER).unwrap();
    let mut child = Command::new("node")
        .arg(&driver)
        .env("MINIFLARE", miniflare())
        .env("MODULES", modules.path())
        .env("COMPATIBILITY_DATE", pile_server_worker::deploy::COMPATIBILITY_DATE)
        .env("PILE_SETUP", setup.to_text())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("node");
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let url = line.trim().trim_end_matches('/').to_owned();
    assert!(url.starts_with("http://"), "Miniflare didn't start: {line:?}");
    let _ = child.stdin.as_mut().unwrap().flush();
    Workerd { child, url, _modules: modules }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// A signed request from `key` (nonce `n`): its status and body; status 0 for none in time (an
/// object that broke stops answering).
fn send(url: &str, key: &DeviceKey, n: u64, method: &str, target: &str, body: &[u8]) -> (u16, Vec<u8>) {
    let mut nonce = [0u8; 16];
    nonce[..8].copy_from_slice(&n.to_be_bytes());
    let agent: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(15))).build().into();
    let headers = request::sign(key, method, target, now(), &nonce, &sha256(body));
    let full = format!("{url}{target}");
    let response = match method {
        "GET" => {
            let mut r = agent.get(&full);
            for (name, value) in &headers {
                r = r.header(*name, value);
            }
            r.call()
        }
        _ => {
            let mut r = agent.post(&full);
            for (name, value) in &headers {
                r = r.header(*name, value);
            }
            r.send(body)
        }
    };
    match response {
        Ok(mut response) => (response.status().as_u16(), response.body_mut().read_to_vec().unwrap_or_default()),
        Err(e) => (0, e.to_string().into_bytes()),
    }
}

/// Requests the Durable Object answers side by side each store the nonces they kept before
/// they're answered (`doorbell.rs` `keep`). Two of them storing at once used to take each
/// other's nonces off the list of ones to store (`drain` past its end: a panic), which broke
/// the object for every request after, the join on Cloudflare first (2026-10-31).
#[test]
#[ignore = "needs Node and Miniflare (npx wrangler's); builds the release bundle"]
fn requests_side_by_side_store_their_nonces_and_the_object_keeps_answering() {
    let code = Invite { flags: invite::SETUP, id: [0xaa; 16], secret: [0xbb; 16], server: "http://127.0.0.1".into() };
    let setup = Setup { id: code.id, verifier: code.verifier(), expires: now() + 3600 };
    let worker = start(&setup);
    let url = worker.url.clone();

    // The first device, by the setup code.
    let key = DeviceKey::generate().unwrap();
    let hpke = KeyPair::from_secret([1; 32]).public();
    let join = api::Join {
        invite: b64(&code.id),
        hpke: b64(&hpke),
        proof: b64(&code.join_proof(&key.public(), &hpke)),
        confirm: b64(&code.confirm_proof(&key.public(), &hpke)),
    };
    let (status, body) = send(&url, &key, 1, "POST", "/v1/join", &serde_json::to_vec(&join).unwrap());
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));

    // Many strict requests at once, each nonce kept and stored before its answer, half of them
    // writing a note to the bucket first (an invite made), so their stores fall between each
    // other's as the bucket answers, as the join and the invite's status did on Cloudflare.
    let statuses: Vec<(u16, String)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..16u64)
            .map(|t| {
                let (url, key) = (&url, &key);
                s.spawn(move || {
                    (0..4u64)
                        .map(|i| {
                            let n = 100 + t * 10 + i;
                            let (status, body) = if (t + i) % 2 == 0 {
                                let made = api::NewInvite {
                                    id: b64(&[n as u8; 16]),
                                    verifier: b64(&[7; 32]),
                                    flags: 0,
                                    expires: now() + invite::LIFETIME,
                                    name: b64(b"sealed name"),
                                };
                                send(url, key, n, "POST", "/v1/invites", &serde_json::to_vec(&made).unwrap())
                            } else {
                                send(url, key, n, "GET", "/v1/devices", b"")
                            };
                            (status, String::from_utf8_lossy(&body).into_owned())
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(statuses.iter().all(|(s, _)| *s == 200 || *s == 201), "{statuses:?}");
    // And the object still answers, and still refuses a nonce it took.
    assert_eq!(send(&url, &key, 1000, "GET", "/v1/devices", b"").0, 200);
    let (status, body) = send(&url, &key, 1000, "GET", "/v1/devices", b"");
    assert_eq!(status, 401, "{}", String::from_utf8_lossy(&body));
}
