//! Settings for a pile on pile's own server, through real (headless) windows: signing in with
//! Cloudflare for a new pile puts pile's server up (a stand-in for Cloudflare's OAuth and API,
//! which runs the native `pile-server` where Cloudflare would run the Worker it was given, with
//! the setup code's verifier and the bundle's hash the upload carried); the Mac joins it as its
//! first device; another device joins by the Mac's code, with the six digits both show; both
//! sync through it; removing one refuses it; and a newer bundle in pile.app updates it, after
//! one consent. Nothing reaches Cloudflare or the Keychain.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
use pile::settings_page::{CloudflareClient, ServerBundleSource, SettingsPage};
use pile_core::PileDir;
use pile_sync::cloudflare::Cloudflare;
use pile_sync::server_bundle::ServerBundle;
use serde_json::Value;

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const LAPTOP: &str = "01J9ZK3Q6V8M2T4N7R1B5C0DAA";
const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";
const SCOPES: &str = "account-settings.read workers-r2.write workers-scripts.admin";

/// A bundle as pile.app would carry one: a made-up Worker, since the stand-in runs the native
/// server in its place. `n` makes another (a newer build).
fn bundle(n: u8) -> Arc<ServerBundle> {
    let js = format!("export default {{}} // {n}\n");
    let file = format!("shim.js\tapplication/javascript+module\t{}\n{js}", js.len());
    Arc::new(ServerBundle::parse(file.as_bytes()).unwrap())
}

/// What the stand-in for Cloudflare was asked and holds.
#[derive(Default)]
struct Cloud {
    asked: Vec<String>,
    scripts: Vec<String>,
    /// Each script upload's metadata, in order.
    uploads: Vec<Value>,
    /// The Worker, run natively, and its bucket's folder.
    running: Option<pile_server_native::Running>,
}

struct StandIn {
    url: String,
    /// Where every Worker answers (`Cloudflare::workers_dev`).
    worker: String,
    cloud: Arc<Mutex<Cloud>>,
    _bucket: tempfile::TempDir,
}

impl StandIn {
    fn asked(&self, what: &str) -> bool {
        self.cloud.lock().unwrap().asked.iter().any(|a| a == what)
    }

    fn client(&self) -> Cloudflare {
        Cloudflare {
            client_id: "pile-client".into(),
            authorize: format!("{}/oauth2/auth", self.url),
            token: format!("{}/oauth2/token", self.url),
            revoke: format!("{}/oauth2/revoke", self.url),
            api: format!("{}/client/v4", self.url),
            port: 0,
            s3_endpoint: None,
            workers_dev: Some(self.worker.clone()),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> (String, String, Vec<u8>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or("").to_owned(), parts.next().unwrap_or("").to_owned());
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

/// The upload's metadata part.
fn metadata(body: &[u8]) -> Value {
    let text = String::from_utf8_lossy(body);
    let start = text.find("Content-Type: application/json\r\n\r\n").unwrap() + "Content-Type: application/json\r\n\r\n".len();
    let end = start + text[start..].find("\r\n--").unwrap();
    serde_json::from_str(&text[start..end]).unwrap()
}

fn binding<'a>(metadata: &'a Value, name: &str) -> Option<&'a Value> {
    metadata["bindings"].as_array()?.iter().find(|b| b["name"] == name)
}

/// Answers OAuth and the API as Cloudflare does, and runs each uploaded Worker as the native
/// server over one folder, with what its bindings say.
fn stand_in() -> StandIn {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // The Worker's address, known before it's up.
    let worker_addr = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let worker = format!("http://{worker_addr}");
    let bucket = tempfile::tempdir().unwrap();
    let folder: PathBuf = bucket.path().to_owned();
    let cloud: Arc<Mutex<Cloud>> = Arc::default();
    let kept = cloud.clone();
    let worker_url = worker.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (method, target, body) = read_request(&mut stream);
            let mut cloud = kept.lock().unwrap();
            cloud.asked.push(format!("{method} {target}"));
            let path = target.split('?').next().unwrap_or("").to_owned();
            let ok = |result: &str| format!(r#"{{"success":true,"errors":[],"result":{result}}}"#);
            let account = format!("/client/v4/accounts/{ACCOUNT}");
            let body = match (method.as_str(), path.as_str()) {
                ("POST", "/oauth2/token") => format!(r#"{{"access_token":"oauth-token","token_type":"bearer","scope":"{SCOPES} workers-scripts.edit"}}"#),
                ("POST", "/oauth2/revoke") => "{}".into(),
                ("GET", "/client/v4/accounts") => ok(&format!(r#"[{{"id":"{ACCOUNT}","name":"Someone's account"}}]"#)),
                ("GET", p) if p == format!("{account}/workers/subdomain") => ok(r#"{"subdomain":"someone"}"#),
                ("GET", p) if p == format!("{account}/workers/scripts") => {
                    ok(&serde_json::to_string(&cloud.scripts.iter().map(|s| serde_json::json!({ "id": s })).collect::<Vec<_>>()).unwrap())
                }
                ("POST", p) if p.ends_with("/r2/buckets") => ok("{}"),
                ("GET", p) if p.ends_with("/lock") => ok(r#"{"rules":[]}"#),
                ("PUT", p) if p.ends_with("/lock") => ok("{}"),
                ("POST", p) if p.ends_with("/subdomain") => ok(r#"{"enabled":true}"#),
                ("PUT", p) if p.starts_with(&format!("{account}/workers/scripts/")) => {
                    let name = p.rsplit('/').next().unwrap().to_owned();
                    let meta = metadata(&body);
                    let setup_given = binding(&meta, "PILE_SETUP")
                        .map(|b| pile_server::registry::Setup::parse(b["text"].as_str().unwrap()).expect("PILE_SETUP reads as the Worker reads it"));
                    let bundle = binding(&meta, "PILE_BUNDLE").and_then(|b| b["text"].as_str()).map(str::to_owned);
                    // A new upload replaces the running one; the bucket stays.
                    if let Some(old) = cloud.running.take() {
                        old.stop();
                    }
                    let options = pile_server_native::Options { url: Some(worker_url.clone()), setup_given, bundle, ..Default::default() };
                    cloud.running = Some(pile_server_native::Running::spawn(&worker_addr, pile_server_native::Folder::new(&folder), options).unwrap());
                    if !cloud.scripts.contains(&name) {
                        cloud.scripts.push(name);
                    }
                    cloud.uploads.push(meta);
                    ok("{}")
                }
                ("GET", p) if p.ends_with("/settings") => {
                    let bucket = cloud.uploads.iter().rev().find_map(|m| binding(m, "BUCKET").and_then(|b| b["bucket_name"].as_str()).map(str::to_owned));
                    ok(&serde_json::json!({ "bindings": [{ "type": "r2_bucket", "name": "BUCKET", "bucket_name": bucket }] }).to_string())
                }
                ("DELETE", _) => ok("{}"),
                _ => r#"{"success":false,"errors":[{"code":7003,"message":"No route"}]}"#.into(),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    StandIn { url, worker, cloud, _bucket: bucket }
}

/// The browser, given the page pile opened: comes back to pile with a code and the state it sent.
fn browser_allows(page: &str) {
    let query = page.split_once('?').unwrap().1;
    let param = |name: &str| query.split('&').find_map(|p| p.strip_prefix(&format!("{name}="))).unwrap().to_owned();
    let (redirect, state) = (param("redirect_uri"), param("state"));
    let redirect = redirect.replace("%3A", ":").replace("%2F", "/");
    let host = redirect.trim_start_matches("http://").split('/').next().unwrap().to_owned();
    std::thread::spawn(move || {
        let mut stream = TcpStream::connect(&host).unwrap();
        write!(stream, "GET /pile/oauth/callback?code=the-code&state={state} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
    });
}

fn scopes_asked(page: &str) -> String {
    let query = page.split_once('?').unwrap().1;
    query.split('&').find_map(|p| p.strip_prefix("scope=")).unwrap().replace("%20", " ").replace('+', " ")
}

struct Device {
    window: AnyWindowHandle,
    page: Entity<SettingsPage>,
    pile: PileDir,
    _dir: tempfile::TempDir,
}

fn launch(cx: &mut TestAppContext, writer: &str, name: &str, client: Option<Cloudflare>, bundle: Option<Arc<ServerBundle>>) -> Device {
    // pile's server, Cloudflare's stand-in and the waits for a device run on threads of their
    // own, which wake the app from there.
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), writer);
    pile.ensure().unwrap();
    let kept = pile.clone();
    cx.update(|cx| {
        pile::init(cx);
        cx.set_global(CloudflareClient(client));
        cx.set_global(ServerBundleSource(bundle));
        pile::windows::init(kept, cx);
        pile::sync::init(Some(name.into()), Arc::new(pile::sync::InMemory::default()), cx);
    });
    let main = cx.update(pile::windows::open_main);
    cx.run_until_parked();
    cx.simulate_keystrokes(main.window, "cmd-,");
    cx.run_until_parked();
    let (window, page) = cx.update(|cx| pile::settings_page::window(cx)).expect("Settings is open");
    Device { window, page, pile, _dir: dir }
}

fn shown(cx: &mut TestAppContext, page: &Entity<SettingsPage>) -> String {
    cx.update(|cx| page.read(cx).visible_text(cx))
}

/// Steps both apps along (each one's background work, the threads they wait on) until
/// `ready` says so, for up to 20 s.
fn until(cxs: &mut [&mut TestAppContext], mut ready: impl FnMut(&mut [&mut TestAppContext]) -> bool, what: &str) {
    for _ in 0..2000 {
        for cx in cxs.iter_mut() {
            cx.run_until_parked();
        }
        if ready(cxs) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never: {what}");
}

fn until_shown(cxs: &mut [&mut TestAppContext], at: usize, page: &Entity<SettingsPage>, text: &str) -> String {
    let mut last = String::new();
    for _ in 0..2000 {
        for cx in cxs.iter_mut() {
            cx.run_until_parked();
        }
        last = shown(cxs[at], page);
        if last.contains(text) {
            return last;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never showed {text:?}: {last}");
}

fn on_page(cx: &mut TestAppContext, device: &Device, f: impl FnOnce(&mut SettingsPage, &mut gpui_kit::Window, &mut gpui_kit::Context<SettingsPage>)) {
    cx.update_window(device.window, |_, window, cx| device.page.update(cx, |page, cx| f(page, window, cx))).unwrap();
}

/// Signs in on `mac` for a new pile and sets up pile's server, as far as the Mac syncing
/// through it.
fn set_up(cx: &mut TestAppContext, mac: &Device, cloudflare: &StandIn) {
    on_page(cx, mac, |page, window, cx| page.sign_in(window, cx));
    let opened = cx.opened_url().expect("Cloudflare's page, in the browser");
    assert_eq!(scopes_asked(&opened), SCOPES, "one consent: the accounts, R2, and Worker scripts");
    let text = shown(cx, &mac.page);
    assert!(text.contains("Manage Workers (Workers Admin), to create pile's server in your account"), "{text}");
    browser_allows(&opened);
    cx.run_until_parked();
    let text = shown(cx, &mac.page);
    assert!(text.contains("Signed in to Cloudflare."), "{text}");
    assert!(text.contains("pile makes a bucket and puts its server in front of it"), "{text}");
    assert!(!text.contains("Bucket:"), "no bucket to pick: {text}");
    on_page(cx, mac, |page, _, cx| page.make_bucket(cx));
    until_shown(&mut [cx], 0, &mac.page, "pile's server is up at");
    assert!(cloudflare.asked("POST /oauth2/revoke"), "the sign-in let go");
}

#[gpui_kit::test]
fn a_new_pile_goes_on_its_own_server_and_a_device_joins_by_its_code(a: &mut TestAppContext, b: &mut TestAppContext) {
    let cloudflare = stand_in();
    let shipped = bundle(1);
    let mac = launch(a, MAC, "Mac", Some(cloudflare.client()), Some(shipped.clone()));
    set_up(a, &mac, &cloudflare);

    // What went up: the bucket, the Worker bound to it, its workers.dev address on.
    let name = {
        let cloud = cloudflare.cloud.lock().unwrap();
        let name = cloud.scripts[0].clone();
        assert!(name.starts_with("pile-") && name.len() == 13, "{name}");
        for asked in [
            format!("GET /client/v4/accounts/{ACCOUNT}/workers/subdomain"),
            format!("POST /client/v4/accounts/{ACCOUNT}/r2/buckets"),
            format!("PUT /client/v4/accounts/{ACCOUNT}/workers/scripts/{name}"),
            format!("POST /client/v4/accounts/{ACCOUNT}/workers/scripts/{name}/subdomain"),
        ] {
            assert!(cloud.asked.contains(&asked), "{asked}: {:?}", cloud.asked);
        }
        assert!(!cloud.asked.iter().any(|a| a.contains("subdomain") && a.starts_with("PUT")), "the subdomain is only read");
        let meta = &cloud.uploads[0];
        assert_eq!(binding(meta, "BUCKET").unwrap()["bucket_name"], name.as_str());
        assert_eq!(binding(meta, "DOORBELL").unwrap()["type"], "durable_object_namespace");
        assert_eq!(binding(meta, "PILE_SETUP").unwrap()["type"], "secret_text", "the verifier, never shown");
        assert_eq!(binding(meta, "PILE_BUNDLE").unwrap()["text"], shipped.sha256.as_str());
        assert_eq!(meta["migrations"]["new_sqlite_classes"][0], "Doorbell");
        name
    };
    let connection = a.update(|cx| pile::sync::connection(cx)).unwrap();
    assert_eq!(connection.server.as_ref().unwrap().url, cloudflare.worker);
    assert!(connection.endpoint.is_empty() && connection.secret.is_empty(), "no bucket token on the device");
    let text = until_shown(&mut [a], 0, &mac.page, "Mac (this one)");
    assert!(text.contains(&format!(" · version {}, up to date\nSync now", &shipped.sha256[..8])), "{text}");
    assert!(text.contains("Add a device…"), "{text}");
    let _ = name;

    // Add a device: a code for it, and the six digits both show.
    on_page(a, &mac, |page, window, cx| page.show_add_device(window, cx));
    a.simulate_input(mac.window, "Laptop");
    on_page(a, &mac, |page, _, cx| page.server_add(cx));
    let text = until_shown(&mut [a], 0, &mac.page, "pile:j1.");
    assert!(text.contains("[QR code]") && text.contains("It works once, for ten minutes."), "{text}");
    let code = text.lines().find(|l| l.starts_with("pile:j1.")).unwrap().to_owned();

    let laptop = launch(b, LAPTOP, "Laptop", None, None);
    on_page(b, &laptop, |page, window, cx| page.open_code(&code, window, cx));
    let text = until_shown(&mut [&mut *a, &mut *b], 1, &laptop.page, "This Mac shows ");
    let digits = text.split("This Mac shows ").nth(1).unwrap()[..7].to_owned();
    assert!(digits.chars().filter(char::is_ascii_digit).count() == 6, "{digits}");
    let asked = until_shown(&mut [&mut *a, &mut *b], 0, &mac.page, "Does Laptop show ");
    assert!(asked.contains(&format!("Does Laptop show {digits}?")), "both show the same six digits: {asked}");
    on_page(a, &mac, |page, _, cx| page.server_compare(true, cx));
    until_shown(&mut [&mut *a, &mut *b], 0, &mac.page, "Added Laptop.");
    until(&mut [&mut *a, &mut *b], |cxs| cxs[1].update(|cx| pile::sync::connection(cx)).is_some(), "the laptop keeps its connection");
    let joined = b.update(|cx| pile::sync::connection(cx)).unwrap();
    assert_eq!(joined.key, connection.key, "the pile's key, handed over sealed");
    assert_ne!(joined.server.as_ref().unwrap().device_key, connection.server.as_ref().unwrap().device_key, "a key of its own");

    // Both sync: the Mac's writing reaches the laptop through the server.
    let written = mac.pile.root().join("hello.md");
    let (mut doc, _) = pile_core::Doc::open(written.clone(), &mac.pile, &pile_core::time::now()).unwrap();
    doc.update("Written on the Mac", pile_core::Src::Key, &pile_core::time::now(), &pile_core::time::now()).unwrap();
    doc.close(&pile_core::time::now()).unwrap();
    a.update(pile::sync::sync_now);
    until(&mut [&mut *a, &mut *b], |cxs| matches!(cxs[0].update(|cx| pile::sync::status(cx)).last, Some(Ok(_))), "the Mac synced");
    b.update(pile::sync::sync_now);
    let arrived = laptop.pile.root().join("hello.md");
    until(&mut [&mut *a, &mut *b], |_| std::fs::read_to_string(&arrived).is_ok_and(|t| t.contains("Written on the Mac")), "the laptop has it");

    // Remove the laptop: its next request is refused.
    let text = until_shown(&mut [&mut *a, &mut *b], 0, &mac.page, "Laptop — added");
    assert!(text.contains("Laptop — added") && text.contains("by Mac [Remove]"), "{text}");
    let laptop_id = {
        let store = joined.server.as_ref().unwrap().store().unwrap();
        store.device().to_string()
    };
    on_page(a, &mac, |page, _, cx| page.remove_from_server(&laptop_id, "Laptop", cx));
    let text = until_shown(&mut [&mut *a, &mut *b], 0, &mac.page, "Removed Laptop");
    assert!(text.contains("the server refuses it"), "{text}");
    b.update(pile::sync::sync_now);
    until(
        &mut [&mut *a, &mut *b],
        |cxs| matches!(cxs[1].update(|cx| pile::sync::status(cx)).last, Some(Err(e)) if e.contains("removed")),
        "the laptop is refused",
    );
}

#[gpui_kit::test]
fn a_newer_bundle_in_pile_app_updates_the_server_after_one_consent(cx: &mut TestAppContext) {
    let cloudflare = stand_in();
    let mac = launch(cx, MAC, "Mac", Some(cloudflare.client()), Some(bundle(1)));
    set_up(cx, &mac, &cloudflare);
    let old = &bundle(1).sha256[..8];
    until_shown(&mut [cx], 0, &mac.page, &format!("version {old}, up to date"));

    // pile.app now carries a newer one.
    let newer = bundle(2);
    cx.update(|cx| cx.set_global(ServerBundleSource(Some(newer.clone()))));
    on_page(cx, &mac, |_, _, cx| cx.notify());
    let text = until_shown(&mut [cx], 0, &mac.page, "this pile has a newer one");
    assert!(text.contains(&format!("version {old}; this pile has a newer one, {}\nUpdate…", &newer.sha256[..8])), "{text}");
    on_page(cx, &mac, |page, _, cx| page.update_server(cx));
    let opened = cx.opened_url().expect("Cloudflare's page, in the browser");
    assert_eq!(scopes_asked(&opened), "account-settings.read workers-scripts.edit");
    browser_allows(&opened);
    let text = until_shown(&mut [cx], 0, &mac.page, "Updated: the server runs version");
    assert!(text.contains("Updated: the server runs version"), "{text}");
    let cloud = cloudflare.cloud.lock().unwrap();
    let update = cloud.uploads.last().unwrap();
    assert_eq!(binding(update, "PILE_BUNDLE").unwrap()["text"], newer.sha256.as_str());
    assert!(binding(update, "PILE_SETUP").is_none(), "the spent setup code isn't sent again");
    assert_eq!(binding(update, "BUCKET"), binding(&cloud.uploads[0], "BUCKET"), "bound to the bucket it was bound to");
    assert!(update.get("migrations").is_none(), "the doorbell's class is kept, not made again");
    assert_eq!(cloud.scripts.len(), 1, "the same Worker");
    drop(cloud);
    assert!(cloudflare.asked("POST /oauth2/revoke"));
    until_shown(&mut [cx], 0, &mac.page, &format!("version {}, up to date", &newer.sha256[..8]));
}

#[gpui_kit::test]
fn a_build_without_the_server_signs_in_for_a_bucket(cx: &mut TestAppContext) {
    let cloudflare = stand_in();
    let mac = launch(cx, MAC, "Mac", Some(cloudflare.client()), None);
    on_page(cx, &mac, |page, window, cx| page.sign_in(window, cx));
    let opened = cx.opened_url().unwrap();
    assert_eq!(scopes_asked(&opened), "account-settings.read workers-r2.write account-api-tokens.write");
    on_page(cx, &mac, |page, _, cx| page.cancel_sign_in(cx));
}

#[gpui_kit::test]
fn a_code_that_isnt_pile_s_is_refused_before_anything_is_asked(cx: &mut TestAppContext) {
    let laptop = launch(cx, LAPTOP, "Laptop", None, None);
    on_page(cx, &laptop, |page, window, cx| page.show_join(window, cx));
    cx.simulate_input(laptop.window, "pile:j1.not-a-code");
    cx.simulate_keystrokes(laptop.window, "enter");
    cx.run_until_parked();
    let text = shown(cx, &laptop.page);
    assert!(text.contains("That isn't a sync link"), "{text}");
    assert!(cx.update(|cx| pile::sync::connection(cx)).is_none());
}
