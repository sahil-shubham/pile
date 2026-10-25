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
}

fn stand_in(fake: Fake) -> (Cloudflare, Server) {
    let lock: Arc<Mutex<Value>> = Arc::new(Mutex::new(json!({
        "rules": fake.rules.clone().unwrap_or(json!([]))
    })));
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
            ok(json!({ "id": "token-id", "value": "token-value" }))
        }
        ("DELETE", p) if p == format!("/accounts/{ACCOUNT}/tokens/token-id") => ok(json!({})),
        ("DELETE", p) if p.starts_with(&format!("{buckets}/")) => ok(json!({})),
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
        granted: Some("account:read workers-r2.write account_api_tokens:create"),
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
        "account:read workers-r2.write account_api_tokens:create"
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
    for prefix in ["c/", "o/"] {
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
    assert_eq!(token["name"], "pile · Sahil's MacBook Pro · 2026-10-25");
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
        for (id, prefix) in [("pile-chunks", "c/"), ("pile-objects", "o/")] {
            let same: Vec<&Value> = rules.iter().filter(|r| r["id"] == id).collect();
            assert_eq!(same, [&right(id, prefix)], "{case}: {id}");
        }
    }

    // Exactly pile's already: nothing is set.
    let (session, server, _) = signed_in(Fake {
        rules: Some(json!([
            theirs,
            right("pile-chunks", "c/"),
            right("pile-objects", "o/")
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
    session.undo(&made.undo);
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
    session.undo(&made.undo);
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
        granted: Some("account:read workers-r2.write"),
        ..Fake::default()
    });
    let (sign_in, url) = SignIn::start(&cloudflare).unwrap();
    browser(&url, |state| format!("code=c&state={}", encode(state)));
    let failure = sign_in
        .finish(&AtomicBool::new(false), Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(
        failure,
        Failure::MissingScopes(vec!["account_api_tokens:create".into()])
    );
    assert!(failure.use_s3_instead());
    assert!(
        failure.to_string().contains("Use any S3-compatible bucket"),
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
        Failure::MissingScopes(vec!["account_api_tokens:create".into()])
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
