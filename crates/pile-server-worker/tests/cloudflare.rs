//! The deploy tool against a stand-in Cloudflare (the API, and the Worker's `hello`, on one
//! local server): what it refuses sends nothing at all, a deploy makes what it should in the
//! order it should, a failed step takes back what came before, and cleanup touches only
//! `pile-poc-*`.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::http::{Reply, Request, Server, serve};
use pile_server::registry::Setup;
use pile_server_worker::deploy::bundle::{Bundle, Module};
use pile_server_worker::deploy::guard::{
    Action, Binding, Condition, Credentials, Failure, Guarded, LockRule, Missing, Upload, is_poc,
};
use pile_server_worker::deploy::{self, Account, Record, Stopped, WorkersDev};
use serde_json::{Value, json};

const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";
const TOKEN: &str = "stand-in-token-9f8e7d";
const PREFIX: &str = "/client/v4/accounts/0123456789abcdef0123456789abcdef";

#[derive(Default)]
struct StandBucket {
    /// Key → (written at, refuses removal).
    objects: BTreeMap<String, (String, bool)>,
    rules: Value,
}

/// What the stand-in account holds, and how it misbehaves.
#[derive(Default)]
struct Cloud {
    subdomain: Option<String>,
    buckets: BTreeMap<String, StandBucket>,
    scripts: Vec<String>,
    /// (namespace, its script).
    namespaces: Vec<(String, String)>,
    /// Calls answered 500: method and a part of the path.
    failing: Vec<(&'static str, &'static str)>,
    /// Error messages that say the credentials back, as a careless API might.
    echo_secrets: bool,
    /// A script by the bucket's name appears as the bucket is made: one made meanwhile.
    script_appears: bool,
    /// A bucket made holds these already (as if it held a pile).
    bucket_holds: Vec<&'static str>,
}

fn ok(result: Value) -> Reply {
    Reply::json(200, json!({ "success": true, "errors": [], "result": result }))
}

fn no(status: u16, code: i64, message: &str) -> Reply {
    Reply::json(status, json!({ "success": false, "errors": [{ "code": code, "message": message }], "result": null }))
}

fn answer(cloud: &Mutex<Cloud>, r: &Request) -> Reply {
    if r.path() == "/v1/hello" {
        return Reply::json(200, json!({ "protocols": [1], "build": "0.0.1", "features": ["bell"], "bucket": "r2", "time": 1 }));
    }
    assert_eq!(r.header("authorization"), Some(&*format!("Bearer {TOKEN}")), "{}", r.target);
    let mut cloud = cloud.lock().unwrap();
    let Some(rest) = r.path().strip_prefix(PREFIX) else {
        return no(404, 7000, "no such route");
    };
    if cloud.failing.iter().any(|(m, p)| *m == r.method && rest.contains(p)) {
        let message = if cloud.echo_secrets { format!("internal error for {TOKEN} on {ACCOUNT}") } else { "internal error".into() };
        return no(500, 10001, &message);
    }
    let parts: Vec<&str> = rest.trim_start_matches('/').splitn(5, '/').collect();
    match (r.method.as_str(), parts.as_slice()) {
        ("GET", ["workers", "subdomain"]) => match &cloud.subdomain {
            Some(s) => ok(json!({ "subdomain": s })),
            None => no(404, 10007, "This account doesn't have a workers.dev subdomain"),
        },
        // Every bucket, whatever the filter says, so the tool's own filter is what's tested.
        ("GET", ["r2", "buckets"]) => {
            ok(json!({ "buckets": cloud.buckets.keys().map(|n| json!({ "name": n })).collect::<Vec<_>>() }))
        }
        ("POST", ["r2", "buckets"]) => {
            let body: Value = serde_json::from_slice(&r.body).unwrap();
            let name = body["name"].as_str().unwrap().to_owned();
            // No lock set: the lock reads 404, as for a bucket nobody locked.
            let mut bucket = StandBucket { rules: Value::Null, ..Default::default() };
            for key in &cloud.bucket_holds {
                bucket.objects.insert((*key).to_owned(), ("2026-10-29T10:00:00Z".into(), false));
            }
            cloud.buckets.insert(name.clone(), bucket);
            if cloud.script_appears {
                cloud.scripts.push(name);
            }
            ok(json!({}))
        }
        (method, ["r2", "buckets", bucket, rest @ ..]) => {
            let Some(b) = cloud.buckets.get_mut(*bucket) else {
                return no(404, 10006, "The specified bucket does not exist.");
            };
            match (method, rest) {
                ("GET", []) => ok(json!({ "name": bucket })),
                ("GET", ["lock"]) if b.rules.is_null() => no(404, 10006, "No lock configuration"),
                ("GET", ["lock"]) => ok(json!({ "rules": b.rules })),
                ("PUT", ["lock"]) => {
                    b.rules = serde_json::from_slice::<Value>(&r.body).unwrap()["rules"].clone();
                    ok(json!({}))
                }
                ("GET", ["objects"]) => {
                    let prefix = r.target.split("prefix=").nth(1).map(|p| p.split('&').next().unwrap().replace("%2F", "/"));
                    ok(Value::Array(
                        b.objects
                            .iter()
                            .filter(|(k, _)| prefix.as_deref().is_none_or(|p| k.starts_with(p)))
                            .map(|(k, (at, _))| json!({ "key": k, "last_modified": at, "size": 1 }))
                            .collect(),
                    ))
                }
                ("DELETE", ["objects", key]) => match b.objects.get(*key) {
                    Some((_, true)) => no(403, 10069, "This object is locked"),
                    _ => {
                        b.objects.remove(*key);
                        ok(json!({ "key": key }))
                    }
                },
                ("DELETE", []) if !b.objects.is_empty() => no(409, 10008, "The bucket you tried to delete is not empty"),
                ("DELETE", []) => {
                    cloud.buckets.remove(*bucket);
                    ok(json!({}))
                }
                _ => no(404, 7000, "no such route"),
            }
        }
        ("GET", ["workers", "scripts"]) => ok(Value::Array(cloud.scripts.iter().map(|s| json!({ "id": s })).collect())),
        ("PUT", ["workers", "scripts", script]) => {
            cloud.scripts.push((*script).to_owned());
            cloud.namespaces.push((format!("{script}_Doorbell"), (*script).to_owned()));
            ok(json!({ "id": script }))
        }
        ("POST", ["workers", "scripts", _, "subdomain"]) => ok(json!({ "enabled": true })),
        ("DELETE", ["workers", "scripts", script]) => {
            assert!(r.target.ends_with("?force=true"), "{}", r.target);
            if !cloud.scripts.iter().any(|s| s == script) {
                return no(404, 10007, "This Worker does not exist on your account.");
            }
            cloud.scripts.retain(|s| s != script);
            cloud.namespaces.retain(|(_, s)| s != script);
            ok(json!(null))
        }
        ("GET", ["workers", "durable_objects", "namespaces"]) => ok(Value::Array(
            cloud.namespaces.iter().map(|(n, s)| json!({ "id": "x", "name": n, "script": s, "class": "Doorbell" })).collect(),
        )),
        _ => no(404, 7000, "no such route"),
    }
}

fn credentials() -> Credentials {
    let env = |key: &str| match key {
        "CLOUDFLARE_ACCOUNT_ID" => Some(ACCOUNT.to_owned()),
        "CLOUDFLARE_API_TOKEN" => Some(TOKEN.to_owned()),
        _ => None,
    };
    Credentials::from_sources(env, std::path::Path::new("/nonexistent/cloudflare.env")).unwrap()
}

struct Stand {
    cloud: Arc<Mutex<Cloud>>,
    server: Server,
    account: Account,
    _dir: tempfile::TempDir,
}

impl Stand {
    fn new(cloud: Cloud) -> Stand {
        let cloud = Arc::new(Mutex::new(cloud));
        let shared = cloud.clone();
        let server = serve(move |r| answer(&shared, r));
        let dir = tempfile::tempdir().unwrap();
        let guarded = Guarded::stand_in(&format!("{}/client/v4", server.url), credentials()).unwrap();
        let mut account = Account::with(guarded, WorkersDev::StandIn(server.url.clone()), dir.path().join("last.json"));
        account.ready_within = Duration::from_secs(2);
        account.poll_every = Duration::from_millis(50);
        Stand { cloud, server, account, _dir: dir }
    }

    /// Each request: method and path, past the account.
    fn calls(&self) -> Vec<String> {
        self.server
            .requests()
            .iter()
            .map(|r| format!("{} {}", r.method, r.target.strip_prefix(PREFIX).unwrap_or(&r.target)))
            .collect()
    }
}

fn his() -> Cloud {
    let mut cloud = Cloud { subdomain: Some("example".into()), ..Default::default() };
    cloud.scripts = vec!["my-site".into(), "pile-api".into()];
    cloud.buckets.insert("pile-j0urnal1".into(), StandBucket { rules: json!([]), ..Default::default() });
    cloud
}

fn a_bundle() -> Bundle {
    let module = |name: &str, content_type, bytes: &[u8]| Module { name: name.into(), content_type, bytes: bytes.to_vec() };
    Bundle {
        modules: vec![
            module("shim.js", "application/javascript+module", b"import * as exports from './index.js';"),
            module("index.js", "application/javascript+module", b"export function fetch() {}"),
            module("index_bg.wasm", "application/wasm", b"\0asm\x01\0\0\0"),
            module("snippets/worker-1/inline0.js", "application/javascript+module", b"export const state = {};"),
        ],
        wasm_size: 8,
        wasm_gzip_size: 28,
    }
}

/// A script and its upload, bound to `bucket`.
fn upload(script: &str, bucket: &str) -> (String, Upload) {
    let upload = Upload {
        main_module: "shim.js".into(),
        compatibility_date: deploy::COMPATIBILITY_DATE.into(),
        bindings: vec![Binding::R2 { name: "BUCKET".into(), bucket: bucket.into() }],
        migration: None,
        modules: a_bundle().modules,
    };
    (script.to_owned(), upload)
}

#[test]
fn every_refusal_happens_before_a_single_request_is_sent() {
    let stand = Stand::new(his());
    let day = |prefix: &str, condition| vec![LockRule { id: "r".into(), prefix: prefix.into(), condition }];
    let indefinite = day("c/", Condition::Indefinite);
    let dated = day("c/", Condition::Date("2030-01-01T00:00:00Z".into()));
    let too_long = day("c/", Condition::Age(86_401));
    let none = day("c/", Condition::Age(0));
    let (theirs, to_theirs) = (upload("my-site", "pile-poc-abcd1234"), upload("pile-poc-abcd1234", "pile-j0urnal1"));
    let refused = [
        // His journal's bucket: no verb at all, reads included.
        Action::DeleteBucket("pile-j0urnal1"),
        Action::CreateBucket("pile-j0urnal1"),
        Action::SetLock { bucket: "pile-j0urnal1", rules: &[] },
        Action::ReadLock("pile-j0urnal1"),
        Action::ListObjects { bucket: "pile-j0urnal1", prefix: None, cursor: None },
        Action::GetObject { bucket: "pile-j0urnal1", key: "m/x" },
        Action::DeleteObject { bucket: "pile-j0urnal1", key: "c/x" },
        // Other buckets and Workers of his, and names that only look like the POC's.
        Action::DeleteBucket("my-site-assets"),
        Action::DeleteBucket("pile-poc-"),
        Action::DeleteBucket("Pile-poc-abc"),
        Action::DeleteBucket("pile-poc-abc/../pile-j0urnal1"),
        Action::DeleteScript("my-site"),
        Action::DeleteScript("pile-api"),
        Action::EnableWorkersDev("my-site"),
        Action::Invocations { script: "my-site", since: "a", until: "b" },
        Action::UploadScript { script: &theirs.0, upload: &theirs.1 },
        // A POC Worker bound to his bucket.
        Action::UploadScript { script: &to_theirs.0, upload: &to_theirs.1 },
        // Locks that would outlive a day.
        Action::SetLock { bucket: "pile-poc-abcd1234", rules: &indefinite },
        Action::SetLock { bucket: "pile-poc-abcd1234", rules: &dated },
        Action::SetLock { bucket: "pile-poc-abcd1234", rules: &too_long },
        Action::SetLock { bucket: "pile-poc-abcd1234", rules: &none },
    ];
    for action in &refused {
        match stand.account.guarded.call(action) {
            Err(Failure::Refused(why)) => assert!(!why.is_empty()),
            other => panic!("{action:?} wasn't refused: {other:?}"),
        }
    }
    assert_eq!(stand.calls(), Vec::<String>::new());
    assert_eq!(stand.account.guarded.calls(), 0);
    for name in ["pile-j0urnal1", "my-site", "pile-poc-"] {
        assert!(matches!(deploy::undo(&stand.account, name), Err(Failure::Refused(_))), "{name}");
    }
    assert_eq!(stand.calls(), Vec::<String>::new());
    assert!(is_poc("pile-poc-abcd1234") && !is_poc("pile-j0urnal1"));

    // What the guard lets through does go: a day's lock on a POC bucket.
    stand.cloud.lock().unwrap().buckets.insert("pile-poc-abcd1234".into(), StandBucket::default());
    let lock = deploy::day_lock();
    stand.account.guarded.call(&Action::SetLock { bucket: "pile-poc-abcd1234", rules: &lock }).unwrap();
    assert_eq!(stand.calls(), ["PUT /r2/buckets/pile-poc-abcd1234/lock"]);
    let rules = stand.cloud.lock().unwrap().buckets["pile-poc-abcd1234"].rules.clone();
    assert_eq!(rules, json!([{ "id": "pile-poc-chunks", "enabled": true, "prefix": "c/", "condition": { "type": "Age", "maxAgeSeconds": 86400 } }]));
}

#[test]
fn an_account_with_no_workers_dev_subdomain_stops_the_deploy_with_nothing_made() {
    let stand = Stand::new(Cloud { subdomain: None, ..his() });
    let mut built = false;
    let stopped = deploy::deploy(&stand.account, false, || {
        built = true;
        Ok(a_bundle())
    })
    .unwrap_err();
    assert!(matches!(stopped, Stopped::NoSubdomain), "{stopped}");
    assert!(stopped.to_string().contains("never makes or changes one"), "{stopped}");
    assert_eq!(stand.calls(), ["GET /workers/subdomain"], "read, never made");
    assert!(!built);
    assert!(Record::read(&stand.account).is_none());
}

/// The parts of a multipart body: (name, content type, bytes).
fn parts(request: &Request) -> Vec<(String, String, Vec<u8>)> {
    let boundary = request.header("content-type").unwrap().split("boundary=").nth(1).unwrap().to_owned();
    let body = &request.body;
    let delimiter = format!("--{boundary}");
    let text = split(body, delimiter.as_bytes());
    text.into_iter()
        .filter(|p| !p.starts_with(b"--"))
        .map(|part| {
            let part = part.strip_prefix(b"\r\n").unwrap_or(part);
            let at = part.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let head = String::from_utf8_lossy(&part[..at]).into_owned();
            let bytes = part[at + 4..].strip_suffix(b"\r\n").unwrap().to_vec();
            let name = head.split("name=\"").nth(1).unwrap().split('"').next().unwrap().to_owned();
            let content_type = head.split("Content-Type: ").nth(1).unwrap().trim().to_owned();
            (name, content_type, bytes)
        })
        .collect()
}

/// `bytes` split at each `delimiter`, the part before the first left out.
fn split<'a>(bytes: &'a [u8], delimiter: &[u8]) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let mut rest = bytes;
    let mut first = true;
    while let Some(at) = rest.windows(delimiter.len()).position(|w| w == delimiter) {
        if !first {
            out.push(&rest[..at]);
        }
        first = false;
        rest = &rest[at + delimiter.len()..];
    }
    out.push(rest);
    out
}

#[test]
fn a_deploy_makes_the_bucket_then_the_worker_bound_to_it_and_waits_for_it_to_answer() {
    let stand = Stand::new(his());
    let deployed = deploy::deploy(&stand.account, false, || Ok(a_bundle())).unwrap();
    let name = deployed.name.clone();
    assert!(is_poc(&name) && name.len() == "pile-poc-".len() + 8, "{name}");
    let calls = stand.calls();
    assert_eq!(
        calls,
        [
            "GET /workers/subdomain".to_owned(),
            "GET /r2/buckets?name_contains=pile-poc-&per_page=1000".into(),
            "GET /workers/scripts".into(),
            "POST /r2/buckets".into(),
            "GET /workers/scripts".into(),
            format!("PUT /workers/scripts/{name}"),
            format!("POST /workers/scripts/{name}/subdomain"),
            "GET /v1/hello".into(),
        ]
    );
    assert_eq!(stand.account.guarded.calls(), 7, "the API's, counted");
    assert_eq!(stand.account.worker_requests(), 1);

    let requests = stand.server.requests();
    assert_eq!(serde_json::from_slice::<Value>(&requests[3].body).unwrap(), json!({ "name": name }));
    assert_eq!(serde_json::from_slice::<Value>(&requests[6].body).unwrap(), json!({ "enabled": true }));
    let parts = parts(&requests[5]);
    let names: Vec<(&str, &str)> = parts.iter().map(|(n, t, _)| (n.as_str(), t.as_str())).collect();
    assert_eq!(
        names,
        [
            ("metadata", "application/json"),
            ("shim.js", "application/javascript+module"),
            ("index.js", "application/javascript+module"),
            ("index_bg.wasm", "application/wasm"),
            ("snippets/worker-1/inline0.js", "application/javascript+module"),
        ]
    );
    assert_eq!(parts[3].2, b"\0asm\x01\0\0\0", "the wasm as it was");
    let metadata: Value = serde_json::from_slice(&parts[0].2).unwrap();
    assert_eq!(metadata["main_module"], "shim.js");
    assert_eq!(metadata["compatibility_date"], deploy::COMPATIBILITY_DATE);
    assert_eq!(metadata["migrations"], json!({ "new_tag": "v1", "new_sqlite_classes": ["Doorbell"] }));
    let bindings = metadata["bindings"].as_array().unwrap();
    assert_eq!(bindings[0], json!({ "type": "r2_bucket", "name": "BUCKET", "bucket_name": name }));
    assert_eq!(bindings[1], json!({ "type": "durable_object_namespace", "name": "DOORBELL", "class_name": "Doorbell" }));
    assert_eq!(bindings[3], json!({ "type": "plain_text", "name": "PILE_BUILD", "text": env!("CARGO_PKG_VERSION") }));
    // The setup code's verifier, never its secret, as a secret binding the dashboard doesn't
    // show, good for an hour.
    assert_eq!((&bindings[2]["type"], &bindings[2]["name"]), (&json!("secret_text"), &json!("PILE_SETUP")));
    let setup = Setup::parse(bindings[2]["text"].as_str().unwrap()).unwrap();
    assert_eq!((setup.id, setup.verifier), (deployed.setup.id, deployed.setup.verifier()));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert!((now + 3590..=now + 3600).contains(&setup.expires), "an hour: {}", setup.expires - now);
    assert!(deployed.setup.setup());
    assert!(!String::from_utf8_lossy(&requests[5].body).contains(&pile_protocol::b64(&deployed.setup.secret)));
    assert_eq!(deployed.url, stand.server.url);

    // What it made is on record, without a secret; undo takes it all back.
    let record = Record::read(&stand.account).unwrap();
    assert_eq!((record.name.as_str(), record.phase0), (name.as_str(), false));
    let text = std::fs::read_to_string(&stand.account.record).unwrap();
    assert!(!text.contains(TOKEN) && !text.contains(ACCOUNT), "{text}");
    let undone = deploy::undo(&stand.account, &name).unwrap();
    assert!(undone.left.is_empty(), "{undone}");
    let cloud = stand.cloud.lock().unwrap();
    assert!(!cloud.buckets.contains_key(&name) && !cloud.scripts.contains(&name) && cloud.namespaces.is_empty());
    assert!(cloud.buckets.contains_key("pile-j0urnal1") && cloud.scripts == ["my-site", "pile-api"], "his, untouched");
    assert!(Record::read(&stand.account).is_none(), "nothing left to undo");
}

#[test]
fn a_step_that_fails_takes_back_what_came_before_it() {
    // The upload fails: the bucket goes, and the script is removed in case it went through.
    let stand = Stand::new(Cloud { failing: vec![("PUT", "/workers/scripts/")], ..his() });
    let stopped = deploy::deploy(&stand.account, false, || Ok(a_bundle())).unwrap_err();
    let Stopped::Undone { undone, .. } = &stopped else { panic!("{stopped}") };
    assert!(undone.left.is_empty(), "{stopped}");
    let name = undone.name.clone();
    let calls = stand.calls();
    assert_eq!(
        calls[3..],
        [
            "POST /r2/buckets".to_owned(),
            "GET /workers/scripts".into(),
            format!("PUT /workers/scripts/{name}"),
            format!("DELETE /workers/scripts/{name}?force=true"),
            "GET /workers/durable_objects/namespaces?per_page=1000&page=1".into(),
            format!("GET /r2/buckets/{name}"),
            format!("GET /r2/buckets/{name}/lock"),
            format!("GET /r2/buckets/{name}/objects?per_page=1000"),
            format!("DELETE /r2/buckets/{name}"),
        ]
    );
    assert!(!stand.cloud.lock().unwrap().buckets.contains_key(&name));
    assert!(Record::read(&stand.account).is_none());

    // The build fails: only the bucket was made, and only it is taken back.
    let stand = Stand::new(his());
    let stopped = deploy::deploy(&stand.account, false, || Err("the Worker didn't build".into())).unwrap_err();
    assert!(stopped.to_string().starts_with("the Worker didn't build"), "{stopped}");
    let calls = stand.calls();
    assert!(calls.iter().all(|c| !c.contains("/workers/scripts/")), "{calls:?}");
    assert!(calls.last().unwrap().starts_with("DELETE /r2/buckets/pile-poc-"), "{calls:?}");
    assert_eq!(stand.cloud.lock().unwrap().buckets.len(), 1, "his only");

    // Making the bucket fails: nothing to take back.
    let stand = Stand::new(Cloud { failing: vec![("POST", "/r2/buckets")], ..his() });
    let stopped = deploy::deploy(&stand.account, false, || Ok(a_bundle())).unwrap_err();
    assert!(matches!(stopped, Stopped::Before(_)), "{stopped}");
    assert_eq!(stand.calls().last().unwrap(), "POST /r2/buckets");
}

#[test]
fn no_deploy_uploads_over_a_worker_and_the_phase0_build_never_goes_in_front_of_devices() {
    // A script by the name appears after the name was picked: it isn't uploaded over, nor
    // removed when the bucket is taken back.
    let stand = Stand::new(Cloud { script_appears: true, ..his() });
    let stopped = deploy::deploy(&stand.account, false, || Ok(a_bundle())).unwrap_err();
    let Stopped::Undone { undone, failure } = &stopped else { panic!("{stopped}") };
    assert!(failure.contains("is there already"), "{stopped}");
    let calls = stand.calls();
    assert!(calls.iter().all(|c| !c.starts_with("PUT /workers/scripts/") && !c.starts_with("DELETE /workers/scripts/")), "{calls:?}");
    let cloud = stand.cloud.lock().unwrap();
    assert!(cloud.scripts.contains(&undone.name) && !cloud.buckets.contains_key(&undone.name));
    drop(cloud);

    // The phase 0 build, onto a bucket that holds a pile's devices: refused before the upload.
    let stand = Stand::new(Cloud { bucket_holds: vec!["s/i/00112233445566778899aabbccddeeff.json"], ..his() });
    let stopped = deploy::deploy(&stand.account, true, || Ok(a_bundle())).unwrap_err();
    assert!(stopped.to_string().contains("holds a pile's devices"), "{stopped}");
    let calls = stand.calls();
    assert!(calls.iter().all(|c| !c.starts_with("PUT /workers/scripts/")), "{calls:?}");
    assert_eq!(stand.cloud.lock().unwrap().buckets.len(), 1, "the bucket made is taken back");

    // The same build onto a bucket with nothing in it: the check, then the upload.
    let stand = Stand::new(his());
    let deployed = deploy::deploy(&stand.account, true, || Ok(a_bundle())).unwrap();
    let calls = stand.calls();
    let checked = calls.iter().position(|c| *c == format!("GET /r2/buckets/{}/objects?per_page=1000&prefix=s%2F", deployed.name));
    let uploaded = calls.iter().position(|c| *c == format!("PUT /workers/scripts/{}", deployed.name));
    assert!(checked.is_some() && checked < uploaded, "{calls:?}");
    assert!(Record::read(&stand.account).unwrap().phase0);
}

#[test]
fn undo_asks_the_bucket_itself_whether_it_is_there_not_its_lock() {
    let mut cloud = his();
    // A bucket nobody locked: its lock reads 404.
    let mut unlocked = StandBucket { rules: Value::Null, ..Default::default() };
    unlocked.objects.insert("m/0123/1".into(), ("2026-10-29T10:00:00Z".into(), false));
    cloud.buckets.insert("pile-poc-cccc3333".into(), unlocked);
    let stand = Stand::new(cloud);
    let undone = deploy::undo(&stand.account, "pile-poc-cccc3333").unwrap();
    assert!(undone.left.is_empty(), "{undone}");
    assert!(undone.removed.contains(&"the bucket pile-poc-cccc3333".to_owned()), "{undone}");
    assert!(!stand.cloud.lock().unwrap().buckets.contains_key("pile-poc-cccc3333"));

    // A bucket that isn't there: nothing more is asked of it.
    let stand = Stand::new(his());
    deploy::undo(&stand.account, "pile-poc-dddd4444").unwrap();
    let calls = stand.calls();
    assert_eq!(calls.last().unwrap(), "GET /r2/buckets/pile-poc-dddd4444", "{calls:?}");
}

#[test]
fn cleanup_removes_only_pile_poc_things_and_names_what_it_couldnt() {
    let mut cloud = his();
    cloud.scripts.push("pile-poc-aaaa1111".into());
    cloud.namespaces.push(("pile-poc-aaaa1111_Doorbell".into(), "pile-poc-aaaa1111".into()));
    cloud.namespaces.push(("my-site_Counter".into(), "my-site".into()));
    for name in ["pile-poc-aaaa1111", "pile-poc-bbbb2222", "xpile-poc-1"] {
        cloud.buckets.insert(name.into(), StandBucket { rules: json!([]), ..Default::default() });
    }
    let held = cloud.buckets.get_mut("pile-poc-bbbb2222").unwrap();
    held.rules = json!([{ "id": "pile-poc-chunks", "enabled": true, "prefix": "c/", "condition": { "type": "Age", "maxAgeSeconds": 86400 } }]);
    held.objects.insert("c/0123".into(), ("2026-10-29T10:00:00Z".into(), true));
    held.objects.insert("m/0123/1".into(), ("2026-10-29T10:00:00Z".into(), false));
    let stand = Stand::new(cloud);

    let undone = deploy::cleanup(&stand.account).unwrap();
    let names: Vec<&str> = undone.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, ["pile-poc-aaaa1111", "pile-poc-bbbb2222"]);
    assert!(undone[0].left.is_empty(), "{}", undone[0]);
    assert_eq!(undone[1].left.len(), 2, "{}", undone[1]);
    assert!(undone[1].left[0].contains("pile-poc-bbbb2222/c/0123"), "{}", undone[1]);
    assert!(undone[1].left[0].contains("until 2026-10-30T10:00:00Z"), "{}", undone[1]);
    assert!(undone[1].left[1].contains("the bucket pile-poc-bbbb2222"), "{}", undone[1]);

    let cloud = stand.cloud.lock().unwrap();
    assert_eq!(cloud.scripts, ["my-site", "pile-api"]);
    assert_eq!(cloud.buckets.keys().collect::<Vec<_>>(), ["pile-j0urnal1", "pile-poc-bbbb2222", "xpile-poc-1"]);
    assert_eq!(cloud.namespaces, [("my-site_Counter".to_owned(), "my-site".to_owned())]);
    for call in stand.calls() {
        for theirs in ["my-site", "pile-api", "pile-j0urnal1", "xpile-poc-1"] {
            assert!(!call.contains(theirs), "{call}");
        }
    }
}

#[test]
fn the_credentials_never_show_in_what_is_said() {
    let creds = credentials();
    let shown = format!("{creds:?} {} {:?}", creds.token, creds.account);
    assert!(!shown.contains(TOKEN) && !shown.contains(ACCOUNT), "{shown}");

    // Cloudflare saying them back, and a network failure on a path holding the account.
    let stand = Stand::new(Cloud { echo_secrets: true, failing: vec![("GET", "/workers/subdomain")], ..his() });
    let failure = stand.account.guarded.call(&Action::ReadSubdomain).unwrap_err();
    let stopped = deploy::deploy(&stand.account, false, || Ok(a_bundle())).unwrap_err();
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let guarded = Guarded::stand_in(&format!("http://127.0.0.1:{port}/client/v4"), credentials()).unwrap();
        guarded.call(&Action::ListScripts).unwrap_err()
    };
    for said in [
        failure.to_string(),
        format!("{failure:?}"),
        stopped.to_string(),
        format!("{stopped:?}"),
        closed.to_string(),
        format!("{closed:?}"),
        format!("{:?}", stand.account),
    ] {
        assert!(!said.contains(TOKEN) && !said.contains(ACCOUNT), "{said}");
    }
    assert!(failure.to_string().contains("[redacted]"), "{failure}");

    // Nor anywhere but Cloudflare or this machine, the host read as a URL reads it.
    for elsewhere in [
        "https://example.com/client/v4",
        "http://127.0.0.1.example.com:8080/client/v4",
        "http://127.0.0.1:8080@example.com/client/v4",
        "http://example.com/127.0.0.1:8080/",
        "http://127.0.0.2:8080/client/v4",
        "https://127.0.0.1:8080/client/v4",
        "http://127.0.0.1/client/v4",
        "http://127.0.0.1:+8080/client/v4",
        "http://127.0.0.1:0/client/v4",
        "http://127.0.0.1:8080\\@example.com/",
        "http://localhost:8080?@example.com/",
    ] {
        assert!(matches!(Guarded::stand_in(elsewhere, credentials()), Err(Failure::Refused(_))), "{elsewhere}");
    }
    for here in ["http://127.0.0.1:8080/client/v4", "http://localhost:8080/client/v4"] {
        assert!(Guarded::stand_in(here, credentials()).is_ok(), "{here}");
    }
}

#[test]
fn credentials_come_from_the_environment_else_the_file_and_what_is_missing_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cloudflare.env");
    let nothing = |_: &str| None;

    let missing: Missing = Credentials::from_sources(nothing, &file).unwrap_err();
    assert!((missing.account, missing.token, missing.file_found) == (true, true, false));
    let said = missing.to_string();
    assert!(said.contains("CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN aren't set"), "{said}");
    assert!(said.contains("doesn't exist") && said.contains("Workers Scripts · Edit"), "{said}");

    std::fs::write(&file, format!("# pile POC\nexport CLOUDFLARE_ACCOUNT_ID=\"{ACCOUNT}\"\nCLOUDFLARE_API_TOKEN={TOKEN}\n")).unwrap();
    let from_file = Credentials::from_sources(nothing, &file).unwrap();
    assert_eq!(from_file.token, pile_server_worker::deploy::guard::Secret::new(TOKEN));
    // The environment first.
    let env = |key: &str| (key == "CLOUDFLARE_API_TOKEN").then(|| "from-env".to_owned());
    assert_eq!(Credentials::from_sources(env, &file).unwrap().token, pile_server_worker::deploy::guard::Secret::new("from-env"));

    std::fs::write(&file, "CLOUDFLARE_ACCOUNT_ID=not-an-account\n").unwrap();
    let missing = Credentials::from_sources(nothing, &file).unwrap_err();
    let said = missing.to_string();
    assert!(said.contains("CLOUDFLARE_API_TOKEN isn't set") && said.contains("isn't well formed"), "{said}");
    assert!(!said.contains("not-an-account"), "{said}");
}
