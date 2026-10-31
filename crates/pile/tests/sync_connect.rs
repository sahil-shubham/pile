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
use pile_sync::connection::Connection;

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
    fn recoveries(&self) -> std::io::Result<Vec<pile_sync::connection::Recovery>> {
        Ok(Vec::new())
    }
    fn keep_recoveries(&self, _: &[pile_sync::connection::Recovery]) -> std::io::Result<()> {
        Err(std::io::Error::other("the keychain said no"))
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

/// A stand-in for Cloudflare: what it was asked, by path, and the account's tokens (id, name).
struct StandIn {
    url: String,
    asked: Arc<Mutex<Vec<String>>>,
    tokens: Arc<Mutex<Vec<(String, String)>>>,
    /// Set: deleting a token is refused.
    refuse_delete: Arc<std::sync::atomic::AtomicBool>,
}

/// Answers OAuth and the API as Cloudflare does; `granted` is the scope the token comes with.
/// Tokens are `token-id`, `token-id-2`, …, valued `token-value`, `token-value-2`, ….
fn stand_in(granted: &'static str) -> StandIn {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let tokens: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let (kept, live) = (asked.clone(), tokens.clone());
    let refuse_delete: Arc<std::sync::atomic::AtomicBool> = Arc::default();
    let refusing = refuse_delete.clone();
    std::thread::spawn(move || {
        let mut made = 0;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (method, target, body) = read_request(&mut stream);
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
                ("GET", p) if p.ends_with("/tokens") => ok(&serde_json::to_string(
                    &live
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|(id, name)| serde_json::json!({ "id": id, "name": name }))
                        .collect::<Vec<_>>(),
                )
                .unwrap()),
                ("POST", p) if p.ends_with("/tokens") => {
                    made += 1;
                    let (id, value) = if made == 1 {
                        ("token-id".to_owned(), "token-value".to_owned())
                    } else {
                        (format!("token-id-{made}"), format!("token-value-{made}"))
                    };
                    let asked: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let name = asked["name"].as_str().unwrap().to_owned();
                    live.lock().unwrap().push((id.clone(), name));
                    ok(&format!(r#"{{"id":"{id}","value":"{value}"}}"#))
                }
                ("DELETE", p) if p.contains("/tokens/") => {
                    if refusing.load(std::sync::atomic::Ordering::Relaxed) {
                        r#"{"success":false,"errors":[{"code":9109,"message":"Unauthorized to access requested resource"}]}"#.into()
                    } else {
                        let id = p.rsplit('/').next().unwrap();
                        live.lock().unwrap().retain(|(t, _)| t != id);
                        ok("{}")
                    }
                }
                ("DELETE", p) if p.contains("/r2/buckets/") => ok("{}"),
                _ => r#"{"success":false,"errors":[{"code":7003,"message":"No route"}]}"#.into(),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    StandIn {
        url,
        asked,
        tokens,
        refuse_delete,
    }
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
            workers_dev: None,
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
    assert!(at("Sign in with Cloudflare") < at("Join from another device"));
    assert!(at("Join from another device") < at("Another S3 bucket…"));
    assert!(text.contains("encrypted on this Mac before they leave it"), "{text}");

    // What will Cloudflare ask for?: the list, in place, and away again.
    assert!(!text.contains("Account API Tokens Write"), "{text}");
    cx.update(|cx| page.update(cx, |page, cx| page.toggle_asks(cx)));
    let text = shown(cx, &page);
    assert!(
        text.contains("Cloudflare will ask you to allow pile to:")
            && text.contains("Account Settings Read")
            && text.contains("Workers R2 Storage Write")
            && text.contains("Account API Tokens Write")
            && text.contains("Pile keeps none of these permissions"),
        "{text}"
    );
    cx.update(|cx| page.update(cx, |page, cx| page.toggle_asks(cx)));
    assert!(!shown(cx, &page).contains("Account API Tokens Write"));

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
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));

    let opened = start_sign_in(cx, window, &page);
    assert!(
        opened.starts_with(&format!("{}/oauth2/auth?", cloudflare.url)),
        "{opened}"
    );
    let text = shown(cx, &page);
    assert!(
        text.contains("Waiting for Cloudflare") && text.contains("Account API Tokens Write"),
        "what Cloudflare will ask, while it asks: {text}"
    );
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
        text.contains("Sync now") && text.contains("Its history is locked"),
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
    let cloudflare = stand_in("account-settings.read workers-r2.write");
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
            && text.contains("under \"Another S3 bucket…\""),
        "{text}"
    );
    assert_eq!(cx.update(|cx| pile::sync::status(cx)).place, None);
}

#[gpui_kit::test]
fn presets_fill_the_endpoint_and_region_and_problems_name_the_field(cx: &mut TestAppContext) {
    let (window, page, _dir) = launch(cx, None);
    let fields = |cx: &mut TestAppContext| cx.update(|cx| page.read(cx).s3_endpoint_and_region(cx));

    // R2 first: the account ID fills the endpoint (Another S3 bucket… focuses the account ID).
    on_page(cx, window, &page, |page, window, cx| page.show_s3(window, cx));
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
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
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
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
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
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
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

// ---- Adding and removing devices ----------------------------------------------------------------

const PHONE: &str = "01JA0000000000000000000001";

/// Signs in on the Mac with the stand-in and connects to a new bucket (a folder), as
/// `signing_in_with_cloudflare_makes_the_bucket_and_connects` does.
fn connect_by_cloudflare(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    page: &Entity<SettingsPage>,
) {
    browser_allows(&start_sign_in(cx, window, page));
    until_shown(cx, page, "Bucket: New bucket, photos");
    on_page(cx, window, page, |page, _, cx| page.make_bucket(cx));
    until_shown(cx, page, "Sync now");
}

/// The browser, given Cloudflare's page: comes back to pile saying no.
fn browser_refuses(page: &str) {
    let query = page.split_once('?').unwrap().1;
    let param = |name: &str| {
        query
            .split('&')
            .find_map(|p| p.strip_prefix(&format!("{name}=")))
            .unwrap()
            .to_owned()
    };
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
            "GET /pile/oauth/callback?error=access_denied&state={state} HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
    });
}

/// Types `name` in the Device field (Add a device… shows it), then Add, without running the
/// page's work after: the wait for the browser blocks the test's executor until it comes back,
/// so the browser has to be on its way first. Cloudflare's page.
fn add(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    page: &Entity<SettingsPage>,
    name: &str,
) -> String {
    on_page(cx, window, page, |page, window, cx| {
        page.show_add_device(window, cx)
    });
    cx.simulate_input(window, name);
    cx.update(|cx| page.update(cx, |page, cx| page.add_device(cx)));
    cx.opened_url().expect("Cloudflare's page, in the browser")
}

#[gpui_kit::test]
fn the_mac_adds_a_device_with_a_key_of_its_own_and_removes_it(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    connect_by_cloudflare(cx, window, &page);
    until_shown(cx, &page, "Mac (this one) — its own key, pile · ");
    let mac = cx.update(|cx| pile::sync::connection(cx)).unwrap();
    assert_eq!(mac.key_id, "token-id");
    let text = shown(cx, &page);
    assert!(
        text.contains("Add a device…") && !text.contains("Copy link"),
        "the Mac's own key is never handed out: {text}"
    );

    // Add a device: Cloudflare asks again, for tokens (and R2, to lock the devices' notes).
    let opened = add(cx, window, &page, "Sahil's iPhone");
    assert!(
        opened.contains("scope=account-api-tokens.write%20workers-r2.write&"),
        "{opened}"
    );
    let text = shown(cx, &page);
    assert!(text.contains("allow pile there to add Sahil's iPhone"));
    assert!(
        text.contains("to give the new device its own key to this bucket")
            && text.contains("to protect the new device's notes from being deleted")
            && !text.contains("Account Settings Read"),
        "{text}"
    );
    browser_allows(&opened);
    until_shown(cx, &page, "Copied Sahil's iPhone's link");
    let link = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the link, copied");
    let phone = Connection::from_link(&link).unwrap();
    assert_eq!(phone.key_id, "token-id-2", "a token of its own");
    assert_ne!(phone.secret, mac.secret);
    assert_eq!((&phone.bucket, &phone.key), (&mac.bucket, &mac.key));
    assert!(!link.contains(&mac.secret));
    let date = pile_core::time::now().strftime("%Y-%m-%d").to_string();
    let token_name = phone.minted.as_ref().unwrap().name.clone();
    let id = token_name
        .strip_prefix(&format!("pile · Sahil's iPhone · {date} · "))
        .unwrap_or_else(|| panic!("{token_name}"));
    assert!(
        id.len() == 4 && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        "{id}"
    );
    assert_eq!(
        cloudflare
            .tokens
            .lock()
            .unwrap()
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["token-id", "token-id-2"]
    );
    // The Mac remembers it, and lists it until it joins.
    let kept = cx.update(|cx| pile::sync::connection(cx)).unwrap();
    assert_eq!(kept.invites.len(), 1);
    assert!(kept.unfinished.is_empty(), "its note gave way to it");
    assert_eq!(kept.invites[0].token, "token-id-2");
    until_shown(
        cx,
        &page,
        &format!("Sahil's iPhone — added, not joined yet · {token_name} [Remove]"),
    );
    assert!(
        cloudflare.asked("POST /oauth2/revoke"),
        "nothing kept after"
    );

    // The phone joins with it; a second device with the same link is refused.
    phone.claim(PHONE, "Sahil's iPhone", &date).unwrap();
    assert!(
        phone
            .claim("01JA0000000000000000000002", "iPad", &date)
            .is_err()
    );

    // Remove: Cloudflare asks again, then that token alone is deleted.
    cx.update_window(window, |_, window, cx| {
        page.update(cx, |page, cx| page.remove_device("token-id-2", window, cx))
    })
    .unwrap();
    let opened = cx.opened_url().unwrap();
    assert!(shown(cx, &page).contains("allow pile there to remove Sahil's iPhone"));
    browser_allows(&opened);
    until_shown(cx, &page, "Removed Sahil's iPhone's key");
    let text = shown(cx, &page);
    assert!(
        text.contains("keeps its copy of the pile and the encryption key"),
        "{text}"
    );
    assert!(cloudflare.asked(&format!(
        "DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id-2"
    )));
    let mac_deleted = format!("DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id");
    assert!(!cloudflare.asked.lock().unwrap().contains(&mac_deleted));
    assert_eq!(
        cloudflare
            .tokens
            .lock()
            .unwrap()
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["token-id"],
        "the Mac's own key is untouched"
    );
    assert!(
        cx.update(|cx| pile::sync::connection(cx))
            .unwrap()
            .invites
            .is_empty()
    );
    for _ in 0..200 {
        cx.run_until_parked();
        if !shown(cx, &page).contains("Sahil's iPhone —") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        !shown(cx, &page).contains("Sahil's iPhone —"),
        "{}",
        shown(cx, &page)
    );
    // The Mac still syncs.
    assert_eq!(
        cx.update(|cx| pile::sync::status(cx)).place.as_deref(),
        Some(bucket.path().to_str().unwrap())
    );
}

#[gpui_kit::test]
fn adding_a_device_refused_or_abandoned_makes_no_key(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    connect_by_cloudflare(cx, window, &page);
    let tokens = || cloudflare.tokens.lock().unwrap().len();
    assert_eq!(tokens(), 1, "the Mac's");

    // No on Cloudflare's page.
    browser_refuses(&add(cx, window, &page, "iPad"));
    until_shown(cx, &page, "Cloudflare didn't give pile access");
    assert_eq!(tokens(), 1);
    assert!(
        cx.update(|cx| pile::sync::connection(cx))
            .unwrap()
            .invites
            .is_empty()
    );

    // A name is needed: nothing is asked.
    cx.simulate_keystrokes(window, "cmd-a backspace enter");
    cx.run_until_parked();
    assert!(shown(cx, &page).contains("Name the device first"));

    // Cancelled while Cloudflare's page is open: the listener stops, nothing is made.
    cx.simulate_input(window, "iPad");
    cx.update_window(window, |_, _, cx| {
        page.update(cx, |page, cx| {
            page.add_device(cx);
            page.cancel_asking(cx);
        })
    })
    .unwrap();
    let opened = cx.opened_url().unwrap();
    until_shown(cx, &page, "Cancelled: nothing changed.");
    assert!(!shown(cx, &page).contains("Account API Tokens Write"));
    assert!(std::net::TcpStream::connect(loopback(&opened)).is_err());
    assert_eq!(tokens(), 1);
}

#[gpui_kit::test]
fn a_bucket_entered_by_hand_shares_its_link_and_says_so(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let secrets = Arc::new(pile::sync::InMemory::default());
    use pile::sync::Secrets as _;
    secrets
        .save(&Connection {
            endpoint: format!("file://{}", bucket.path().display()),
            key_id: "dashboard-key".into(),
            key: "07".repeat(32),
            ..Connection::default()
        })
        .unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (_window, page, _dir) = launch_with(cx, Some(cloudflare.client(bucket.path())), secrets);
    until_shown(cx, &page, "Mac (this one) — the bucket's one key");
    let text = shown(cx, &page);
    assert!(
        text.contains("Copy link")
            && text.contains(
                "This bucket's key was entered by hand, so pile can't make one for each device"
            )
            && !text.contains("Add a device…")
            && !text.contains("[Remove]"),
        "{text}"
    );
    assert!(cx.update(|cx| pile::sync::link(cx)).is_some());
    assert!(
        cloudflare.asked.lock().unwrap().is_empty(),
        "Cloudflare isn't asked"
    );
}

#[gpui_kit::test]
fn closing_settings_once_cloudflare_said_yes_removes_the_key_it_made(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    connect_by_cloudflare(cx, window, &page);
    until_shown(cx, &page, "Mac (this one) — its own key");
    let tokens = || cloudflare.tokens.lock().unwrap().len();
    assert_eq!(tokens(), 1, "the Mac's");

    browser_allows(&add(cx, window, &page, "Sahil's iPhone"));
    // The page's work a step at a time, until Cloudflare said yes and the key is about to be
    // made: then Settings closes.
    let mut making = false;
    for _ in 0..10_000 {
        if shown(cx, &page).contains("Making Sahil's iPhone's key") {
            making = true;
            break;
        }
        if !cx.executor().tick() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    assert!(making, "{}", shown(cx, &page));
    assert_eq!(tokens(), 1, "not made yet");
    close(cx, window, page);
    for _ in 0..200 {
        cx.run_until_parked();
        if cloudflare.asked("DELETE /client/v4/accounts/") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // It was made, then removed: nobody would ever see its link.
    assert!(
        cloudflare.asked(&format!(
            "DELETE /client/v4/accounts/{ACCOUNT}/tokens/token-id-2"
        )),
        "{:#?}",
        cloudflare.asked.lock().unwrap()
    );
    assert_eq!(
        cloudflare
            .tokens
            .lock()
            .unwrap()
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["token-id"],
        "only the Mac's key is left"
    );
    let kept = cx.update(|cx| pile::sync::connection(cx)).unwrap();
    assert!(
        kept.invites.is_empty() && kept.unfinished.is_empty(),
        "{kept:?}"
    );
    // No note in the bucket but the Mac's own: no device ever took it.
    assert_eq!(
        std::fs::read_dir(bucket.path().join("j")).unwrap().count(),
        1
    );
    assert!(cloudflare.asked("POST /oauth2/revoke"));
}

#[gpui_kit::test]
fn a_key_an_add_left_as_pile_quit_is_cleaned_up_next_time(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let name = "pile · iPad · 2026-10-26 · k3f9";
    let joined = "pile · iPad · 2026-10-26 · e1e1";
    let theirs = "pile · iPad · 2026-10-26 · b7x2";
    // An iPad added earlier the same day, which joined; another Mac on the bucket adding an
    // iPad the same day, not joined yet (nothing here knows of it); then this Mac adding an
    // iPad, noted, its key made, and pile quit before it was remembered.
    for (id, token) in [
        ("token-id", "pile · Mac · 2026-10-25 · m4c0"),
        ("ipad-earlier", joined),
        ("other-macs-ipad", theirs),
        ("ipad-orphan", name),
    ] {
        cloudflare
            .tokens
            .lock()
            .unwrap()
            .push((id.to_owned(), token.to_owned()));
    }
    let minted = |token: &str, name: &str| Connection {
        endpoint: format!("file://{}", bucket.path().display()),
        bucket: "made".into(),
        key_id: token.into(),
        key: "07".repeat(32),
        minted: Some(pile_sync::connection::Minted {
            account: ACCOUNT.into(),
            name: name.into(),
        }),
        ..Connection::default()
    };
    minted("ipad-earlier", joined)
        .claim("01JA0000000000000000000003", "iPad", "2026-10-26")
        .unwrap();
    let mac = Connection {
        unfinished: vec![pile_sync::connection::Unfinished {
            name: name.into(),
            device: "iPad".into(),
        }],
        ..minted("token-id", "pile · Mac · 2026-10-25 · m4c0")
    };
    let secrets = Arc::new(pile::sync::InMemory::default());
    use pile::sync::Secrets as _;
    secrets.save(&mac).unwrap();
    let (_window, page, _dir) = launch_with(cx, Some(cloudflare.client(bucket.path())), secrets);
    until_shown(
        cx,
        &page,
        &format!(
            "iPad — adding it didn't finish: a key named \"{name}\" may be left in Cloudflare [Clean up]"
        ),
    );
    assert!(shown(cx, &page).contains(&format!("iPad — its own key, {joined} [Remove]")));

    cx.update(|cx| page.update(cx, |page, cx| page.clean_up(name, cx)));
    let opened = cx.opened_url().unwrap();
    assert!(shown(cx, &page).contains("allow pile there to clean up after adding iPad"));
    browser_allows(&opened);
    until_shown(cx, &page, "Removed the key adding iPad left behind");
    assert_eq!(
        cloudflare
            .tokens
            .lock()
            .unwrap()
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["token-id", "ipad-earlier", "other-macs-ipad"],
        "the key nobody held went; the Mac's, the joined iPad's and the other Mac's new iPad's stayed"
    );
    assert!(
        cx.update(|cx| pile::sync::connection(cx))
            .unwrap()
            .unfinished
            .is_empty()
    );
    assert!(!shown(cx, &page).contains("adding it didn't finish"));
}

/// Runs `task` and the page's work to the end: its result.
fn finish<T: 'static>(cx: &mut TestAppContext, task: gpui_kit::Task<T>) -> T {
    let done = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = done.clone();
    cx.update(|cx| cx.spawn(async move |_| *into.borrow_mut() = Some(task.await)))
        .detach();
    for _ in 0..200 {
        cx.run_until_parked();
        if let Some(result) = done.borrow_mut().take() {
            return result;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("never finished");
}

#[gpui_kit::test]
fn a_link_taken_by_a_device_that_couldnt_keep_it_stays_used(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let link = Connection {
        endpoint: format!("file://{}", bucket.path().display()),
        key_id: "phone-token".into(),
        key: "07".repeat(32),
        minted: Some(pile_sync::connection::Minted {
            account: ACCOUNT.into(),
            name: "pile · Mac · 2026-10-26 · p0n3".into(),
        }),
        ..Connection::default()
    };
    // A keychain that won't keep it.
    let (_window, _page, _dir) = launch_with(cx, None, Arc::new(Refusing));
    let joining = cx.update(|cx| pile::sync::connect(link.clone(), pile::sync::Joining::Link, cx));
    let error = finish(cx, joining).unwrap_err();
    assert!(
        error.contains("Couldn't keep the connection")
            && error.contains("The link is this device's now"),
        "{error}"
    );
    assert_eq!(cx.update(|cx| pile::sync::status(cx)).place, None);
    // Used: its note stays in the bucket, another device is refused, this one may try again.
    assert_eq!(
        std::fs::read_dir(bucket.path().join("j")).unwrap().count(),
        1
    );
    assert!(
        link.claim("01JA0000000000000000000002", "iPad", "2026-10-26")
            .is_err()
    );
    link.claim(MAC, "Mac", "2026-10-26").unwrap();
}

#[gpui_kit::test]
fn a_key_made_for_a_connection_left_meanwhile_is_removed_not_kept_elsewhere(
    cx: &mut TestAppContext,
) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    connect_by_cloudflare(cx, window, &page);
    until_shown(cx, &page, "Mac (this one) — its own key");
    let tokens = || cloudflare.tokens.lock().unwrap().len();

    browser_allows(&add(cx, window, &page, "Sahil's iPhone"));
    // The page's work a step at a time, until the key is made for this bucket...
    for _ in 0..10_000 {
        if tokens() == 2 {
            break;
        }
        if !cx.executor().tick() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    assert_eq!(tokens(), 2, "{}", shown(cx, &page));
    // ... then this Mac disconnects and connects to another bucket before it's remembered.
    cx.update(pile::sync::disconnect).unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let other = Connection {
        endpoint: format!("file://{}", elsewhere.path().display()),
        key_id: "other-key".into(),
        key: "09".repeat(32),
        ..Connection::default()
    };
    let connecting =
        cx.update(|cx| pile::sync::connect(other.clone(), pile::sync::Joining::Own, cx));
    finish(cx, connecting).unwrap();
    until_shown(cx, &page, "doesn't sync through that bucket any more");
    for _ in 0..200 {
        cx.run_until_parked();
        if tokens() == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        cloudflare
            .tokens
            .lock()
            .unwrap()
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["token-id"],
        "the key made for the bucket left is removed"
    );
    let now = cx.update(|cx| pile::sync::connection(cx)).unwrap();
    assert!(now.same_place(&other));
    assert!(
        now.invites.is_empty() && now.unfinished.is_empty(),
        "nothing of the other bucket's add is kept here: {now:?}"
    );
}

#[gpui_kit::test]
fn what_pile_sync_invite_kept_meanwhile_stays_when_settings_adds_a_device(cx: &mut TestAppContext) {
    use pile::sync::Secrets as _;
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let secrets = Arc::new(pile::sync::InMemory::default());
    let (window, page, _dir) =
        launch_with(cx, Some(cloudflare.client(bucket.path())), secrets.clone());
    connect_by_cloudflare(cx, window, &page);
    // `pile sync invite iPad` in a terminal, while the app runs: the kept connection gains a
    // device the app's copy hasn't heard of.
    secrets
        .update(&mut |c| {
            c.invites.push(pile_sync::connection::Invite {
                token: "cli-token".into(),
                name: "pile · iPad · 2026-10-26 · c1i0".into(),
                device: "iPad".into(),
            });
            Ok(())
        })
        .unwrap();

    browser_allows(&add(cx, window, &page, "Sahil's iPhone"));
    until_shown(cx, &page, "Copied Sahil's iPhone's link");
    let kept = secrets.load().unwrap().unwrap();
    let tokens: Vec<&str> = kept.invites.iter().map(|i| i.token.as_str()).collect();
    assert_eq!(tokens, ["cli-token", "token-id-2"], "neither add is lost");
    assert_eq!(cx.update(|cx| pile::sync::connection(cx)), Some(kept));
}

#[gpui_kit::test]
fn a_device_name_too_long_for_its_keys_name_is_refused_before_cloudflare(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, _dir) = launch(cx, Some(cloudflare.client(bucket.path())));
    connect_by_cloudflare(cx, window, &page);
    let signed_in = cx.opened_url();
    let date = pile_core::time::now().strftime("%Y-%m-%d").to_string();
    let room = pile_sync::cloudflare::device_name_room(&date);
    on_page(cx, window, &page, |page, window, cx| {
        page.show_add_device(window, cx)
    });
    cx.simulate_input(window, &"i".repeat(room + 1));
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    let text = shown(cx, &page);
    assert!(
        text.contains("That name is too long") && text.contains(&format!("leaves {room} for")),
        "{text}"
    );
    assert_eq!(cx.opened_url(), signed_in, "Cloudflare isn't asked");
    assert_eq!(
        cloudflare.tokens.lock().unwrap().len(),
        1,
        "the Mac's alone"
    );
}

// ---- The recovery kit, and recovering --------------------------------------------------------

/// This device's recovery words, as its connection has them.
fn words_here(cx: &mut TestAppContext) -> [&'static str; 24] {
    cx.update(|cx| pile::sync::connection(cx))
        .expect("connected")
        .words()
        .unwrap()
}

/// Types the words the kit's check asks for (`wrong`: the first of them wrong), then Return.
fn type_back(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    page: &Entity<SettingsPage>,
    wrong: bool,
) {
    let words = words_here(cx);
    on_page(cx, window, page, |page, window, cx| {
        page.check_kit_words(window, cx)
    });
    let asked = cx
        .update(|cx| page.read(cx).kit_check_asks())
        .expect("three words asked for");
    for (i, n) in asked.into_iter().enumerate() {
        let word = words[n - 1];
        let typed = if wrong && i == 0 {
            // On the list, but not this word.
            if word == "zoo" { "abandon" } else { "zoo" }
        } else {
            // Four letters are enough.
            &word[..word.len().min(4)]
        };
        cx.simulate_input(window, typed);
        cx.simulate_keystrokes(window, if i < 2 { "tab" } else { "enter" });
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn signing_in_ends_with_the_kit_which_three_words_typed_back_check(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let secrets = Arc::new(pile::sync::InMemory::default());
    let (window, page, _dir) =
        launch_with(cx, Some(cloudflare.client(bucket.path())), secrets.clone());
    connect_by_cloudflare(cx, window, &page);

    // The last step of signing in: all 24 words, in order.
    let words = words_here(cx);
    let text = shown(cx, &page);
    let line: Vec<String> = words
        .iter()
        .enumerate()
        .map(|(i, w)| format!("{} {w}", i + 1))
        .collect();
    assert!(
        text.contains("Save your recovery kit") && text.contains(&line.join(" · ")),
        "{text}"
    );

    // Put off: the row stays red.
    on_page(cx, window, &page, |page, window, cx| page.close_kit(window, cx));
    assert!(
        shown(cx, &page).contains("Recovery kit — Not saved. If you lose this Mac"),
        "{}",
        shown(cx, &page)
    );

    // A wrong word is named, and nothing is kept.
    type_back(cx, window, &page, true);
    let asked = cx.update(|cx| page.read(cx).kit_check_asks()).unwrap();
    assert!(
        shown(cx, &page).contains(&format!("Word {} isn't right", asked[0])),
        "{}",
        shown(cx, &page)
    );
    use pile::sync::Secrets as _;
    assert_eq!(secrets.load().unwrap().unwrap().kit, None);

    // Right: saved, kept, and the row says so.
    type_back(cx, window, &page, false);
    let kept = secrets.load().unwrap().unwrap().kit.expect("the kit noted");
    assert_eq!(kept.device, "Mac");
    let text = shown(cx, &page);
    assert!(
        text.contains("Recovery kit — Saved ") && !text.contains("Not saved"),
        "{text}"
    );
    assert_eq!(cx.update(|cx| page.read(cx).kit_check_asks()), None);
}

#[gpui_kit::test]
fn a_connection_from_before_the_kit_asks_for_it_and_saves_the_page(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let secrets = Arc::new(pile::sync::InMemory::default());
    use pile::sync::Secrets as _;
    let mac = Connection {
        endpoint: format!("file://{}", bucket.path().display()),
        bucket: "pile-k3f9abcd".into(),
        key_id: "mac-token".into(),
        key: "07".repeat(32),
        minted: Some(pile_sync::connection::Minted {
            account: ACCOUNT.into(),
            name: "pile · Mac · 2026-10-20 · m4c0".into(),
        }),
        ..Connection::default()
    };
    secrets.save(&mac).unwrap();
    let (window, page, _dir) = launch_with(cx, None, secrets.clone());
    until_shown(cx, &page, "Recovery kit — Not saved");

    // Save Recovery Kit…: the words for the key in use, in a page saved where the panel says.
    on_page(cx, window, &page, |page, _, cx| page.open_kit(cx));
    on_page(cx, window, &page, |page, window, cx| page.save_kit(window, cx));
    assert!(cx.did_prompt_for_new_path());
    let saved = tempfile::tempdir().unwrap();
    let path = saved.path().join("kit.html");
    // An older kit there, readable by anyone: replaced, and readable by this user alone.
    std::fs::write(&path, "an older kit").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    cx.run_until_parked();
    let html = std::fs::read_to_string(&path).expect("the kit saved");
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let words = words_here(cx);
    assert!(words.iter().all(|w| html.contains(w)) && html.contains("pile-k3f9abcd"));
    assert!(!html.contains(&mac.key) && !html.contains("mac-token"));
    assert!(
        cx.opened_url()
            .is_some_and(|url| url.starts_with("file://") && url.ends_with("/kit.html")),
        "opened in the browser, to print"
    );
    // Then checked, as after signing in.
    assert!(cx.update(|cx| page.read(cx).kit_check_asks()).is_some());
    type_back(cx, window, &page, false);
    assert!(secrets.load().unwrap().unwrap().kit.is_some());
    assert!(
        cx.update(|cx| pile::sync::connection(cx))
            .unwrap()
            .same_place(&mac),
        "nothing but the kit changed"
    );
}

/// What a Mac synced through the folder `bucket` under `master` before it was lost: one page,
/// and its note as a device that took its own token. Its writer.
fn lost_mac(bucket: &std::path::Path, master: &[u8; 32]) -> &'static str {
    const LOST: &str = "01JB0000000000000000000009";
    let home = tempfile::tempdir().unwrap();
    let pile = PileDir::new(home.path().canonicalize().unwrap().join("Pile"), LOST);
    pile.ensure().unwrap();
    let now = pile_core::time::now();
    let (mut doc, _) = pile_core::Doc::open(pile.root().join("river.md"), &pile, &now).unwrap();
    doc.update("the river was low\n", pile_core::Src::Key, &now, &now)
        .unwrap();
    doc.close(&now).unwrap();
    let connection = Connection {
        endpoint: format!("file://{}", bucket.display()),
        key_id: "lost-token".into(),
        minted: Some(pile_sync::connection::Minted {
            account: ACCOUNT.into(),
            name: "pile · Old Mac · 2026-10-01 · l0st".into(),
        }),
        ..Connection::default()
    }
    .with_master(master);
    connection.claim(LOST, "Old Mac", "2026-10-01").unwrap();
    let store = connection.store().unwrap();
    let report = pile_sync::Sync::new(&pile, store.as_ref(), &connection.keys().unwrap(), "Old Mac")
        .run(&now)
        .unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    LOST
}

/// Recover with your recovery words…, typed in, then signing in, up to the bucket list.
fn recover_up_to_the_buckets(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    page: &Entity<SettingsPage>,
    words: &str,
) {
    on_page(cx, window, page, |page, window, cx| page.show_recover(window, cx));
    cx.simulate_input(window, words);
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    until_shown(cx, page, "Now sign in with the Cloudflare account");
    browser_allows(&start_sign_in(cx, window, page));
    until_shown(cx, page, "Bucket: photos");
    assert!(!shown(cx, page).contains("New bucket"), "{}", shown(cx, page));
}

#[gpui_kit::test]
fn the_recovery_words_bring_the_pile_back_on_a_new_mac(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    let master = [0x42u8; 32];
    let lost = lost_mac(bucket.path(), &master);
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let (window, page, dir) = launch(cx, Some(cloudflare.client(bucket.path())));

    // Words are checked here first: a misspelt one is named, by where it is.
    let words = pile_sync::phrase::words(&master);
    let mut misspelt = words.map(str::to_owned);
    misspelt[6] = format!("{}q", &misspelt[6][..misspelt[6].len() - 1]);
    on_page(cx, window, &page, |page, window, cx| page.show_recover(window, cx));
    cx.simulate_input(window, &misspelt.join(" "));
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    assert!(shown(cx, &page).contains("Word 7,"), "{}", shown(cx, &page));
    assert!(cx.opened_url().is_none(), "Cloudflare isn't asked yet");

    // The right words (numbered, as copied off the kit), then Cloudflare, then the bucket.
    let numbered: Vec<String> = words
        .iter()
        .enumerate()
        .map(|(i, w)| format!("{}. {w}", i + 1))
        .collect();
    recover_up_to_the_buckets(cx, window, &page, &numbered.join(" "));
    on_page(cx, window, &page, |page, _, cx| page.make_bucket(cx));
    until_shown(cx, &page, "Recovered.");
    assert_eq!(
        cx.update(|cx| pile::sync::status(cx)).place.as_deref(),
        Some(bucket.path().to_str().unwrap())
    );
    assert_eq!(
        cx.update(|cx| pile::sync::connection(cx)).unwrap().master().unwrap(),
        master
    );
    assert!(
        !shown(cx, &page).contains("Not saved"),
        "the words were just typed: no kit to ask for"
    );

    // The page comes back on disk, and the lost Mac is listed, to remove.
    let river = dir.path().canonicalize().unwrap().join("Pile/river.md");
    for _ in 0..200 {
        cx.run_until_parked();
        if river.exists() && shown(cx, &page).contains("Old Mac") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        std::fs::read_to_string(&river)
            .unwrap_or_default()
            .contains("the river was low")
    );
    let text = shown(cx, &page);
    assert!(
        text.lines()
            .any(|l| l.starts_with("Old Mac") && l.ends_with("[Remove]")),
        "{lost}: {text}"
    );
    assert!(cloudflare.asked("POST /oauth2/revoke"), "the sign-in let go");
}

#[gpui_kit::test]
fn words_for_another_pile_recover_nothing_and_leave_no_key(cx: &mut TestAppContext) {
    let bucket = tempfile::tempdir().unwrap();
    lost_mac(bucket.path(), &[0x42; 32]);
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let secrets = Arc::new(pile::sync::InMemory::default());
    let (window, page, _dir) =
        launch_with(cx, Some(cloudflare.client(bucket.path())), secrets.clone());

    let other = pile_sync::phrase::words(&[0x43; 32]).join(" ");
    recover_up_to_the_buckets(cx, window, &page, &other);
    on_page(cx, window, &page, |page, _, cx| page.make_bucket(cx));
    until_shown(cx, &page, "These words don't open the pile in photos");
    assert_eq!(cx.update(|cx| pile::sync::status(cx)).place, None);
    use pile::sync::Secrets as _;
    assert!(secrets.load().unwrap().is_none(), "nothing kept");
    assert!(
        secrets.recoveries().unwrap().is_empty(),
        "its key gone, nothing is left noted"
    );
    assert!(
        cloudflare.tokens.lock().unwrap().is_empty(),
        "the key made to look is removed"
    );
    assert!(
        !cloudflare.asked("DELETE /client/v4/accounts/0123456789abcdef0123456789abcdef/r2/buckets"),
        "the bucket is never removed"
    );
    // Still signed in: another bucket can be picked.
    assert!(shown(cx, &page).contains("Recover"), "{}", shown(cx, &page));
}

/// A recovery whose key Cloudflare wouldn't delete says so, naming it, and keeps a note of it;
/// once a recovery goes through, the note shows in Devices, where Clean up removes the key.
/// (A key made just as pile quit is noted the same way, before it's made.)
#[gpui_kit::test]
fn a_key_a_recovery_left_behind_is_named_and_cleaned_up_once_recovered(cx: &mut TestAppContext) {
    use pile::sync::Secrets as _;
    use std::sync::atomic::Ordering;
    let bucket = tempfile::tempdir().unwrap();
    let master = [0x42u8; 32];
    lost_mac(bucket.path(), &master);
    let cloudflare = stand_in("account-settings.read workers-r2.write account-api-tokens.write");
    let secrets = Arc::new(pile::sync::InMemory::default());
    let (window, page, _dir) =
        launch_with(cx, Some(cloudflare.client(bucket.path())), secrets.clone());

    cloudflare.refuse_delete.store(true, Ordering::Relaxed);
    let other = pile_sync::phrase::words(&[0x43; 32]).join(" ");
    recover_up_to_the_buckets(cx, window, &page, &other);
    on_page(cx, window, &page, |page, _, cx| page.make_bucket(cx));
    until_shown(cx, &page, "pile couldn't make sure the key");
    let noted = secrets.recoveries().unwrap();
    assert_eq!(noted.len(), 1, "{noted:?}");
    let left = noted[0].adding.name.clone();
    assert!(shown(cx, &page).contains(&left), "{}", shown(cx, &page));
    assert!(
        cloudflare.tokens.lock().unwrap().iter().any(|(_, n)| *n == left),
        "still in the account"
    );
    assert_eq!(noted[0].account, ACCOUNT);

    cloudflare.refuse_delete.store(false, Ordering::Relaxed);
    let words = pile_sync::phrase::words(&master).join(" ");
    recover_up_to_the_buckets(cx, window, &page, &words);
    on_page(cx, window, &page, |page, _, cx| page.make_bucket(cx));
    until_shown(cx, &page, "Recovered.");
    assert!(secrets.recoveries().unwrap().is_empty(), "taken in");
    let kept = secrets.load().unwrap().unwrap();
    assert_eq!(
        kept.unfinished.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(),
        [left.as_str()],
        "the key left behind, noted with the connection; not this device's own"
    );
    until_shown(
        cx,
        &page,
        &format!("a key named \"{left}\" may be left in Cloudflare [Clean up]"),
    );

    cx.update(|cx| page.update(cx, |page, cx| page.clean_up(&left, cx)));
    let opened = cx.opened_url().unwrap();
    browser_allows(&opened);
    until_shown(cx, &page, "Removed the key");
    let tokens = cloudflare.tokens.lock().unwrap().clone();
    assert!(!tokens.iter().any(|(_, n)| *n == left), "{tokens:?}");
    assert!(
        tokens.iter().any(|(id, _)| *id == kept.key_id),
        "this device's own key stays: {tokens:?}"
    );
    assert!(secrets.load().unwrap().unwrap().unfinished.is_empty());
}

/// The recovery words don't stay in a field nobody sees: Back, or another way in, empties it.
#[gpui_kit::test]
fn words_typed_go_when_their_field_does(cx: &mut TestAppContext) {
    let (window, page, _dir) = launch(cx, None);
    let words = pile_sync::phrase::words(&[0x42; 32]).join(" ");
    let typed = |cx: &mut TestAppContext| cx.update(|cx| page.read(cx).words_field(cx));
    for leave in [
        SettingsPage::back as fn(&mut SettingsPage, &mut gpui_kit::Window, &mut gpui_kit::Context<SettingsPage>),
        SettingsPage::show_s3,
        SettingsPage::show_join,
    ] {
        on_page(cx, window, &page, |page, window, cx| page.show_recover(window, cx));
        cx.simulate_input(window, &words);
        cx.run_until_parked();
        assert_eq!(typed(cx), words);
        on_page(cx, window, &page, leave);
        assert_eq!(typed(cx), "");
    }
}
