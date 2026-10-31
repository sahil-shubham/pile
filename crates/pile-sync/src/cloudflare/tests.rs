//! The sign-in and the bucket it makes, against a stand-in for Cloudflare (OAuth, the API and
//! R2's S3 endpoint on one local server) and a stand-in browser.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::test_http::{Reply, Request, Server, serve};

const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";

/// How the stand-in Cloudflare behaves.
#[derive(Clone, Default)]
struct Fake {
    /// The scopes the token response says were granted; `None` leaves `scope` out.
    granted: Option<&'static str>,
    /// The token endpoint refuses the code.
    bad_code: bool,
    /// Making a bucket fails as it does when R2 is off.
    r2_off: bool,
    /// Account tokens can't be made.
    no_tokens: bool,
    /// Names already in the bucket.
    objects: Vec<&'static str>,
    accounts: Vec<(&'static str, &'static str)>,
    /// The bucket's lock rules to begin with.
    rules: Option<Value>,
    /// Set as the token endpoint answers: a cancel that comes while the code is traded.
    cancel_on_token: Option<Arc<AtomicBool>>,
    /// The account's tokens (id, name), as the API makes and deletes them.
    tokens: Tokens,
    /// Making a token goes through, but its answer never arrives.
    lose_token_answer: bool,
    /// The account's tokens can't be listed.
    no_token_list: bool,
    /// Tokens can't be deleted.
    no_delete: bool,
    /// Where every Worker answers (`Cloudflare::workers_dev`): a native server standing in.
    worker: Option<String>,
    /// The account's Worker scripts: each one's name and its last upload, as sent.
    scripts: Scripts,
    /// Uploading a script is refused.
    upload_fails: bool,
    /// Each API call is refused (HTTP 403, as Cloudflare says it) unless the scopes granted
    /// (`granted`) include one of the permissions Cloudflare's API reference accepts for it
    /// (`accepted`).
    enforce: bool,
}

/// The OAuth scope ids (`GET /client/v4/oauth/scopes`) whose permissions Cloudflare's API
/// reference lists as "Accepted Permissions (at least one required)" for `method path`, read
/// 2026-10-31 at developers.cloudflare.com/api: Workers Scripts Write `workers-scripts.write`,
/// Workers Scripts Read `workers-scripts.read`, Workers Admin `workers-scripts.admin`, Workers
/// Editor `workers-scripts.edit`, Workers Content Read-Only `workers-scripts.content_read`,
/// Workers Metadata Read-Only `workers-scripts.metadata_read`, Workers R2 Storage Write/Read
/// `workers-r2.write`/`.read`, Account API Tokens Write `account-api-tokens.write`. Creating a
/// Worker (an upload to a name the account doesn't have) takes Admin or Scripts Write: "Editor
/// … Cannot create or delete Workers" (developers.cloudflare.com/workers/authorization/workers).
/// `None`: a call pile makes whose page lists none (the accounts; a bucket's lock, taken as R2
/// Write).
fn accepted(method: &str, path: &str, script_exists: impl Fn(&str) -> bool) -> &'static [&'static str] {
    const READ_SCRIPTS: &[&str] = &[
        "workers-scripts.write",
        "workers-scripts.read",
        "workers-scripts.admin",
        "workers-scripts.edit",
        "workers-scripts.content_read",
        "workers-scripts.metadata_read",
    ];
    const EDIT_SCRIPT: &[&str] = &["workers-scripts.write", "workers-scripts.admin", "workers-scripts.edit"];
    const MAKE_OR_DELETE_SCRIPT: &[&str] = &["workers-scripts.write", "workers-scripts.admin"];
    let path = path.split('?').next().unwrap_or(path);
    let scripts = format!("/accounts/{ACCOUNT}/workers/scripts");
    let script = path.strip_prefix(&format!("{scripts}/")).map(|rest| rest.split('/').next().unwrap_or(rest));
    match (method, path) {
        ("GET", "/accounts") => &["account-settings.read"],
        // Its page lists Workers Scripts Write or Read; Sahil's run (2026-10-31) got through it
        // with Workers Editor, which takes in Content Read-Only, what Scripts Read became.
        ("GET", p) if p.ends_with("/workers/subdomain") => READ_SCRIPTS,
        ("GET", p) if p == scripts => READ_SCRIPTS,
        ("GET", p) if p.ends_with("/settings") => READ_SCRIPTS,
        ("PUT", _) if script.is_some_and(|s| !script_exists(s)) => MAKE_OR_DELETE_SCRIPT,
        ("PUT", _) | ("POST", _) if script.is_some() => EDIT_SCRIPT,
        ("DELETE", _) if script.is_some() => MAKE_OR_DELETE_SCRIPT,
        ("GET", p) if p.contains("/r2/buckets") && !p.ends_with("/lock") => &["workers-r2.write", "workers-r2.read"],
        (_, p) if p.contains("/r2/buckets") => &["workers-r2.write"],
        (_, p) if p.contains("/tokens") => &["account-api-tokens.write"],
        _ => &[],
    }
}

/// A scope and what its role takes in: Admin includes Editor, which includes Content
/// Read-Only, which includes Metadata Read-Only.
fn implied(scope: &str) -> Vec<&str> {
    match scope {
        "workers-scripts.admin" => vec![scope, "workers-scripts.edit", "workers-scripts.content_read", "workers-scripts.metadata_read"],
        "workers-scripts.edit" => vec![scope, "workers-scripts.content_read", "workers-scripts.metadata_read"],
        "workers-scripts.content_read" => vec![scope, "workers-scripts.metadata_read"],
        other => vec![other],
    }
}

/// The stand-in account's Worker scripts: (name, the last upload's body as text).
#[derive(Clone, Default)]
struct Scripts(Arc<Mutex<Vec<(String, String)>>>);

impl Scripts {
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(n, _)| n.clone()).collect()
    }

    fn upload(&self, name: &str) -> Option<String> {
        self.0.lock().unwrap().iter().find(|(n, _)| n == name).map(|(_, u)| u.clone())
    }
}

/// The bucket an upload binds as `BUCKET`.
fn bound_in(upload: &str) -> Option<String> {
    let at = upload.find(r#""name":"BUCKET""#)?;
    let object = &upload[upload[..at].rfind('{')?..at + upload[at..].find('}')?];
    let start = object.find(r#""bucket_name":""#)? + r#""bucket_name":""#.len();
    Some(object[start..start + object[start..].find('"')?].to_owned())
}

/// The stand-in account's tokens: `token-id`, `token-id-2`, … with values `token-value`, ….
/// How many were made, and those there are (id, name).
#[derive(Clone, Default)]
struct Tokens(Arc<Mutex<Made>>);

type Made = (usize, Vec<(String, String)>);

impl Tokens {
    fn make(&self, name: &str) -> (String, String) {
        let mut tokens = self.0.lock().unwrap();
        tokens.0 += 1;
        let n = tokens.0;
        let (id, value) = if n == 1 {
            ("token-id".to_owned(), "token-value".to_owned())
        } else {
            (format!("token-id-{n}"), format!("token-value-{n}"))
        };
        tokens.1.push((id.clone(), name.to_owned()));
        (id, value)
    }

    /// The tokens there are, by name.
    fn names(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .1
            .iter()
            .map(|(_, n)| n.clone())
            .collect()
    }

    fn ids(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .1
            .iter()
            .map(|(id, _)| id.clone())
            .collect()
    }
}

fn stand_in(fake: Fake) -> (Cloudflare, Server) {
    let lock: Arc<Mutex<Value>> = Arc::new(Mutex::new(json!({
        "rules": fake.rules.clone().unwrap_or(json!([]))
    })));
    let workers_dev = fake.worker.clone();
    let server = serve(move |r: &Request| {
        let path = r.path();
        match (r.method.as_str(), path) {
            ("POST", "/oauth2/token") if fake.bad_code => Reply::json(
                400,
                json!({ "error": "invalid_grant", "error_description": "The code expired" }),
            ),
            ("POST", "/oauth2/token") => {
                if let Some(cancel) = &fake.cancel_on_token {
                    cancel.store(true, Ordering::Relaxed);
                }
                let mut body = json!({ "access_token": "oauth-token", "token_type": "bearer" });
                if let Some(granted) = fake.granted {
                    body["scope"] = json!(granted);
                }
                Reply::json(200, body)
            }
            ("POST", "/oauth2/revoke") => Reply::new(200, ""),
            _ if path.starts_with("/client/v4/") => {
                assert_eq!(r.header("authorization"), Some("Bearer oauth-token"));
                api(&fake, &lock, r, &r.target["/client/v4".len()..])
            }
            // R2's S3 endpoint: a listing.
            ("GET", _) => {
                let contents: String = fake
                    .objects
                    .iter()
                    .map(|k| {
                        format!(
                            "<Contents><Key>{k}</Key><LastModified>2026-10-25T00:00:00Z\
                             </LastModified><ETag>\"x\"</ETag><Size>1</Size></Contents>"
                        )
                    })
                    .collect();
                Reply::new(
                    200,
                    format!(
                        "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><IsTruncated>false</IsTruncated>{contents}</ListBucketResult>"
                    ),
                )
            }
            _ => Reply::new(404, ""),
        }
    });
    let cloudflare = Cloudflare {
        client_id: "pile-client".into(),
        authorize: format!("{}/oauth2/auth", server.url),
        token: format!("{}/oauth2/token", server.url),
        revoke: format!("{}/oauth2/revoke", server.url),
        api: format!("{}/client/v4", server.url),
        port: 0,
        s3_endpoint: Some(server.url.clone()),
        workers_dev,
    };
    (cloudflare, server)
}

fn api(fake: &Fake, lock: &Mutex<Value>, r: &Request, path: &str) -> Reply {
    let ok = |result: Value| {
        Reply::json(
            200,
            json!({ "success": true, "errors": [], "result": result }),
        )
    };
    let refused = |status, code, message: &str| {
        Reply::json(
            status,
            json!({ "success": false, "errors": [{ "code": code, "message": message }] }),
        )
    };
    let accounts = if fake.accounts.is_empty() {
        vec![(ACCOUNT, "Sahil's account")]
    } else {
        fake.accounts.clone()
    };
    let buckets = format!("/accounts/{ACCOUNT}/r2/buckets");
    if fake.enforce {
        let granted: Vec<&str> = fake.granted.unwrap_or_default().split_whitespace().flat_map(implied).collect();
        let needs = accepted(r.method.as_str(), path, |name| fake.scripts.names().iter().any(|s| s == name));
        if !needs.is_empty() && !needs.iter().any(|n| granted.contains(n)) {
            return refused(403, 0, "No access to the specified resource.");
        }
    }
    match (r.method.as_str(), path) {
        ("GET", p) if p.starts_with("/accounts?") => ok(json!(
            accounts
                .iter()
                .map(|(id, name)| json!({ "id": id, "name": name }))
                .collect::<Vec<_>>()
        )),
        ("GET", p) if p.starts_with(&format!("{buckets}?")) => {
            ok(json!({ "buckets": [{ "name": "photos" }, { "name": "pile-old" }] }))
        }
        ("POST", p) if p == buckets && fake.r2_off => refused(
            403,
            10042,
            "Please enable R2 through the Cloudflare Dashboard.",
        ),
        ("POST", p) if p == buckets => {
            let body: Value = serde_json::from_slice(&r.body).unwrap();
            ok(json!({ "name": body["name"] }))
        }
        ("GET", p) if p.ends_with("/lock") => ok(lock.lock().unwrap().clone()),
        ("PUT", p) if p.ends_with("/lock") => {
            *lock.lock().unwrap() = serde_json::from_slice(&r.body).unwrap();
            ok(json!({}))
        }
        ("GET", p) if p.contains("/tokens/permission_groups") && fake.no_tokens => {
            refused(403, 9109, "Unauthorized to access requested resource")
        }
        ("GET", p) if p.contains("/tokens/permission_groups") => {
            assert!(
                p.contains("name=Workers%20R2%20Storage%20Bucket%20Item%20Write"),
                "{p}"
            );
            ok(
                json!([{ "id": "group-item-write", "name": "Workers R2 Storage Bucket Item Write" }]),
            )
        }
        ("POST", p) if p == format!("/accounts/{ACCOUNT}/tokens") => {
            let body: Value = serde_json::from_slice(&r.body).unwrap();
            let (id, value) = fake.tokens.make(body["name"].as_str().unwrap());
            if fake.lose_token_answer {
                return Reply::dropped();
            }
            ok(json!({ "id": id, "value": value }))
        }
        ("GET", p) if p.starts_with(&format!("/accounts/{ACCOUNT}/tokens?")) => {
            if fake.no_token_list {
                return refused(403, 9109, "Unauthorized to access requested resource");
            }
            let tokens = fake.tokens.0.lock().unwrap();
            Reply::json(
                200,
                json!({ "success": true, "errors": [], "result_info": { "total_pages": 1 },
                    "result": tokens.1.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>() }),
            )
        }
        ("DELETE", p) if p.starts_with(&format!("/accounts/{ACCOUNT}/tokens/")) => {
            if fake.no_delete {
                return refused(403, 9109, "Unauthorized to access requested resource");
            }
            let id = p.rsplit('/').next().unwrap();
            let mut tokens = fake.tokens.0.lock().unwrap();
            let before = tokens.1.len();
            tokens.1.retain(|(t, _)| t != id);
            if tokens.1.len() == before {
                return refused(404, 1003, "Token not found");
            }
            ok(json!({ "id": id }))
        }
        ("DELETE", p) if p.starts_with(&format!("{buckets}/")) => ok(json!({})),
        ("GET", p) if p == format!("/accounts/{ACCOUNT}/workers/subdomain") => ok(json!({ "subdomain": "someone" })),
        ("GET", p) if p == format!("/accounts/{ACCOUNT}/workers/scripts") => {
            ok(json!(fake.scripts.names().iter().map(|n| json!({ "id": n })).collect::<Vec<_>>()))
        }
        ("PUT", _) if fake.upload_fails => refused(400, 10021, "Uploaded script has errors"),
        ("PUT", p) if p.starts_with(&format!("/accounts/{ACCOUNT}/workers/scripts/")) => {
            let name = p.rsplit('/').next().unwrap().to_owned();
            let mut scripts = fake.scripts.0.lock().unwrap();
            scripts.retain(|(n, _)| *n != name);
            scripts.push((name, r.text()));
            ok(json!({}))
        }
        ("POST", p) if p.ends_with("/subdomain") => ok(json!({ "enabled": true })),
        ("GET", p) if p.ends_with("/settings") => {
            let name = p.trim_end_matches("/settings").rsplit('/').next().unwrap();
            match fake.scripts.upload(name).and_then(|u| bound_in(&u)) {
                Some(bucket) => ok(json!({ "bindings": [{ "type": "r2_bucket", "name": "BUCKET", "bucket_name": bucket }] })),
                None => refused(404, 10007, "This Worker doesn't exist"),
            }
        }
        ("DELETE", p) if p.starts_with(&format!("/accounts/{ACCOUNT}/workers/scripts/")) => {
            let name = p.split('?').next().unwrap().rsplit('/').next().unwrap().to_owned();
            fake.scripts.0.lock().unwrap().retain(|(n, _)| *n != name);
            ok(json!({}))
        }
        _ => refused(404, 7003, "No route for that URI"),
    }
}

/// The browser: opens `url` (Cloudflare's page), and comes back to pile with what `answer`
/// makes of the state pile sent.
fn browser(url: &str, answer: impl FnOnce(&str) -> String + Send + 'static) {
    let query = url.split_once('?').unwrap().1;
    let params = parse_form(query);
    let param = |name: &str| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    let (redirect, state) = (param("redirect_uri"), param("state"));
    std::thread::spawn(move || {
        let origin = redirect.trim_end_matches(CALLBACK).to_owned();
        // On the way: the page's icon, which isn't the callback.
        let _ = ureq::get(&format!("{origin}/favicon.ico")).call();
        let _ = ureq::get(&format!("{redirect}?{}", answer(&state))).call();
    });
}

fn signed_in(fake: Fake) -> (Session, Server, String) {
    let (cloudflare, server) = stand_in(fake);
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| {
        format!("code=the-code&state={}", encode(state))
    });
    let session = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap();
    (session, server, url)
}

#[test]
fn signing_in_makes_a_locked_bucket_and_a_key_for_it_alone() {
    let (session, server, url) = signed_in(Fake {
        granted: Some("account-settings.read workers-r2.write account-api-tokens.write"),
        ..Fake::default()
    });
    // The page asked for: a code, with PKCE, the scopes, back to the loopback address.
    let asked = parse_form(url.split_once('?').unwrap().1);
    let asked = |name: &str| {
        asked
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    assert_eq!(asked("response_type"), "code");
    assert_eq!(asked("client_id"), "pile-client");
    assert_eq!(asked("code_challenge_method"), "S256");
    assert_eq!(
        asked("scope"),
        "account-settings.read workers-r2.write account-api-tokens.write"
    );
    assert!(asked("redirect_uri").starts_with("http://127.0.0.1:"));
    assert!(asked("redirect_uri").ends_with("/pile/oauth/callback"));
    // The code was traded with the verifier the challenge came from.
    let traded = server
        .requests()
        .into_iter()
        .find(|r| r.path() == "/oauth2/token")
        .unwrap();
    let traded = parse_form(&traded.text());
    let traded = |name: &str| {
        traded
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    assert_eq!(traded("grant_type"), "authorization_code");
    assert_eq!(traded("code"), "the-code");
    assert_eq!(traded("redirect_uri"), asked("redirect_uri"));
    assert_eq!(
        base64url(&Sha256::digest(traded("code_verifier").as_bytes())),
        asked("code_challenge")
    );

    assert_eq!(
        session.accounts().unwrap(),
        vec![Account {
            id: ACCOUNT.into(),
            name: "Sahil's account".into()
        }]
    );
    assert_eq!(session.buckets(ACCOUNT).unwrap(), ["photos", "pile-old"]);
    let made = session
        .make(ACCOUNT, &Bucket::New, "Sahil's MacBook Pro", "2026-10-25")
        .unwrap();
    made.locked.unwrap();
    let c = &made.connection;
    assert!(
        c.bucket.starts_with("pile-") && c.bucket.len() == 13,
        "{}",
        c.bucket
    );
    assert_eq!(c.key_id, "token-id");
    assert_eq!(c.secret, hex(&Sha256::digest(b"token-value")));
    assert_eq!(c.region(), "auto");
    assert_eq!(c.key.len(), 64);
    c.keys().unwrap();

    let requests = server.requests();
    let body = |method: &str, suffix: &str| -> Value {
        let r = requests
            .iter()
            .find(|r| r.method == method && r.path().ends_with(suffix))
            .unwrap_or_else(|| panic!("no {method} …{suffix}"));
        serde_json::from_slice(&r.body).unwrap()
    };
    assert_eq!(body("POST", "/r2/buckets")["name"], c.bucket.as_str());
    let rules = body("PUT", "/lock")["rules"].clone();
    for prefix in ["c/", "o/", "j/"] {
        assert!(
            rules
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["prefix"] == prefix
                    && r["enabled"] == true
                    && r["condition"]["type"] == "Indefinite"),
            "{rules}"
        );
    }
    let token = body("POST", "/tokens");
    // Named for this device and day, with the id that tells it from any other of pile's.
    let name = token["name"].as_str().unwrap();
    let id = name
        .strip_prefix("pile · Sahil's MacBook Pro · 2026-10-25 · ")
        .unwrap_or_else(|| panic!("{name}"));
    assert!(
        id.len() == 4 && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        "{id}"
    );
    assert_eq!(c.minted.as_ref().unwrap().name, name);
    let policy = &token["policies"][0];
    assert_eq!(policy["effect"], "allow");
    assert_eq!(policy["permission_groups"][0]["id"], "group-item-write");
    let resources = policy["resources"].as_object().unwrap();
    assert_eq!(
        resources.keys().collect::<Vec<_>>(),
        [&format!(
            "com.cloudflare.edge.r2.bucket.{ACCOUNT}_default_{}",
            c.bucket
        )],
        "that bucket and nothing else"
    );

    session.revoke();
    let revoked = server
        .requests()
        .into_iter()
        .find(|r| r.path() == "/oauth2/revoke")
        .expect("the sign-in is revoked once the key is made");
    assert!(revoked.text().contains("token=oauth-token"));
}

/// What was asked of the stand-in, as `METHOD path`, in order.
fn requests_of(server: &Server) -> Vec<String> {
    server
        .requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.path()))
        .collect()
}

fn position(asked: &[String], what: &str) -> usize {
    asked
        .iter()
        .position(|a| a.starts_with(what) || a.ends_with(what))
        .unwrap_or_else(|| panic!("never asked {what}: {asked:#?}"))
}

#[test]
fn the_lock_comes_last_once_the_key_works_and_the_bucket_is_taken() {
    let (session, server, _) = signed_in(Fake::default());
    let made = session
        .make(ACCOUNT, &Bucket::New, "Mac", "2026-10-25")
        .unwrap();
    made.locked.unwrap();
    let asked = requests_of(&server);
    let (token, listed, lock) = (
        position(
            &asked,
            "POST /client/v4/accounts/0123456789abcdef0123456789abcdef/tokens",
        ),
        position(&asked, &format!("GET /{}", made.connection.bucket)),
        position(&asked, "PUT /client/v4/accounts/"),
    );
    assert!(token < listed && listed < lock, "{asked:#?}");
    // The whole bucket is listed, not just the manifests.
    let listing = server
        .requests()
        .into_iter()
        .find(|r| {
            r.method == "GET"
                && r.path()
                    .starts_with(&format!("/{}", made.connection.bucket))
        })
        .unwrap();
    assert!(!listing.target.contains("prefix=m"), "{}", listing.target);
}

#[test]
fn a_bucket_holding_anything_is_refused_unlocked_and_its_key_removed() {
    for (objects, failure) in [
        (vec!["m/abc/1"], Failure::BucketInUse("pile-old".into())),
        (vec!["c/chunk"], Failure::BucketNotEmpty("pile-old".into())),
        (
            vec!["o/object", "photos/cat.jpg"],
            Failure::BucketNotEmpty("pile-old".into()),
        ),
        (
            vec!["notes.txt"],
            Failure::BucketNotEmpty("pile-old".into()),
        ),
    ] {
        let (session, server, _) = signed_in(Fake {
            objects: objects.clone(),
            ..Fake::default()
        });
        let refused = session
            .make(
                ACCOUNT,
                &Bucket::Existing("pile-old".into()),
                "Mac",
                "2026-10-25",
            )
            .unwrap_err();
        assert_eq!(refused, failure, "{objects:?}");
        let asked = requests_of(&server);
        assert!(
            !asked.iter().any(|a| a.ends_with("/lock")),
            "no lock looked at or set on a bucket pile didn't take: {asked:#?}"
        );
        assert!(
            asked
                .iter()
                .any(|a| a == &format!("DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id")),
            "the key made for it is removed again: {asked:#?}"
        );
        assert!(
            !asked
                .iter()
                .any(|a| a.starts_with("DELETE") && a.contains("/r2/buckets/")),
            "a bucket that was there is left as it was"
        );
    }

    let (session, _server, _) = signed_in(Fake::default());
    let made = session
        .make(
            ACCOUNT,
            &Bucket::Existing("pile-empty".into()),
            "Mac",
            "2026-10-25",
        )
        .unwrap();
    assert_eq!(made.connection.bucket, "pile-empty");
}

#[test]
fn a_rule_under_piles_id_counts_only_if_it_is_exactly_piles() {
    let theirs = json!({ "id": "keep-logs", "enabled": true, "prefix": "logs/",
        "condition": { "type": "Age", "maxAgeSeconds": 86400 } });
    let right = |id: &str, prefix: &str| json!({ "id": id, "enabled": true, "prefix": prefix, "condition": { "type": "Indefinite" } });
    for (case, start) in [
        (
            "off",
            json!([theirs, { "id": "pile-chunks", "enabled": false, "prefix": "c/", "condition": { "type": "Indefinite" } }, right("pile-objects", "o/")]),
        ),
        (
            "another prefix",
            json!([
                theirs,
                right("pile-chunks", "x/"),
                right("pile-objects", "o/")
            ]),
        ),
        (
            "for a time",
            json!([theirs, right("pile-chunks", "c/"), { "id": "pile-objects", "enabled": true, "prefix": "o/", "condition": { "type": "Age", "maxAgeSeconds": 60 } }]),
        ),
        (
            "twice",
            json!([
                theirs,
                right("pile-chunks", "c/"),
                right("pile-chunks", "c/"),
                right("pile-objects", "o/")
            ]),
        ),
    ] {
        let (session, server, _) = signed_in(Fake {
            rules: Some(start),
            ..Fake::default()
        });
        session
            .make(
                ACCOUNT,
                &Bucket::Existing("pile-empty".into()),
                "Mac",
                "2026-10-25",
            )
            .unwrap()
            .locked
            .unwrap();
        let set = server
            .requests()
            .into_iter()
            .find(|r| r.method == "PUT" && r.path().ends_with("/lock"))
            .unwrap_or_else(|| panic!("{case}: pile's lock wasn't set"));
        let rules: Value = serde_json::from_slice(&set.body).unwrap();
        let rules = rules["rules"].as_array().unwrap().clone();
        assert_eq!(
            rules.iter().filter(|r| **r == theirs).count(),
            1,
            "{case}: their rule stays"
        );
        for (id, prefix) in [
            ("pile-chunks", "c/"),
            ("pile-objects", "o/"),
            ("pile-joins", "j/"),
        ] {
            let same: Vec<&Value> = rules.iter().filter(|r| r["id"] == id).collect();
            assert_eq!(same, [&right(id, prefix)], "{case}: {id}");
        }
    }

    // Exactly pile's already: nothing is set.
    let (session, server, _) = signed_in(Fake {
        rules: Some(json!([
            theirs,
            right("pile-chunks", "c/"),
            right("pile-objects", "o/"),
            right("pile-joins", "j/")
        ])),
        ..Fake::default()
    });
    let made = session
        .make(
            ACCOUNT,
            &Bucket::Existing("pile-empty".into()),
            "Mac",
            "2026-10-25",
        )
        .unwrap();
    made.locked.unwrap();
    assert!(
        !requests_of(&server)
            .iter()
            .any(|a| a.starts_with("PUT") && a.ends_with("/lock"))
    );
}

#[test]
fn undoing_takes_back_the_lock_the_token_and_a_bucket_pile_made() {
    let before = json!([{ "id": "keep-logs", "enabled": true, "prefix": "logs/",
        "condition": { "type": "Indefinite" } }]);
    let (session, server, _) = signed_in(Fake {
        rules: Some(before.clone()),
        ..Fake::default()
    });
    let made = session
        .make(
            ACCOUNT,
            &Bucket::Existing("pile-empty".into()),
            "Mac",
            "2026-10-25",
        )
        .unwrap();
    session.undo(&made.undo).unwrap();
    let puts: Vec<Value> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "PUT" && r.path().ends_with("/lock"))
        .map(|r| serde_json::from_slice::<Value>(&r.body).unwrap()["rules"].clone())
        .collect();
    assert_eq!(puts.last(), Some(&before), "the rules as they were");
    let asked = requests_of(&server);
    assert!(
        asked
            .iter()
            .any(|a| a.ends_with("/tokens/token-id") && a.starts_with("DELETE"))
    );
    assert!(
        !asked
            .iter()
            .any(|a| a.starts_with("DELETE") && a.contains("/r2/buckets/")),
        "not their bucket"
    );

    let (session, server, _) = signed_in(Fake::default());
    let made = session
        .make(ACCOUNT, &Bucket::New, "Mac", "2026-10-25")
        .unwrap();
    session.undo(&made.undo).unwrap();
    let then = requests_of(&server);
    assert!(
        then.iter()
            .any(|a| a.ends_with("/tokens/token-id") && a.starts_with("DELETE"))
    );
    assert!(
        then.iter().any(|a| a
            == &format!(
                "DELETE /client/v4/accounts/{ACCOUNT}/r2/buckets/{}",
                made.connection.bucket
            )),
        "the bucket it made: {then:#?}"
    );
}

#[test]
fn a_cancel_while_the_code_is_traded_revokes_what_came_back() {
    let cancel = Arc::new(AtomicBool::new(false));
    let (cloudflare, server) = stand_in(Fake {
        cancel_on_token: Some(cancel.clone()),
        ..Fake::default()
    });
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    let redirect = sign_in.redirect().to_owned();
    browser(&url, |state| {
        format!("code=the-code&state={}", encode(state))
    });
    let failure = sign_in
        .finish(&cancel, Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(failure, Failure::Cancelled);
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.path() == "/oauth2/revoke"),
        "the token nobody will use is revoked"
    );
    // And nothing listens for the browser any more.
    let host = redirect
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    assert!(std::net::TcpStream::connect(host).is_err());
}

#[test]
fn a_sign_in_from_elsewhere_is_refused() {
    let (cloudflare, _server) = stand_in(Fake::default());
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |_| "code=the-code&state=someone-elses".into());
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(failure, Failure::StateMismatch);
}

#[test]
fn saying_no_on_cloudflares_page_says_so() {
    let (cloudflare, _server) = stand_in(Fake::default());
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| {
        format!(
            "error=access_denied&error_description=The+resource+owner+denied+the+request&state={}",
            encode(state)
        )
    });
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(
        failure,
        Failure::Denied("The resource owner denied the request".into())
    );
    assert!(!failure.use_s3_instead());

    let (cloudflare, _server) = stand_in(Fake {
        bad_code: true,
        ..Fake::default()
    });
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| format!("code=old&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(failure, Failure::Denied("The code expired".into()));
}

#[test]
fn a_scope_left_out_sends_people_to_the_s3_section() {
    let (cloudflare, server) = stand_in(Fake {
        granted: Some("account-settings.read workers-r2.write"),
        ..Fake::default()
    });
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| format!("code=c&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(
        failure,
        Failure::MissingScopes(vec!["account-api-tokens.write".into()])
    );
    assert!(failure.use_s3_instead());
    assert!(
        failure.to_string().contains("Another S3 bucket…"),
        "{failure}"
    );
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.path() == "/oauth2/revoke"),
        "a sign-in that can't be used is revoked"
    );

    // Cloudflare saying nothing of scopes, then refusing the token.
    let (session, _server, _) = signed_in(Fake {
        no_tokens: true,
        ..Fake::default()
    });
    let failure = session
        .make(ACCOUNT, &Bucket::New, "Mac", "2026-10-25")
        .unwrap_err();
    assert_eq!(
        failure,
        Failure::MissingScopes(vec!["account-api-tokens.write".into()])
    );
}

#[test]
fn r2_switched_off_says_where_to_switch_it_on() {
    let (session, _server, _) = signed_in(Fake {
        r2_off: true,
        ..Fake::default()
    });
    let failure = session
        .make(ACCOUNT, &Bucket::New, "Mac", "2026-10-25")
        .unwrap_err();
    assert_eq!(failure, Failure::NoR2);
    assert!(failure.to_string().contains("R2 → Overview"), "{failure}");
}

#[test]
fn every_account_is_offered() {
    let (session, _server, _) = signed_in(Fake {
        accounts: vec![
            (ACCOUNT, "Personal"),
            ("fedcba9876543210fedcba9876543210", "Work"),
        ],
        ..Fake::default()
    });
    let names: Vec<String> = session
        .accounts()
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(names, ["Personal", "Work"]);
}

#[test]
fn no_network_cancelling_and_waiting_too_long_each_say_so() {
    // Nothing listens where the token endpoint is.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let (mut cloudflare, _server) = stand_in(Fake::default());
    cloudflare.token = format!("{dead}/oauth2/token");
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| format!("code=c&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert!(matches!(failure, Failure::Network(_)), "{failure:?}");

    let (cloudflare, _server) = stand_in(Fake::default());
    let (sign_in, _) = SignIn::start(&cloudflare).unwrap();
    let failure = sign_in
        .finish(&AtomicBool::new(true), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(failure, Failure::Cancelled);
    let (sign_in, _) = SignIn::start(&cloudflare).unwrap();
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(failure, Failure::TimedOut);
}

#[test]
fn pkce_and_forms_encode_as_the_rfcs_say() {
    // RFC 7636, appendix B.
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(
        base64url(&Sha256::digest(verifier.as_bytes())),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    assert_eq!(base64url(b""), "");
    assert_eq!(base64url(b"f"), "Zg");
    assert_eq!(base64url(b"fo"), "Zm8");
    assert_eq!(base64url(b"foo"), "Zm9v");
    assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    assert_eq!(encode("a b/c·"), "a%20b%2Fc%C2%B7");
    assert_eq!(decode("a+b%2Fc%C2%B7%zz%"), "a b/c·%zz%");
    assert_eq!(
        parse_form("code=x%3Dy&state=&flag"),
        [
            ("code".into(), "x=y".into()),
            ("state".into(), String::new()),
            ("flag".into(), String::new())
        ]
    );
    let name = new_bucket_name().unwrap();
    assert!(name.starts_with("pile-") && name.len() == 13, "{name}");
}

#[test]
fn the_redirect_is_piles_own_and_fixed() {
    assert_eq!(REDIRECT, format!("http://127.0.0.1:{PORT}{CALLBACK}"));
    assert_eq!(REDIRECT, "http://127.0.0.1:47321/pile/oauth/callback");
    assert_ne!(PORT, 8976, "not Wrangler's");
    assert_eq!(Cloudflare::new("pile-client").port, PORT);
    assert_eq!(port_setting(None), PORT);
    assert_eq!(port_setting(Some(" 47400 ".into())), 47400);
    for never in ["0", "", "junk", "70000"] {
        assert_eq!(port_setting(Some(never.into())), PORT, "{never:?}");
    }
}

#[test]
fn a_busy_port_fails_naming_it_and_no_other_is_tried() {
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let (mut cloudflare, _server) = stand_in(Fake::default());
    cloudflare.port = port;
    let Err(failure) = SignIn::start(&cloudflare) else {
        panic!("signed in on another port");
    };
    assert_eq!(failure, Failure::PortBusy(port));
    assert!(failure.to_string().contains(&port.to_string()), "{failure}");
}

/// One raw request to the loopback listener: its status line.
fn send(host: &str, request_line: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    write!(stream, "{request_line} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer.lines().next().unwrap_or("").to_owned()
}

#[test]
fn only_a_get_on_piles_path_is_taken_and_then_nothing_listens() {
    let (cloudflare, _server) = stand_in(Fake::default());
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    let redirect = sign_in.redirect().to_owned();
    assert!(redirect.ends_with(CALLBACK), "{redirect}");
    let host = redirect
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let state = parse_form(url.split_once('?').unwrap().1)
        .into_iter()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1;
    let state = encode(&state);
    let asking = std::thread::spawn(move || {
        let wrong = [
            send(&host, &format!("GET /oauth/callback?code=c&state={state}")),
            send(&host, &format!("POST {CALLBACK}?code=c&state={state}")),
            send(&host, &format!("GET {CALLBACK}/x?code=c&state={state}")),
        ];
        let right = send(&host, &format!("GET {CALLBACK}?code=c&state={state}"));
        (wrong, right, host)
    });
    sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap();
    let (wrong, right, host) = asking.join().unwrap();
    for status in &wrong {
        assert!(status.contains(" 404 "), "{status}");
    }
    assert!(right.contains(" 200 "), "{right}");
    assert!(
        std::net::TcpStream::connect(host).is_err(),
        "closed once it's back"
    );
}

// ---- Adding and removing devices --------------------------------------------------------------

/// Adding `device` as Settings does: what it will make, then making it.
fn add(session: &Session, from: &Connection, device: &str, date: &str) -> Result<Invited, Failure> {
    let adding = prepare_invite(from, device, date)?;
    session.invite(from, &adding)
}

/// Cloudflare asked again, to add or remove a device.
fn consented(cloudflare: &Cloudflare) -> (Session, String) {
    let (sign_in, url) = SignIn::consent(cloudflare).unwrap();
    browser(&url, |state| {
        format!("code=the-code&state={}", encode(state))
    });
    let session = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap();
    (session, url)
}

/// The Mac's connection, as signing in made it, syncing through the folder `bucket`.
fn the_macs(fake: Fake, bucket: &std::path::Path) -> (Connection, Cloudflare, Server) {
    let (cloudflare, server) = stand_in(fake);
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| {
        format!("code=the-code&state={}", encode(state))
    });
    let session = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap();
    let mut mac = session
        .make(ACCOUNT, &Bucket::New, "Sahil's MacBook Pro", "2026-10-25")
        .unwrap()
        .connection;
    session.revoke();
    mac.endpoint = format!("file://{}", bucket.display());
    (mac, cloudflare, server)
}

/// A Mac's connection pile minted, made by hand, through the folder `bucket`.
fn minted_mac(bucket: &std::path::Path) -> Connection {
    Connection {
        endpoint: format!("file://{}", bucket.display()),
        bucket: "pile-abcd1234".into(),
        key_id: "mac-token".into(),
        secret: "mac-secret".into(),
        key: "07".repeat(32),
        minted: Some(Minted {
            account: ACCOUNT.into(),
            name: "pile · Mac · 2026-10-25".into(),
        }),
        ..Connection::default()
    }
}

/// Every string in a link's connection.
fn strings_in(link: &str) -> Vec<String> {
    let hex = link.strip_prefix("pile-sync:").unwrap();
    let json: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(s) => out.push(s.clone()),
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&serde_json::from_slice(&json).unwrap(), &mut out);
    out
}

#[test]
fn adding_a_device_mints_it_a_token_of_its_own_which_its_link_carries() {
    let bucket = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let tokens = fake.tokens.clone();
    let (mut mac, cloudflare, server) = the_macs(fake, bucket.path());
    let minted = mac.minted.clone().unwrap();
    assert_eq!(minted.account, ACCOUNT);
    assert!(
        minted
            .name
            .starts_with("pile · Sahil's MacBook Pro · 2026-10-25 · "),
        "{}",
        minted.name
    );
    // A device the Mac added before: it never goes in another's link.
    mac.invites.push(Invite {
        token: "earlier".into(),
        name: "pile · Old iPad · 2026-10-20".into(),
        device: "Old iPad".into(),
    });

    let (session, url) = consented(&cloudflare);
    let asked = parse_form(url.split_once('?').unwrap().1);
    let scope = &asked.iter().find(|(k, _)| k == "scope").unwrap().1;
    assert_eq!(
        scope, "account-api-tokens.write workers-r2.write",
        "the token scope, and R2 to lock the devices' notes"
    );
    let phone = add(&session, &mac, "Sahil's iPhone", "2026-10-26").unwrap();
    let ipad = add(&session, &mac, "iPad", "2026-10-26").unwrap();
    session.revoke();

    // A token each, by name, all live.
    assert_eq!(
        tokens.names(),
        [
            minted.name.as_str(),
            phone.invite.name.as_str(),
            ipad.invite.name.as_str()
        ]
    );
    assert!(
        phone
            .invite
            .name
            .starts_with("pile · Sahil's iPhone · 2026-10-26 · ")
    );
    assert!(ipad.invite.name.starts_with("pile · iPad · 2026-10-26 · "));
    let ids = [
        &mac.key_id,
        &phone.connection.key_id,
        &ipad.connection.key_id,
    ];
    assert_eq!(ids, ["token-id", "token-id-2", "token-id-3"]);
    let secrets = [
        &mac.secret,
        &phone.connection.secret,
        &ipad.connection.secret,
    ];
    assert!(secrets[0] != secrets[1] && secrets[1] != secrets[2] && secrets[0] != secrets[2]);
    assert_eq!(
        phone.connection.secret,
        hex(&Sha256::digest(b"token-value-2"))
    );
    assert_eq!(
        phone.invite,
        Invite {
            token: "token-id-2".into(),
            name: phone.invite.name.clone(),
            device: "Sahil's iPhone".into(),
        }
    );

    // Its link: the same bucket and encryption key, its own token, nothing of the Mac's.
    let link = phone.connection.link();
    let joined = Connection::from_link(&link).unwrap();
    assert_eq!(joined, phone.connection);
    assert_eq!(
        (
            &joined.endpoint,
            &joined.bucket,
            &joined.key,
            &joined.region
        ),
        (&mac.endpoint, &mac.bucket, &mac.key, &mac.region)
    );
    assert_eq!(
        joined.minted.as_ref().map(|m| m.name.as_str()),
        Some(phone.invite.name.as_str())
    );
    let carried = strings_in(&link);
    for own in [&mac.key_id, &mac.secret, &"earlier".to_owned()] {
        assert!(
            !carried.contains(own),
            "the link carries {own}: {carried:?}"
        );
    }
    assert!(joined.invites.is_empty());

    // Each token is for that bucket's objects and nothing else.
    for made in server.requests().iter().filter(|r| {
        r.method == "POST" && r.path() == format!("/client/v4/accounts/{ACCOUNT}/tokens")
    }) {
        let body: Value = serde_json::from_slice(&made.body).unwrap();
        let policies = body["policies"].as_array().unwrap();
        assert_eq!(policies.len(), 1);
        assert_eq!(
            policies[0]["permission_groups"],
            json!([{ "id": "group-item-write" }])
        );
        let resources = policies[0]["resources"].as_object().unwrap();
        assert_eq!(
            resources.keys().collect::<Vec<_>>(),
            [&format!(
                "com.cloudflare.edge.r2.bucket.{ACCOUNT}_default_{}",
                mac.bucket
            )]
        );
    }
}

#[test]
fn removing_a_device_deletes_its_token_alone() {
    let bucket = tempfile::tempdir().unwrap();
    std::fs::write(bucket.path().join("kept"), b"x").unwrap();
    let fake = Fake::default();
    let tokens = fake.tokens.clone();
    let (mac, cloudflare, server) = the_macs(fake, bucket.path());
    let (session, _) = consented(&cloudflare);
    let phone = add(&session, &mac, "iPhone", "2026-10-26").unwrap();
    let ipad = add(&session, &mac, "iPad", "2026-10-26").unwrap();
    session.revoke();

    let (session, _) = consented(&cloudflare);
    session.remove(ACCOUNT, &phone.invite.token).unwrap();
    session.revoke();
    assert_eq!(
        tokens.ids(),
        [mac.key_id.clone(), ipad.invite.token.clone()]
    );
    let deletes: Vec<String> = requests_of(&server)
        .into_iter()
        .filter(|a| a.starts_with("DELETE"))
        .collect();
    assert_eq!(
        deletes,
        [format!(
            "DELETE /client/v4/accounts/{ACCOUNT}/tokens/{}",
            phone.invite.token
        )],
        "that token, and nothing in the bucket or the account besides"
    );
    assert!(bucket.path().join("kept").exists());

    // Gone already (removed before, or in the dashboard): removed.
    let (session, _) = consented(&cloudflare);
    session.remove(ACCOUNT, &phone.invite.token).unwrap();
    session.revoke();
    assert_eq!(
        tokens.ids(),
        [mac.key_id.clone(), ipad.invite.token.clone()]
    );
}

#[test]
fn a_token_cloudflare_wont_delete_says_so_and_stays_listed() {
    let fake = Fake {
        no_delete: true,
        ..Fake::default()
    };
    let tokens = fake.tokens.clone();
    tokens.make("pile · iPhone · 2026-10-26");
    let (cloudflare, _server) = stand_in(fake);
    let (session, _) = consented(&cloudflare);
    let failure = session.remove(ACCOUNT, "token-id").unwrap_err();
    assert!(
        matches!(&failure, Failure::Api(said) if said.starts_with("HTTP 403")),
        "{failure:?}"
    );
    assert_eq!(tokens.ids(), ["token-id"]);
}

#[test]
fn consent_refused_expired_or_cut_off_leaves_no_token_behind() {
    let bucket = tempfile::tempdir().unwrap();
    let mac = minted_mac(bucket.path());
    let no_token_asked = |server: &Server| {
        !server
            .requests()
            .iter()
            .any(|r| r.method == "POST" && r.path().ends_with("/tokens"))
    };

    // No on Cloudflare's page.
    let (cloudflare, server) = stand_in(Fake::default());
    let (sign_in, url) = SignIn::consent(&cloudflare).unwrap();
    browser(&url, |state| {
        format!("error=access_denied&state={}", encode(state))
    });
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(failure, Failure::Denied("access_denied".into()));
    assert!(no_token_asked(&server));

    // A code that expired before it was traded.
    let (cloudflare, server) = stand_in(Fake {
        bad_code: true,
        ..Fake::default()
    });
    let (sign_in, url) = SignIn::consent(&cloudflare).unwrap();
    browser(&url, |state| format!("code=old&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(failure, Failure::Denied("The code expired".into()));
    assert!(no_token_asked(&server));

    // Cloudflare unreachable as the code is traded.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let (mut cloudflare, server) = stand_in(Fake::default());
    cloudflare.token = format!("{dead}/oauth2/token");
    let (sign_in, url) = SignIn::consent(&cloudflare).unwrap();
    browser(&url, |state| format!("code=c&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert!(matches!(failure, Failure::Network(_)), "{failure:?}");
    assert!(no_token_asked(&server));

    // Allowed without the token scope: let go at once.
    let (cloudflare, server) = stand_in(Fake {
        granted: Some("account-settings.read"),
        ..Fake::default()
    });
    let (sign_in, url) = SignIn::consent(&cloudflare).unwrap();
    browser(&url, |state| format!("code=c&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(
        failure,
        Failure::MissingScopes(vec![
            "account-api-tokens.write".into(),
            "workers-r2.write".into()
        ])
    );
    assert!(no_token_asked(&server));
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.path() == "/oauth2/revoke")
    );

    // The new token's answer lost on the way: found by its name and removed.
    let fake = Fake {
        lose_token_answer: true,
        ..Fake::default()
    };
    let tokens = fake.tokens.clone();
    tokens.make("pile · iPhone · 2026-10-20");
    let (cloudflare, server) = stand_in(fake);
    let (session, _) = consented(&cloudflare);
    let failure = add(&session, &mac, "iPhone", "2026-10-26").unwrap_err();
    assert!(matches!(failure, Failure::Network(_)), "{failure:?}");
    assert_eq!(
        tokens.names(),
        ["pile · iPhone · 2026-10-20"],
        "the one made is gone, the one there before stays"
    );
    assert!(
        requests_of(&server)
            .iter()
            .any(|a| a == &format!("DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id-2"))
    );

    // ... and one made earlier the same day for a device of the same name stays too.
    let fake = Fake {
        lose_token_answer: true,
        ..Fake::default()
    };
    let tokens = fake.tokens.clone();
    tokens.make("pile · iPhone · 2026-10-26");
    let (cloudflare, _server) = stand_in(fake);
    let (session, _) = consented(&cloudflare);
    add(&session, &mac, "iPhone", "2026-10-26").unwrap_err();
    assert_eq!(tokens.ids(), ["token-id"]);

    // Lost, and the tokens can't be listed: pile can't tell, so it names the key to look for.
    let fake = Fake {
        lose_token_answer: true,
        no_token_list: true,
        ..Fake::default()
    };
    let (cloudflare, _server) = stand_in(fake);
    let (session, _) = consented(&cloudflare);
    let failure = add(&session, &mac, "iPhone", "2026-10-26").unwrap_err();
    let Failure::LeftBehind { name, .. } = &failure else {
        panic!("{failure:?}");
    };
    assert!(name.starts_with("pile · iPhone · 2026-10-26 · "), "{name}");
    let said = failure.to_string();
    assert!(
        said.contains(&format!("\"{name}\"")) && said.contains("Account API Tokens"),
        "{said}"
    );
}

#[test]
fn a_bucket_entered_by_hand_has_no_token_to_make_so_its_link_is_shared() {
    let (cloudflare, server) = stand_in(Fake::default());
    let (session, _) = consented(&cloudflare);
    let by_hand = Connection::r2(ACCOUNT, "my-pile", "dashboard-key", "dashboard-secret").unwrap();
    let failure = add(&session, &by_hand, "iPhone", "2026-10-26").unwrap_err();
    assert_eq!(failure, Failure::NotMinted);
    assert!(failure.to_string().contains("entered by hand"), "{failure}");
    assert!(
        !server
            .requests()
            .iter()
            .any(|r| r.path().starts_with("/client/v4/")),
        "nothing asked of the account"
    );
}

#[test]
fn an_add_that_didnt_finish_is_cleaned_up_by_its_own_id_alone() {
    let bucket = tempfile::tempdir().unwrap();
    let mut mac = minted_mac(bucket.path());
    let fake = Fake::default();
    let tokens = fake.tokens.clone();
    let (cloudflare, _server) = stand_in(fake);
    let (session, _) = consented(&cloudflare);
    // Two Macs on the bucket each adding an iPad the same day: their keys' names differ by
    // the id each add kept before its key was made.
    let ours = prepare_invite(&mac, "iPad", "2026-10-26").unwrap();
    let theirs = prepare_invite(&mac, "iPad", "2026-10-26").unwrap();
    for adding in [&ours, &theirs] {
        assert!(
            adding.name.starts_with("pile · iPad · 2026-10-26 · "),
            "{}",
            adding.name
        );
    }
    assert_ne!(ours.name, theirs.name);
    // Ours is made and pile quits before it's remembered; theirs is made and not joined
    // yet, which nothing here knows of.
    session.invite(&mac, &ours).unwrap();
    session.invite(&mac, &theirs).unwrap();
    assert_eq!(tokens.ids(), ["token-id", "token-id-2"]);
    // And one this Mac added later with the same name, should one ever come to have it.
    tokens.make(&ours.name);
    mac.invites.push(Invite {
        token: "token-id-3".into(),
        name: ours.name.clone(),
        device: "iPad".into(),
    });
    assert_eq!(session.clean_up(&mac, &ours, &[]).unwrap(), 1);
    assert_eq!(
        tokens.ids(),
        ["token-id-2", "token-id-3"],
        "only ours went: the other Mac's iPad keeps its key"
    );
    assert_eq!(
        session.clean_up(&mac, &ours, &[]).unwrap(),
        0,
        "nothing left"
    );
    // A key a device on the bucket holds is spared too.
    tokens.make(&ours.name);
    assert_eq!(
        session
            .clean_up(&mac, &ours, &["token-id-4".into()])
            .unwrap(),
        0
    );
    session.revoke();

    // The keys can't be listed: pile says which name to look for, and removes nothing.
    let fake = Fake {
        no_token_list: true,
        ..Fake::default()
    };
    let tokens = fake.tokens.clone();
    tokens.make(&ours.name);
    let (cloudflare, _server) = stand_in(fake);
    let (session, _) = consented(&cloudflare);
    let failure = session.clean_up(&mac, &ours, &[]).unwrap_err();
    assert!(
        matches!(&failure, Failure::LeftBehind { name, .. } if *name == ours.name),
        "{failure:?}"
    );
    assert_eq!(tokens.ids(), ["token-id"]);
}

#[test]
fn a_device_name_too_long_for_its_keys_name_is_refused_before_cloudflare_is_asked() {
    let bucket = tempfile::tempdir().unwrap();
    let mac = minted_mac(bucket.path());
    let room = device_name_room("2026-10-26");
    let fits = "é".repeat(room);
    let adding = prepare_invite(&mac, &fits, "2026-10-26").unwrap();
    assert_eq!(adding.name.chars().count(), TOKEN_NAME_MAX);
    let failure = prepare_invite(&mac, &format!("{fits}x"), "2026-10-26").unwrap_err();
    assert_eq!(failure, Failure::NameTooLong(room));
    assert!(
        failure
            .to_string()
            .contains(&format!("leaves {room} for the device's name")),
        "{failure}"
    );
    // Signing in shortens the computer's name to fit instead.
    let (session, server, _) = signed_in(Fake::default());
    let made = session
        .make(ACCOUNT, &Bucket::New, &"M".repeat(300), "2026-10-26")
        .unwrap();
    let name = &made.connection.minted.unwrap().name;
    assert_eq!(name.chars().count(), TOKEN_NAME_MAX, "{name}");
    let posted = server
        .requests()
        .into_iter()
        .find(|r| r.method == "POST" && r.path().ends_with("/tokens"))
        .unwrap();
    let posted: Value = serde_json::from_slice(&posted.body).unwrap();
    assert_eq!(posted["name"], name.as_str());
}

#[test]
fn the_devices_notes_are_locked_with_the_history_and_an_older_lock_gets_their_rule() {
    let pile_rule = |id: &str, prefix: &str| json!({ "id": id, "enabled": true, "prefix": prefix, "condition": { "type": "Indefinite" } });
    let theirs = json!({ "id": "keep-logs", "enabled": true, "prefix": "logs/",
        "condition": { "type": "Age", "maxAgeSeconds": 86400 } });
    // A bucket locked before `j/` was: history locked, the notes not.
    let fake = Fake {
        rules: Some(json!([
            theirs,
            pile_rule("pile-chunks", "c/"),
            pile_rule("pile-objects", "o/")
        ])),
        ..Fake::default()
    };
    let (cloudflare, server) = stand_in(fake);
    let bucket = tempfile::tempdir().unwrap();
    let mac = minted_mac(bucket.path());
    let (session, url) = consented(&cloudflare);
    assert!(url.contains("workers-r2.write"), "{url}");
    session.lock_history(&mac).unwrap();
    let puts: Vec<Value> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "PUT" && r.path().ends_with("/lock"))
        .map(|r| serde_json::from_slice::<Value>(&r.body).unwrap()["rules"].clone())
        .collect();
    assert_eq!(puts.len(), 1);
    let rules = puts[0].as_array().unwrap();
    assert!(rules.contains(&theirs), "their rule stays: {rules:?}");
    for (id, prefix) in [
        ("pile-chunks", "c/"),
        ("pile-objects", "o/"),
        ("pile-joins", "j/"),
    ] {
        assert!(rules.contains(&pile_rule(id, prefix)), "{id}: {rules:?}");
    }
    // Locked already: nothing set.
    session.lock_history(&mac).unwrap();
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.method == "PUT" && r.path().ends_with("/lock"))
            .count(),
        1
    );

    // Signing in locks the notes with the history from the start.
    let (session, server, _) = signed_in(Fake::default());
    session
        .make(ACCOUNT, &Bucket::New, "Mac", "2026-10-26")
        .unwrap()
        .locked
        .unwrap();
    let set = server
        .requests()
        .into_iter()
        .find(|r| r.method == "PUT" && r.path().ends_with("/lock"))
        .unwrap();
    let set: Value = serde_json::from_slice(&set.body).unwrap();
    assert!(
        set["rules"]
            .as_array()
            .unwrap()
            .contains(&pile_rule("pile-joins", "j/")),
        "{set}"
    );
}

/// A bucket (a folder) holding the pile a Mac synced under `master`; the Mac is gone.
fn a_lost_pile(master: &[u8; 32]) -> tempfile::TempDir {
    let bucket = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let pile = pile_core::PileDir::new(
        home.path().canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    let now: jiff::Zoned = "2026-10-18T09:00:00[Asia/Kolkata]".parse().unwrap();
    let (mut doc, _) = pile_core::Doc::open(pile.root().join("river.md"), &pile, &now).unwrap();
    doc.update("the river was low\n", pile_core::Src::Key, &now, &now)
        .unwrap();
    doc.close(&now).unwrap();
    let store = crate::FolderStore::new(bucket.path());
    let report = crate::Sync::new(&pile, &store, &Keys::new(master), "Mac")
        .run(&now)
        .unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    bucket
}

/// The stand-in, its buckets' objects in the folder `bucket`, signed in.
fn signed_in_over(fake: Fake, bucket: &std::path::Path) -> (Session, Server) {
    let (mut cloudflare, server) = stand_in(fake);
    cloudflare.s3_endpoint = Some(format!("file://{}", bucket.display()));
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| {
        format!("code=the-code&state={}", encode(state))
    });
    let session = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap();
    (session, server)
}

#[test]
fn recovering_takes_a_bucket_holding_a_pile_with_its_words() {
    let master = [9u8; 32];
    let bucket = a_lost_pile(&master);
    let before = crate::FolderStore::new(bucket.path()).list("").unwrap();
    let fake = Fake::default();
    let tokens = fake.tokens.clone();
    let (session, server) = signed_in_over(fake, bucket.path());
    let words = crate::phrase::words(&master).join(" ");
    let adding = prepare_recovery("New Mac", "2026-10-27").unwrap();
    let made = session
        .recover(
            ACCOUNT,
            "pile-old",
            &crate::phrase::key(&words).unwrap(),
            &adding,
            "2026-10-27",
        )
        .unwrap();
    assert_eq!(
        made.connection.minted.as_ref().unwrap().name,
        adding.name,
        "the token named as noted before it was made"
    );
    made.locked.unwrap();
    let c = &made.connection;
    assert_eq!(c.master().unwrap(), master, "the words' key");
    assert_eq!((c.bucket.as_str(), c.key_id.as_str()), ("pile-old", "token-id"));
    assert_eq!(c.minted.as_ref().unwrap().account, ACCOUNT);
    assert_eq!(
        c.kit,
        Some(Kit {
            saved: "2026-10-27".into(),
            device: "New Mac".into()
        }),
        "the words were just typed: the kit needn't be asked for"
    );
    assert_eq!(tokens.ids(), ["token-id"], "one token, this device's");
    let asked = requests_of(&server);
    assert!(
        !asked
            .iter()
            .any(|a| a.contains("/r2/buckets") && !a.ends_with("/lock")),
        "no bucket made or removed: {asked:#?}"
    );
    let set = server
        .requests()
        .into_iter()
        .find(|r| r.method == "PUT" && r.path().ends_with("/lock"))
        .unwrap();
    let set: Value = serde_json::from_slice(&set.body).unwrap();
    assert_eq!(set["rules"], json!(with_pile_locks(&[])), "pile's locks");
    assert_eq!(
        crate::FolderStore::new(bucket.path()).list("").unwrap(),
        before,
        "nothing in the bucket changed"
    );
}

#[test]
fn wrong_words_or_no_pile_are_refused_and_the_new_token_removed() {
    let master = [9u8; 32];
    let pile = a_lost_pile(&master);
    let empty = tempfile::tempdir().unwrap();
    for (bucket, words, failure) in [
        (pile.path(), [8u8; 32], Failure::WrongWords("pile-old".into())),
        (empty.path(), master, Failure::NoPile("pile-old".into())),
    ] {
        let before = crate::FolderStore::new(bucket).list("").unwrap();
        let fake = Fake::default();
        let tokens = fake.tokens.clone();
        let (session, server) = signed_in_over(fake, bucket);
        let adding = prepare_recovery("New Mac", "2026-10-27").unwrap();
        let refused = session
            .recover(ACCOUNT, "pile-old", &words, &adding, "2026-10-27")
            .unwrap_err();
        assert_eq!(refused, failure);
        assert!(tokens.ids().is_empty(), "the token made is removed again");
        let asked = requests_of(&server);
        assert!(
            asked
                .iter()
                .any(|a| a == &format!("DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id")),
            "{asked:#?}"
        );
        assert!(
            !asked
                .iter()
                .any(|a| a.contains("/r2/buckets") && a.starts_with("DELETE")),
            "the bucket is never removed: {asked:#?}"
        );
        assert!(!asked.iter().any(|a| a.ends_with("/lock")), "{asked:#?}");
        assert_eq!(crate::FolderStore::new(bucket).list("").unwrap(), before);
    }

    // Signing in without the words still refuses the pile's bucket, and says how to recover.
    let (session, _server) = signed_in_over(Fake::default(), pile.path());
    assert_eq!(
        session
            .make(
                ACCOUNT,
                &Bucket::Existing("pile-old".into()),
                "New Mac",
                "2026-10-27"
            )
            .unwrap_err(),
        Failure::BucketInUse("pile-old".into())
    );
}

/// Wrong words, and Cloudflare won't delete the token made to look: it's named, not left
/// silently.
#[test]
fn a_token_a_failed_recovery_couldnt_remove_is_named() {
    let pile = a_lost_pile(&[9; 32]);
    let fake = Fake {
        no_delete: true,
        ..Fake::default()
    };
    let tokens = fake.tokens.clone();
    let (session, _server) = signed_in_over(fake, pile.path());
    let adding = prepare_recovery("New Mac", "2026-10-27").unwrap();
    let refused = session
        .recover(ACCOUNT, "pile-old", &[8; 32], &adding, "2026-10-27")
        .unwrap_err();
    match refused {
        Failure::LeftBehind { name, why } => {
            assert_eq!(name, adding.name);
            assert!(why.starts_with("These words don't open"), "{why}");
            assert!(!why.contains("Nothing was changed"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(tokens.names(), [adding.name], "still there, and named");
}

// ---- Moving a bucket pile onto pile's server -------------------------------------------------

/// A bundle as pile.app would carry one (a made-up Worker), and pile's server standing in for
/// it, answering that it runs that bundle.
fn worker_standing_in() -> (crate::server_bundle::ServerBundle, pile_server_native::Running, tempfile::TempDir) {
    let js = "export default {} // onto\n";
    let file = format!("shim.js\tapplication/javascript+module\t{}\n{js}", js.len());
    let bundle = crate::server_bundle::ServerBundle::parse(file.as_bytes()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let options = pile_server_native::Options { bundle: Some(bundle.sha256.clone()), ..Default::default() };
    let running = pile_server_native::Running::folder(dir.path(), options).unwrap();
    (bundle, running, dir)
}

#[test]
fn putting_the_server_onto_a_bucket_that_s_there_binds_it_as_it_is_and_makes_or_locks_nothing() {
    let (bundle, worker, _dir) = worker_standing_in();
    let fake = Fake { worker: Some(worker.url().to_owned()), ..Fake::default() };
    let scripts = fake.scripts.clone();
    let (session, server, _) = signed_in(fake);
    let installed = session.install_server_onto(ACCOUNT, "pile-j0urnal1", &bundle).unwrap();
    assert_eq!(installed.bucket, "pile-j0urnal1");
    assert!(installed.name.starts_with("pile-") && installed.name != "pile-j0urnal1", "{}", installed.name);
    assert_eq!(installed.locked, None, "the bucket's lock isn't touched");
    assert_eq!(installed.url, worker.url());
    let asked = requests_of(&server);
    assert!(!asked.iter().any(|a| a.contains("/r2/")), "no bucket made, read or locked: {asked:?}");
    for wanted in [
        format!("GET /client/v4/accounts/{ACCOUNT}/workers/subdomain"),
        format!("PUT /client/v4/accounts/{ACCOUNT}/workers/scripts/{}", installed.name),
        format!("POST /client/v4/accounts/{ACCOUNT}/workers/scripts/{}/subdomain", installed.name),
    ] {
        assert!(asked.contains(&wanted), "{wanted}: {asked:?}");
    }
    let upload = scripts.upload(&installed.name).unwrap();
    assert_eq!(bound_in(&upload).as_deref(), Some("pile-j0urnal1"), "bound to the bucket as it is");
    assert!(upload.contains(r#""name":"PILE_SETUP""#) && upload.contains(r#""type":"secret_text""#));

    // Updating it later keeps it bound to that bucket, not one of its own name.
    session.update_server(&installed.name, worker.url(), &bundle).unwrap();
    let asked = requests_of(&server);
    assert!(asked.contains(&format!("GET /client/v4/accounts/{ACCOUNT}/workers/scripts/{}/settings", installed.name)));
    let update = scripts.upload(&installed.name).unwrap();
    assert_eq!(bound_in(&update).as_deref(), Some("pile-j0urnal1"));
    assert!(!update.contains("PILE_SETUP"), "the spent setup code isn't sent again");

    // A new setup code, for recovering through the server: the same bucket, a new PILE_SETUP.
    let fresh = session.fresh_setup(&installed.name, worker.url(), &bundle).unwrap();
    assert!(fresh.setup() && fresh.server == worker.url());
    let again = scripts.upload(&installed.name).unwrap();
    assert_eq!(bound_in(&again).as_deref(), Some("pile-j0urnal1"));
    assert!(again.contains(&pile_protocol::hex(&fresh.id)), "its verifier, by its id");
}

#[test]
fn a_server_put_onto_a_bucket_that_fails_is_taken_back_and_the_bucket_never_is() {
    let (bundle, worker, _dir) = worker_standing_in();
    let (session, server, _) = signed_in(Fake { worker: Some(worker.url().to_owned()), upload_fails: true, ..Fake::default() });
    let failure = session.install_server_onto(ACCOUNT, "pile-j0urnal1", &bundle).unwrap_err();
    assert!(failure.to_string().contains("Uploaded script has errors"), "{failure}");
    let asked = requests_of(&server);
    assert!(asked.iter().any(|a| a.starts_with("DELETE") && a.contains("/workers/scripts/pile-")), "the Worker taken back: {asked:?}");
    assert!(!asked.iter().any(|a| a.contains("/r2/")), "the bucket never touched: {asked:?}");
}

#[test]
fn finishing_a_move_deletes_only_the_keys_pile_made_for_the_bucket_this_device_s_last() {
    use crate::moving::{self, Finishing, OldToken};
    let bucket = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let tokens = fake.tokens.clone();
    let (someone_else, _) = tokens.make("Someone's own token, for their website");
    let (mac, _) = tokens.make("pile · Mac · 2026-10-25 · ab12");
    let (phone, _) = tokens.make("pile · iPhone · 2026-10-26 · cd34");
    let (_ipad, _) = tokens.make("pile · iPad · 2026-10-27 · ef56");
    let (session, server) = signed_in_over(fake, bucket.path());
    let on_bucket = Connection {
        key_id: mac.clone(),
        minted: Some(Minted { account: ACCOUNT.into(), name: "pile · Mac · 2026-10-25 · ab12".into() }),
        invites: vec![Invite { token: phone.clone(), name: "pile · iPhone · 2026-10-26 · cd34".into(), device: "iPhone".into() }],
        unfinished: vec![Unfinished { name: "pile · iPad · 2026-10-27 · ef56".into(), device: "iPad".into() }],
        ..minted_mac(bucket.path())
    };
    let moved = moving::onto(on_bucket.clone(), crate::connection::Server::new("http://127.0.0.1:1", &pile_protocol::device::DeviceKey::generate().unwrap()));
    let finishing = Finishing {
        account: Some(ACCOUNT.into()),
        tokens: vec![
            OldToken { id: phone.clone(), name: "pile · iPhone · 2026-10-26 · cd34".into(), device: "iPhone".into(), own: false },
            OldToken { id: mac.clone(), name: "pile · Mac · 2026-10-25 · ab12".into(), device: "Mac".into(), own: true },
        ],
        unfinished: on_bucket.unfinished.clone(),
        waiting: Vec::new(),
    };
    let mut said = Vec::new();
    let finished = moving::finish(Some(&session), &moved, &finishing, &mut |s| said.push(s.to_owned())).unwrap();
    assert_eq!(tokens.ids(), [someone_else], "only pile's keys for the bucket went");
    assert_eq!(finished.deleted.len(), 2);
    assert_eq!(finished.cleaned, 1, "the key an unfinished add left");
    assert_eq!(moving::stage(&finished.connection), moving::Stage::Server);
    assert!(finished.connection.moving.is_none() && finished.connection.server == moved.server);
    let deletes: Vec<String> = requests_of(&server).into_iter().filter(|a| a.starts_with("DELETE")).collect();
    assert!(deletes.last().is_some_and(|d| d.ends_with(&format!("/tokens/{mac}"))), "this device's own key last: {deletes:?}");
    assert!(said.iter().any(|s| s.contains("Checking Cloudflare lists none of them")), "{said:?}");

    // Waiting for a device, or a Cloudflare that won't delete: nothing changes on this device.
    let waiting = Finishing { waiting: vec!["iPhone".into()], ..finishing.clone() };
    assert!(moving::finish(Some(&session), &moved, &waiting, &mut |_| {}).is_err());
    let (stubborn, _) = signed_in_over(Fake { no_delete: true, ..Fake::default() }, bucket.path());
    assert!(moving::finish(Some(&stubborn), &moved, &finishing, &mut |_| {}).is_err());
}

// ---- What each consent lets pile do, as Cloudflare checks it ---------------------------------

/// Signed in through `ask` (one of `SignIn`'s consents), Cloudflare granting what was asked,
/// and refusing every call those scopes don't cover (`Fake::enforce`).
fn consented_to(
    fake: Fake,
    granted: &'static str,
    asked: &[&str],
    ask: fn(&Cloudflare) -> Result<(SignIn, String), Failure>,
) -> (Session, Server) {
    assert_eq!(granted, asked.join(" "), "granted as asked");
    let (cloudflare, server) = stand_in(Fake { granted: Some(granted), enforce: true, ..fake });
    let (sign_in, url) = ask(&cloudflare).unwrap();
    browser(&url, |state| format!("code=the-code&state={}", encode(state)));
    let session = sign_in.finish(&AtomicBool::new(false), Duration::from_secs(10)).unwrap();
    (session, server)
}

#[test]
fn each_consent_covers_every_call_its_flow_makes_as_cloudflare_checks_permissions() {
    let (bundle, worker, _dir) = worker_standing_in();
    let at = || Fake { worker: Some(worker.url().to_owned()), ..Fake::default() };

    // Setting up a new pile: the bucket, its lock, a new Worker.
    let (session, _) = consented_to(at(), "account-settings.read workers-r2.write workers-scripts.admin", &SERVER_SCOPES, SignIn::server);
    let installed = session.install_server(ACCOUNT, &bundle).unwrap();
    assert_eq!(installed.locked, Some(Ok(())), "the lock too");

    // Onto a bucket that's there: a new Worker, and taking it back.
    let fake = at();
    let scripts = fake.scripts.clone();
    let (session, _) = consented_to(fake, "account-settings.read workers-scripts.admin", &ONTO_SCOPES, SignIn::onto);
    let installed = session.install_server_onto(ACCOUNT, "pile-j0urnal1", &bundle).unwrap();
    session.take_back_server(&installed.undo);
    assert!(scripts.names().is_empty(), "taken back");

    // Updating, and a new setup code: over a Worker that's there, Editor is enough.
    let fake = at();
    let scripts = fake.scripts.clone();
    scripts.0.lock().unwrap().push(("pile-abcd1234".into(), r#"{"bindings":[{"name":"BUCKET","type":"r2_bucket","bucket_name":"pile-j0urnal1"}]}"#.into()));
    let (session, _) = consented_to(fake, "account-settings.read workers-scripts.edit", &UPDATE_SCOPES, SignIn::update);
    session.update_server("pile-abcd1234", worker.url(), &bundle).unwrap();
    session.fresh_setup("pile-abcd1234", worker.url(), &bundle).unwrap();

    // Finishing a move: the bucket's old keys.
    let bucket = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let tokens = fake.tokens.clone();
    let (mac, _) = tokens.make("pile · Mac · 2026-10-25 · ab12");
    let (session, _) = consented_to(fake, "account-api-tokens.write", &TOKEN_SCOPES, SignIn::tokens);
    let on_bucket = Connection { key_id: mac.clone(), ..minted_mac(bucket.path()) };
    let moved = crate::moving::onto(on_bucket, crate::connection::Server::new("http://127.0.0.1:1", &pile_protocol::device::DeviceKey::generate().unwrap()));
    let finishing = crate::moving::Finishing {
        account: Some(ACCOUNT.into()),
        tokens: vec![crate::moving::OldToken { id: mac, name: "pile · Mac · 2026-10-25 · ab12".into(), device: "Mac".into(), own: true }],
        unfinished: Vec::new(),
        waiting: Vec::new(),
    };
    crate::moving::finish(Some(&session), &moved, &finishing, &mut |_| {}).unwrap();
    assert!(tokens.ids().is_empty());
}

/// What Sahil's consent run met (2026-10-31): Workers Editor can't create a Worker, nor take
/// one back. The refusal names the call it came from.
#[test]
fn workers_editor_alone_is_refused_creating_the_server_and_the_refusal_names_the_call() {
    let (bundle, worker, _dir) = worker_standing_in();
    let fake = Fake { worker: Some(worker.url().to_owned()), ..Fake::default() };
    let (session, server) = consented_to(fake, "account-settings.read workers-scripts.edit", &UPDATE_SCOPES, SignIn::update);
    let failure = session.install_server_onto(ACCOUNT, "pile-j0urnal1", &bundle).unwrap_err().to_string();
    assert!(failure.contains("HTTP 403: No access to the specified resource. (0)"), "{failure}");
    assert!(failure.contains(&format!("to PUT /accounts/{ACCOUNT}/workers/scripts/pile-")), "names the call: {failure}");
    let asked = requests_of(&server);
    assert!(asked.iter().any(|a| a.starts_with("DELETE") && a.contains("/workers/scripts/")), "taking it back was tried: {asked:?}");
}
