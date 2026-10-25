//! Settings' ways in to sync, through a real (headless) window: signing in with Cloudflare comes
//! first, then joining with a link, then any S3-compatible bucket. Cloudflare is a stand-in on a
//! local port (OAuth, the API, and a folder for R2's bucket), the browser a thread; nothing
//! reaches Cloudflare or the Keychain.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
use pile::settings_page::{CloudflareClient, Preset, SettingsPage};
use pile_core::PileDir;
use pile_sync::cloudflare::{Bucket, Cloudflare};

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";

fn launch(
    cx: &mut TestAppContext,
    client: Option<Cloudflare>,
) -> (AnyWindowHandle, Entity<SettingsPage>, tempfile::TempDir) {
    launch_with(cx, client, Arc::new(pile::sync::InMemory::default()))
}

/// A keychain that won't keep anything (locked, or access denied).
struct Refusing;

impl pile::sync::Secrets for Refusing {
    fn load(&self) -> std::io::Result<Option<pile_sync::connection::Connection>> {
        Ok(None)
    }
    fn save(&self, _: &pile_sync::connection::Connection) -> std::io::Result<()> {
        Err(std::io::Error::other("the keychain said no"))
    }
    fn forget(&self) -> std::io::Result<()> {
        Ok(())
    }
}

fn launch_with(
    cx: &mut TestAppContext,
    client: Option<Cloudflare>,
    secrets: Arc<dyn pile::sync::Secrets>,
) -> (AnyWindowHandle, Entity<SettingsPage>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    cx.update(|cx| {
        pile::init(cx);
        cx.set_global(CloudflareClient(client));
        pile::windows::init(pile, cx);
        pile::sync::init(Some("Mac".into()), secrets, cx);
    });
    let main = cx.update(pile::windows::open_main);
    cx.run_until_parked();
    cx.simulate_keystrokes(main.window, "cmd-,");
    cx.run_until_parked();
    let (window, page) = cx
        .update(|cx| pile::settings_page::window(cx))
        .expect("Settings is open");
    (window, page, dir)
}

fn shown(cx: &mut TestAppContext, page: &Entity<SettingsPage>) -> String {
    cx.update(|cx| page.read(cx).visible_text(cx))
}

fn on_page(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    page: &Entity<SettingsPage>,
    f: impl FnOnce(&mut SettingsPage, &mut gpui_kit::Window, &mut gpui_kit::Context<SettingsPage>),
) {
    cx.update_window(window, |_, window, cx| {
        page.update(cx, |page, cx| f(page, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
}

/// Sign in with Cloudflare, not yet waiting: the browser has to be on its way first, as the
/// wait blocks the test's executor until it comes back.
fn start_sign_in(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    page: &Entity<SettingsPage>,
) -> String {
    cx.update_window(window, |_, window, cx| {
        page.update(cx, |page, cx| page.sign_in(window, cx))
    })
    .unwrap();
    cx.opened_url().expect("Cloudflare's page, in the browser")
}

/// A stand-in for Cloudflare: what it was asked, by path.
struct StandIn {
    url: String,
    asked: Arc<Mutex<Vec<String>>>,
}

/// Answers OAuth and the API as Cloudflare does; `granted` is the scope the token comes with.
fn stand_in(granted: &'static str) -> StandIn {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (method, target, _body) = read_request(&mut stream);
            kept.lock().unwrap().push(format!("{method} {target}"));
            let path = target.split('?').next().unwrap_or("").to_owned();
            let ok = |result: &str| format!(r#"{{"success":true,"errors":[],"result":{result}}}"#);
            let body = match (method.as_str(), path.as_str()) {
                ("POST", "/oauth2/token") => {
                    format!(
                        r#"{{"access_token":"oauth-token","token_type":"bearer","scope":"{granted}"}}"#
                    )
                }
                ("POST", "/oauth2/revoke") => "{}".into(),
                ("GET", "/client/v4/accounts") => ok(&format!(
                    r#"[{{"id":"{ACCOUNT}","name":"Sahil's account"}}]"#
                )),
                ("GET", p) if p.ends_with("/r2/buckets") => {
                    ok(r#"{"buckets":[{"name":"photos"}]}"#)
                }
                ("POST", p) if p.ends_with("/r2/buckets") => ok(r#"{"name":"made"}"#),
                ("GET", p) if p.ends_with("/lock") => ok(r#"{"rules":[]}"#),
                ("PUT", p) if p.ends_with("/lock") => ok("{}"),
                ("GET", p) if p.ends_with("/permission_groups") => {
                    ok(r#"[{"id":"group","name":"Workers R2 Storage Bucket Item Write"}]"#)
                }
                ("POST", p) if p.ends_with("/tokens") => {
                    ok(r#"{"id":"token-id","value":"token-value"}"#)
                }
                ("DELETE", p) if p.contains("/tokens/") || p.contains("/r2/buckets/") => ok("{}"),
                _ => r#"{"success":false,"errors":[{"code":7003,"message":"No route"}]}"#.into(),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    StandIn { url, asked }
}

impl StandIn {
    fn client(&self, bucket: &std::path::Path) -> Cloudflare {
        Cloudflare {
            client_id: "pile-client".into(),
            authorize: format!("{}/oauth2/auth", self.url),
            token: format!("{}/oauth2/token", self.url),
            revoke: format!("{}/oauth2/revoke", self.url),
            api: format!("{}/client/v4", self.url),
            port: 0,
            s3_endpoint: Some(format!("file://{}", bucket.display())),
        }
    }

    fn asked(&self, what: &str) -> bool {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.starts_with(what))
    }
}

fn read_request(stream: &mut TcpStream) -> (String, String, Vec<u8>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut parts = line.split_whitespace();
    let (method, target) = (
        parts.next().unwrap_or("").to_owned(),
        parts.next().unwrap_or("").to_owned(),
    );
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (method, target, body)
}

/// The browser, given the page pile opened: comes back to pile with a code and the state it sent.
fn browser_allows(page: &str) {
    let query = page.split_once('?').unwrap().1;
    let param = |name: &str| {
        query
            .split('&')
            .find_map(|p| p.strip_prefix(&format!("{name}=")))
            .unwrap()
            .to_owned()
    };
    // Both stay percent-encoded, as they came.
    let (redirect, state) = (param("redirect_uri"), param("state"));
    let redirect = redirect.replace("%3A", ":").replace("%2F", "/");
    let host = redirect
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    std::thread::spawn(move || {
        let mut stream = TcpStream::connect(&host).unwrap();
        write!(
            stream,
            "GET /pile/oauth/callback?code=the-code&state={state} HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
    });
}

#[gpui_kit::test]
fn cloudflare_comes_first_then_a_link_then_any_s3_bucket(cx: &mut TestAppContext) {
    let (window, page, _dir) = launch(cx, None);
    let text = shown(cx, &page);
    let at = |what: &str| {
        text.find(what)
            .unwrap_or_else(|| panic!("{what} isn't shown: {text}"))
    };
    assert!(at("Sign in with Cloudflare") < at("Join your other device"));
    assert!(at("Join your other device") < at("Use any S3-compatible bucket"));

    // This build has no Cloudflare client: it says so, and where to go instead.
    on_page(cx, window, &page, |page, window, cx| {
        page.sign_in(window, cx)
    });
    let text = shown(cx, &page);
    assert!(text.contains("no Cloudflare sign-in yet"), "{text}");
    assert_eq!(cx.opened_url(), None, "no browser");
}

#[gpui_kit::test]
fn signing_in_with_cloudflare_makes_the_bucket_and_connects(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account:read workers-r2.write account_api_tokens:create");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));

    let opened = start_sign_in(cx, window, &page);
    assert!(
        opened.starts_with(&format!("{}/oauth2/auth?", cloudflare.url)),
        "{opened}"
    );
    assert!(shown(cx, &page).contains("Waiting for Cloudflare"));
    browser_allows(&opened);
    // The page waits off the UI thread; let it hear the browser.
    for _ in 0..200 {
        cx.run_until_parked();
        if shown(cx, &page).contains("Bucket: New bucket, photos") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let text = shown(cx, &page);
    assert!(
        text.contains("Signed in to Cloudflare.") && text.contains("Bucket: New bucket, photos"),
        "{text}"
    );

    on_page(cx, window, &page, |page, _, cx| {
        page.choose_bucket(Bucket::New, cx)
    });
    on_page(cx, window, &page, |page, _, cx| page.make_bucket(cx));
    let status = cx.update(|cx| pile::sync::status(cx));
    assert_eq!(
        status.place.as_deref(),
        Some(bucket.path().to_str().unwrap()),
        "{}",
        shown(cx, &page)
    );
    let text = shown(cx, &page);
    assert!(
        text.contains("Syncing through") && text.contains("Its history is locked"),
        "{text}"
    );
    assert!(cloudflare.asked("PUT /client/v4/accounts/"), "the lock");
    assert!(
        cloudflare.asked("POST /client/v4/accounts/"),
        "the bucket and the token"
    );
    assert!(
        cloudflare.asked("POST /oauth2/revoke"),
        "the sign-in let go"
    );
}

#[gpui_kit::test]
fn a_sign_in_without_the_token_scope_points_to_the_s3_section(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account:read workers-r2.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    browser_allows(&start_sign_in(cx, window, &page));
    for _ in 0..200 {
        cx.run_until_parked();
        if shown(cx, &page).contains("without letting pile") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let text = shown(cx, &page);
    assert!(
        text.contains("without letting pile make the bucket's key")
            && text.contains("under \"Use any S3-compatible bucket\""),
        "{text}"
    );
    assert_eq!(cx.update(|cx| pile::sync::status(cx)).place, None);
}

#[gpui_kit::test]
fn presets_fill_the_endpoint_and_region_and_problems_name_the_field(cx: &mut TestAppContext) {
    let (window, page, _dir) = launch(cx, None);
    let fields = |cx: &mut TestAppContext| cx.update(|cx| page.read(cx).s3_endpoint_and_region(cx));

    // R2 first: the account ID fills the endpoint (Tab: the link, then the account ID).
    cx.simulate_keystrokes(window, "tab tab");
    cx.simulate_input(window, "abc123");
    cx.run_until_parked();
    assert_eq!(
        fields(cx),
        (
            "https://abc123.r2.cloudflarestorage.com".into(),
            "auto".into()
        )
    );
    // Return in the section connects: the bucket's name is missing, and it says so.
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    assert!(
        shown(cx, &page).contains("The bucket's name is needed."),
        "{}",
        shown(cx, &page)
    );

    for (preset, endpoint, region) in [
        (
            Preset::Aws,
            "https://s3.us-east-1.amazonaws.com",
            "us-east-1",
        ),
        (
            Preset::B2,
            "https://s3.us-west-004.backblazeb2.com",
            "us-west-004",
        ),
        (
            Preset::Wasabi,
            "https://s3.us-east-1.wasabisys.com",
            "us-east-1",
        ),
        (Preset::Other, "", ""),
    ] {
        on_page(cx, window, &page, |page, window, cx| {
            page.choose_preset(preset, window, cx)
        });
        assert_eq!(fields(cx), (endpoint.into(), region.into()), "{preset:?}");
        assert!(shown(cx, &page).contains(preset.hint()), "{preset:?}");
    }
    assert!(shown(cx, &page).contains("If-None-Match"));

    // Test connection checks the fields before anything goes out.
    on_page(cx, window, &page, |page, _, cx| page.test_bucket(cx));
    assert!(
        shown(cx, &page).contains("The endpoint is needed"),
        "{}",
        shown(cx, &page)
    );
    on_page(cx, window, &page, |page, window, cx| {
        page.choose_preset(Preset::R2, window, cx)
    });
    assert_eq!(
        fields(cx).0,
        "https://abc123.r2.cloudflarestorage.com",
        "the account ID is kept"
    );
}

/// Waits, running the page's work, until it shows `text`.
fn until_shown(cx: &mut TestAppContext, page: &Entity<SettingsPage>, text: &str) {
    for _ in 0..200 {
        cx.run_until_parked();
        if shown(cx, page).contains(text) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("never showed {text:?}: {}", shown(cx, page));
}

/// Where the browser would come back to, from the page pile opened.
fn loopback(opened: &str) -> String {
    let redirect = opened
        .split('&')
        .find_map(|p| p.strip_prefix("redirect_uri="))
        .unwrap()
        .replace("%3A", ":")
        .replace("%2F", "/");
    redirect
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned()
}

/// Closes Settings (the test's handle let go first, as the window's is the last).
fn close(cx: &mut TestAppContext, window: AnyWindowHandle, page: Entity<SettingsPage>) {
    drop(page);
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| pile::settings_page::window(cx)).is_none());
}

#[gpui_kit::test]
fn closing_settings_while_waiting_for_the_browser_stops_listening(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account:read workers-r2.write account_api_tokens:create");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    let host = loopback(&start_sign_in(cx, window, &page));
    assert!(
        TcpStream::connect(&host).is_ok(),
        "listening while it waits"
    );

    close(cx, window, page);
    let mut closed = false;
    for _ in 0..100 {
        cx.run_until_parked();
        if TcpStream::connect(&host).is_err() {
            closed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(closed, "a late browser finds nothing listening on {host}");
    assert!(!cloudflare.asked("POST /oauth2/token"), "no code traded");
}

#[gpui_kit::test]
fn closing_settings_once_signed_in_revokes_the_sign_in(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account:read workers-r2.write account_api_tokens:create");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    browser_allows(&start_sign_in(cx, window, &page));
    until_shown(cx, &page, "Bucket: New bucket, photos");
    assert!(!cloudflare.asked("POST /oauth2/revoke"));

    close(cx, window, page);
    for _ in 0..100 {
        cx.run_until_parked();
        if cloudflare.asked("POST /oauth2/revoke") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        cloudflare.asked("POST /oauth2/revoke"),
        "the token isn't left live"
    );
    assert!(
        !cloudflare.asked(&format!("POST /client/v4/accounts/{ACCOUNT}/tokens")),
        "no key made"
    );
}

#[gpui_kit::test]
fn a_connection_the_keychain_wont_keep_takes_back_what_was_made(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account:read workers-r2.write account_api_tokens:create");
    let (window, page, _dir) = launch_with(
        cx,
        Some(cloudflare.client(bucket.path())),
        Arc::new(Refusing),
    );
    browser_allows(&start_sign_in(cx, window, &page));
    until_shown(cx, &page, "Bucket: New bucket, photos");
    on_page(cx, window, &page, |page, _, cx| page.make_bucket(cx));
    until_shown(cx, &page, "Couldn't keep the connection");
    assert_eq!(cx.update(|cx| pile::sync::status(cx)).place, None);
    let asked = cloudflare.asked.lock().unwrap().clone();
    let at = |what: &str| {
        asked
            .iter()
            .position(|a| a.starts_with(what))
            .unwrap_or_else(|| panic!("never asked {what}: {asked:#?}"))
    };
    let deleted = at(&format!(
        "DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id"
    ));
    at(&format!(
        "DELETE /client/v4/accounts/{ACCOUNT}/r2/buckets/pile-"
    ));
    assert!(
        deleted < at("POST /oauth2/revoke"),
        "taken back while the sign-in still can"
    );
}
