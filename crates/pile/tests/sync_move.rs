//! Settings → Move to pile's server, through real (headless) windows (`pile_sync::moving`,
//! `docs/research/migration.md`): a Mac that syncs straight to a bucket pile made on Cloudflare
//! moves onto pile's server put in front of that bucket (a stand-in for Cloudflare's OAuth and
//! API, which runs the native `pile-server` over the bucket's folder where Cloudflare would run
//! the Worker), with `pile check` before and after showing no difference in pages or histories
//! and nothing in the bucket rewritten; goes back and moves again; finishes, deleting only the
//! keys pile made for the bucket. A move that stops at a step leaves the Mac on its bucket and
//! takes the Worker back. Nothing reaches Cloudflare or the Keychain.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
use pile::settings_page::{CloudflareClient, ServerBundleSource, SettingsPage};
use pile::sync::Secrets;
use pile_core::PileDir;
use pile_sync::cloudflare::Cloudflare;
use pile_sync::connection::{Connection, Invite, Minted};
use pile_sync::moving::{self, Stage};
use pile_sync::server_bundle::ServerBundle;
use pile_sync::{FolderStore, Keys, Sync};
use serde_json::{Value, json};

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";
const BUCKET: &str = "pile-k3f9abcd";
const GRANTED: &str = "account-settings.read workers-r2.write workers-scripts.admin account-api-tokens.write";
const MAC_TOKEN: (&str, &str) = ("token-mac", "pile · Mac · 2026-10-20 · ab12");
const PHONE_TOKEN: (&str, &str) = ("token-phone", "pile · iPhone · 2026-10-21 · cd34");
const OTHER_TOKEN: (&str, &str) = ("token-other", "Someone's token for their website");

fn bundle() -> Arc<ServerBundle> {
    let js = "export default {} // the move\n";
    let file = format!("shim.js\tapplication/javascript+module\t{}\n{js}", js.len());
    Arc::new(ServerBundle::parse(file.as_bytes()).unwrap())
}

/// How the stand-in misbehaves, to stop a move at a step.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Fault {
    #[default]
    None,
    /// Uploading the Worker is refused (step 2).
    Upload,
    /// The Worker runs with another setup code than the one uploaded (step 3).
    Setup,
    /// The Worker runs over another folder holding a copy of the pile (step 4).
    Elsewhere,
}

/// What the stand-in for Cloudflare was asked and holds.
#[derive(Default)]
struct Cloud {
    asked: Vec<String>,
    scripts: Vec<String>,
    uploads: Vec<Value>,
    tokens: Vec<(String, String)>,
    running: Option<pile_server_native::Running>,
    fault: Fault,
}

struct StandIn {
    url: String,
    worker: String,
    cloud: Arc<Mutex<Cloud>>,
}

impl StandIn {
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

    fn asked(&self) -> Vec<String> {
        self.cloud.lock().unwrap().asked.clone()
    }

    fn token_names(&self) -> Vec<String> {
        self.cloud.lock().unwrap().tokens.iter().map(|(_, n)| n.clone()).collect()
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

fn metadata(body: &[u8]) -> Value {
    let text = String::from_utf8_lossy(body);
    let start = text.find("Content-Type: application/json\r\n\r\n").unwrap() + "Content-Type: application/json\r\n\r\n".len();
    let end = start + text[start..].find("\r\n--").unwrap();
    serde_json::from_str(&text[start..end]).unwrap()
}

fn binding<'a>(metadata: &'a Value, name: &str) -> Option<&'a Value> {
    metadata["bindings"].as_array()?.iter().find(|b| b["name"] == name)
}

/// Cloudflare's OAuth and API, as far as a move asks them; each uploaded Worker runs as the
/// native server over `folder` (the bucket's), or `elsewhere` for `Fault::Elsewhere`.
fn stand_in(folder: &Path, elsewhere: &Path, tokens: &[(&str, &str)]) -> StandIn {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let worker_addr = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let worker = format!("http://{worker_addr}");
    let cloud: Arc<Mutex<Cloud>> = Arc::default();
    cloud.lock().unwrap().tokens = tokens.iter().map(|(id, name)| (id.to_string(), name.to_string())).collect();
    let (kept, worker_url, folder, elsewhere) = (cloud.clone(), worker.clone(), folder.to_owned(), elsewhere.to_owned());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (method, target, body) = read_request(&mut stream);
            let mut cloud = kept.lock().unwrap();
            cloud.asked.push(format!("{method} {target}"));
            let path = target.split('?').next().unwrap_or("").to_owned();
            let ok = |result: Value| json!({ "success": true, "errors": [], "result": result, "result_info": { "total_pages": 1 } }).to_string();
            let refused = |message: &str| json!({ "success": false, "errors": [{ "code": 10021, "message": message }] }).to_string();
            let account = format!("/client/v4/accounts/{ACCOUNT}");
            let scripts = format!("{account}/workers/scripts/");
            let answer = match (method.as_str(), path.as_str()) {
                ("POST", "/oauth2/token") => json!({ "access_token": "oauth-token", "token_type": "bearer", "scope": GRANTED }).to_string(),
                ("POST", "/oauth2/revoke") => "{}".into(),
                ("GET", "/client/v4/accounts") => ok(json!([{ "id": ACCOUNT, "name": "Sahil's account" }])),
                ("GET", p) if p == format!("{account}/workers/subdomain") => ok(json!({ "subdomain": "someone" })),
                ("GET", p) if p == format!("{account}/workers/scripts") => ok(json!(cloud.scripts.iter().map(|s| json!({ "id": s })).collect::<Vec<_>>())),
                ("PUT", p) if p.starts_with(&scripts) && cloud.fault == Fault::Upload => refused("Uploaded script has errors"),
                ("PUT", p) if p.starts_with(&scripts) => {
                    let name = p.rsplit('/').next().unwrap().to_owned();
                    let meta = metadata(&body);
                    let mut setup_given = binding(&meta, "PILE_SETUP").map(|b| pile_server::registry::Setup::parse(b["text"].as_str().unwrap()).unwrap());
                    if cloud.fault == Fault::Setup
                        && let Some(setup) = &mut setup_given
                    {
                        setup.verifier = [9; 32];
                    }
                    let bundle = binding(&meta, "PILE_BUNDLE").and_then(|b| b["text"].as_str()).map(str::to_owned);
                    if let Some(old) = cloud.running.take() {
                        old.stop();
                    }
                    let over = if cloud.fault == Fault::Elsewhere { &elsewhere } else { &folder };
                    let options = pile_server_native::Options { url: Some(worker_url.clone()), setup_given, bundle, ..Default::default() };
                    cloud.running = Some(pile_server_native::Running::spawn(&worker_addr, pile_server_native::Folder::new(over), options).unwrap());
                    if !cloud.scripts.contains(&name) {
                        cloud.scripts.push(name);
                    }
                    cloud.uploads.push(meta);
                    ok(json!({}))
                }
                ("POST", p) if p.starts_with(&scripts) && p.ends_with("/subdomain") => ok(json!({ "enabled": true })),
                ("DELETE", p) if p.starts_with(&scripts) => {
                    let name = p.rsplit('/').next().unwrap().to_owned();
                    cloud.scripts.retain(|s| *s != name);
                    if let Some(old) = cloud.running.take() {
                        old.stop();
                    }
                    ok(json!({}))
                }
                ("GET", p) if p == format!("{account}/tokens") => {
                    ok(json!(cloud.tokens.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>()))
                }
                ("DELETE", p) if p.starts_with(&format!("{account}/tokens/")) => {
                    let id = p.rsplit('/').next().unwrap().to_owned();
                    cloud.tokens.retain(|(t, _)| *t != id);
                    ok(json!({ "id": id }))
                }
                _ => json!({ "success": false, "errors": [{ "code": 7003, "message": "No route" }] }).to_string(),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    StandIn { url, worker, cloud }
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

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().unwrap().is_dir() {
            out.extend(files(&entry.path()));
        } else {
            out.push(entry.path());
        }
    }
    out
}

/// Every object in the bucket's folder (the native server's own dot files aside).
fn objects(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    files(dir)
        .into_iter()
        .map(|p| p.strip_prefix(dir).unwrap().to_owned())
        .filter(|p| !p.to_string_lossy().starts_with('.'))
        .map(|p| (p.clone(), std::fs::read(dir.join(&p)).unwrap()))
        .collect()
}

fn write(pile: &PileDir, rel: &str, text: &str) {
    let now = pile_core::time::now();
    let (mut doc, _) = pile_core::Doc::open(pile.root().join(rel), pile, &now).unwrap();
    doc.update(text, pile_core::Src::Key, &now, &now).unwrap();
    doc.close(&now).unwrap();
}

/// A Mac's pile that synced straight to the bucket a few times, and its connection: a bucket
/// pile made on Cloudflare (its own token, one for an iPhone it added that never joined).
struct OnBucket {
    _dirs: (tempfile::TempDir, tempfile::TempDir, tempfile::TempDir),
    pile: PileDir,
    bucket: PathBuf,
    elsewhere: PathBuf,
    connection: Connection,
}

fn on_bucket() -> OnBucket {
    let (pile_dir, bucket_dir, elsewhere_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let pile = PileDir::new(pile_dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let bucket = bucket_dir.path().canonicalize().unwrap();
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    for i in 0..8 {
        write(&pile, &format!("notes/{i}.md"), &format!("note {i}\n"));
    }
    for round in 0..3 {
        write(&pile, "days/2026-10-18.md", &format!("round {round}\n"));
        Sync::new(&pile, &FolderStore::new(&bucket), &keys, "Mac").run(&pile_core::time::now()).unwrap();
    }
    // Another folder holding a copy of the pile: the same pile, not this bucket.
    let elsewhere = elsewhere_dir.path().canonicalize().unwrap();
    for (name, bytes) in objects(&bucket) {
        let path = elsewhere.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let mut connection = Connection::folder(&format!("file://{}", bucket.display())).unwrap().with_master(&master);
    connection.bucket = BUCKET.into();
    connection.key_id = MAC_TOKEN.0.into();
    connection.minted = Some(Minted { account: ACCOUNT.into(), name: MAC_TOKEN.1.into() });
    connection.invites = vec![Invite { token: PHONE_TOKEN.0.into(), name: PHONE_TOKEN.1.into(), device: "iPhone".into() }];
    OnBucket { _dirs: (pile_dir, bucket_dir, elsewhere_dir), pile, bucket, elsewhere, connection }
}

struct Mac {
    window: AnyWindowHandle,
    page: Entity<SettingsPage>,
}

fn launch(cx: &mut TestAppContext, at: &OnBucket, client: Cloudflare) -> Mac {
    cx.executor().allow_parking();
    let secrets = pile::sync::InMemory::default();
    secrets.save(&at.connection).unwrap();
    let pile = at.pile.clone();
    cx.update(|cx| {
        pile::init(cx);
        cx.set_global(CloudflareClient(Some(client)));
        cx.set_global(ServerBundleSource(Some(bundle())));
        pile::windows::init(pile, cx);
        pile::sync::init(Some("Mac".into()), Arc::new(secrets), cx);
    });
    let main = cx.update(pile::windows::open_main);
    cx.run_until_parked();
    cx.simulate_keystrokes(main.window, "cmd-,");
    cx.run_until_parked();
    let (window, page) = cx.update(|cx| pile::settings_page::window(cx)).expect("Settings is open");
    Mac { window, page }
}

fn on_page(cx: &mut TestAppContext, mac: &Mac, f: impl FnOnce(&mut SettingsPage, &mut gpui_kit::Window, &mut gpui_kit::Context<SettingsPage>)) {
    cx.update_window(mac.window, |_, window, cx| mac.page.update(cx, |page, cx| f(page, window, cx))).unwrap();
}

fn shown(cx: &mut TestAppContext, mac: &Mac) -> String {
    cx.update(|cx| mac.page.read(cx).visible_text(cx))
}

/// Steps the app along until the page shows `text`, for up to 30 s.
fn until_shown(cx: &mut TestAppContext, mac: &Mac, text: &str) -> String {
    let mut last = String::new();
    for _ in 0..3000 {
        cx.run_until_parked();
        last = shown(cx, mac);
        if last.contains(text) {
            return last;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never showed {text:?}: {last}");
}

fn connection(cx: &mut TestAppContext) -> Connection {
    cx.update(|cx| pile::sync::connection(cx)).unwrap()
}

/// What `pile check` says of the pile now.
fn check(pile: &PileDir) -> pile::check::Fingerprint {
    pile::check::fingerprint(pile.root(), Some(MAC))
}

/// Move… in Settings, through the browser's consent, until the move ends saying `ends`.
fn move_in_settings(cx: &mut TestAppContext, mac: &Mac, ends: &str) -> String {
    on_page(cx, mac, |page, _, cx| page.start_move(cx));
    let opened = cx.opened_url().expect("Cloudflare's page, in the browser");
    assert_eq!(scopes_asked(&opened), "account-settings.read workers-scripts.admin", "nothing of R2, nothing of tokens");
    let text = shown(cx, mac);
    assert!(text.contains("Manage Workers (Workers Admin), to create pile's server in your account, in front of this bucket"), "{text}");
    browser_allows(&opened);
    until_shown(cx, mac, ends)
}

#[gpui_kit::test]
fn a_mac_on_a_bucket_moves_onto_pile_s_server_in_settings_goes_back_moves_again_and_finishes(cx: &mut TestAppContext) {
    let at = on_bucket();
    let cloudflare = stand_in(&at.bucket, &at.elsewhere, &[OTHER_TOKEN, MAC_TOKEN, PHONE_TOKEN]);
    let mac = launch(cx, &at, cloudflare.client());
    let text = until_shown(cx, &mac, "Move to pile's server");
    assert!(text.contains("Nothing in the bucket is changed, nothing is sent again, and you can go back until you finish.\nMove…"), "{text}");
    // As it is when the move starts: the app opened today's page, and may have synced it.
    let settled = |cx: &mut TestAppContext| !cx.update(|cx| pile::sync::status(cx)).running;
    for _ in 0..100 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(settled(cx));
    let before = check(&at.pile);
    let bucket_before = objects(&at.bucket);

    // The move, each step shown with how it went.
    let text = move_in_settings(cx, &mac, "Moved: this device syncs through pile's server.");
    for line in [
        "1. Check the bucket holds this pile, and this device's key opens it — ",
        "2. Put pile's server in front of the bucket — Pile's server is up at",
        &format!("in front of {BUCKET} as it is"),
        "3. Add this device to pile's server, with the key it has — This device is ",
        "4. Check the server shows the same pile, and writes to that same bucket — The same pile, and what it writes lands in the bucket",
        "5. Sync through the server from now on (the bucket's key is kept, for going back) — ",
        "6. Sync once through the server — Nothing needed sending: the bucket had everything already",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(text.contains("Moving to pile's server\nThis device syncs through pile's server. The bucket's key still works"), "{text}");
    assert!(text.contains("Go back to the bucket\nFinish the move…"), "{text}");
    let moved = connection(cx);
    assert_eq!(moving::stage(&moved), Stage::Moved);
    assert_eq!(moved.key, at.connection.key, "the pile's key, as it was");
    let server = moved.server.as_ref().unwrap();
    assert_eq!((server.bucket.as_deref(), server.account.as_deref()), (Some(BUCKET), Some(ACCOUNT)), "for the recovery kit");
    assert!(server.worker.as_ref().is_some_and(|w| w.starts_with("pile-") && w != BUCKET));

    // What Cloudflare was asked: no bucket made or locked; the Worker bound to the bucket.
    let asked = cloudflare.asked();
    assert!(!asked.iter().any(|a| a.contains("/r2/")), "{asked:?}");
    assert!(cloudflare.asked().contains(&"POST /oauth2/revoke".to_owned()), "the sign-in let go");
    assert_eq!(binding(&cloudflare.cloud.lock().unwrap().uploads[0], "BUCKET").unwrap()["bucket_name"], BUCKET);

    // `pile check`: no difference in pages or histories; the bucket: nothing went or changed,
    // only the server's notes are new.
    let after = check(&at.pile);
    let differences = pile::check::compare(&before, &after);
    assert!(differences.data.is_empty(), "{:?}", differences.data);
    let bucket_after = objects(&at.bucket);
    for (name, bytes) in &bucket_before {
        assert_eq!(bucket_after.get(name), Some(bytes), "{name:?} went or changed");
    }
    let new: Vec<String> = bucket_after.keys().filter(|n| !bucket_before.contains_key(*n)).map(|n| n.to_string_lossy().into_owned()).collect();
    assert!(new.iter().all(|n| n.starts_with("s/")), "{new:?}");

    // Go back: the bucket connection in place, its key still working.
    on_page(cx, &mac, |page, _, cx| page.go_back(cx));
    let text = until_shown(cx, &mac, "Back: this device syncs straight to the bucket again");
    assert!(text.contains("Back on the bucket\nThis device syncs straight to the bucket again. pile's server is kept, so moving again is one step.\nMove again"), "{text}");
    let back = connection(cx);
    assert_eq!(moving::stage(&back), Stage::Back);
    assert!(back.same_place(&at.connection));
    for _ in 0..1000 {
        cx.run_until_parked();
        if matches!(cx.update(|cx| pile::sync::status(cx)).last, Some(Ok(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(cx.update(|cx| pile::sync::status(cx)).last, Some(Ok(_))), "it syncs through the bucket again");

    // Move again: onto the server kept, nothing asked of Cloudflare.
    let asked_before = cloudflare.asked().len();
    on_page(cx, &mac, |page, _, cx| page.move_again(cx));
    let text = until_shown(cx, &mac, "Moved: this device syncs through pile's server.");
    assert!(text.contains("2. Put pile's server in front of the bucket — Not needed: the server this device moved to before"), "{text}");
    assert_eq!(cloudflare.asked().len(), asked_before, "no Cloudflare for moving again");
    assert_eq!(connection(cx).server, moved.server);

    // Finish: what it deletes, listed and asked; then only pile's keys for the bucket go, the
    // Mac's own last.
    on_page(cx, &mac, |page, _, cx| page.check_finish(cx));
    let text = until_shown(cx, &mac, "Finishing deletes these keys");
    for line in [
        format!("Every device is on pile's server. Finishing deletes these keys to {}, which pile made:", at.bucket.display()),
        format!("{} — for iPhone, which this device added", PHONE_TOKEN.1),
        format!("{} — this device's (Mac)", MAC_TOKEN.1),
        "Nothing else in your Cloudflare account is touched. After this, going back to the bucket takes a new key.\nDelete these keys\nCancel".to_owned(),
    ] {
        assert!(text.contains(&line), "{line}: {text}");
    }
    on_page(cx, &mac, |page, _, cx| page.finish_move(cx));
    let opened = cx.opened_url().expect("Cloudflare's page, in the browser");
    assert_eq!(scopes_asked(&opened), "account-api-tokens.write", "deleting the keys only");
    browser_allows(&opened);
    let text = until_shown(cx, &mac, "Finished: 2 old keys deleted.");
    assert!(!text.contains("Go back to the bucket"), "nothing to go back to: {text}");
    assert_eq!(cloudflare.token_names(), [OTHER_TOKEN.1], "only pile's keys for the bucket went");
    let deletes: Vec<String> = cloudflare.asked().into_iter().filter(|a| a.starts_with("DELETE") && a.contains("/tokens/")).collect();
    assert!(deletes.last().is_some_and(|d| d.ends_with(MAC_TOKEN.0)), "the Mac's own last: {deletes:?}");
    let finished = connection(cx);
    assert_eq!(moving::stage(&finished), Stage::Server);
    assert!(finished.endpoint.is_empty() && finished.secret.is_empty(), "no bucket key on this device");
    let differences = pile::check::compare(&before, &check(&at.pile));
    assert!(differences.data.is_empty(), "{:?}", differences.data);
}

#[gpui_kit::test]
fn a_move_that_stops_at_a_step_leaves_the_mac_on_its_bucket_and_takes_the_worker_back(cx: &mut TestAppContext) {
    let at = on_bucket();
    let cloudflare = stand_in(&at.bucket, &at.elsewhere, &[MAC_TOKEN]);
    let bucket_before = objects(&at.bucket);
    let mac = launch(cx, &at, cloudflare.client());
    until_shown(cx, &mac, "Move to pile's server");

    for (fault, step, why) in [
        (Fault::Upload, "2. Put pile's server in front of the bucket — Stopped: ", "Uploaded script has errors"),
        (Fault::Setup, "3. Add this device to pile's server, with the key it has — Stopped: ", "pile's server was taken back; the bucket is as it was."),
        (Fault::Elsewhere, "4. Check the server shows the same pile, and writes to that same bucket — Stopped: ", "isn't in front of"),
    ] {
        cloudflare.cloud.lock().unwrap().fault = fault;
        let deletes_before = cloudflare.asked().iter().filter(|a| a.starts_with("DELETE") && a.contains("/workers/scripts/")).count();
        let text = move_in_settings(cx, &mac, "Not moved:");
        assert!(text.contains(step) && text.contains(why), "{step} {why}: {text}");
        let kept = connection(cx);
        assert_eq!(moving::stage(&kept), Stage::Bucket, "still on the bucket");
        assert_eq!(kept, at.connection, "its connection as it was");
        let deletes = cloudflare.asked().iter().filter(|a| a.starts_with("DELETE") && a.contains("/workers/scripts/")).count();
        assert_eq!(deletes, deletes_before + 1, "the Worker taken back");
        assert!(cloudflare.cloud.lock().unwrap().scripts.is_empty());
        assert!(!cloudflare.asked().iter().any(|a| a.contains("/r2/")), "the bucket never touched through Cloudflare");
    }
    let bucket_after = objects(&at.bucket);
    for (name, bytes) in &bucket_before {
        assert_eq!(bucket_after.get(name), Some(bytes), "{name:?} went or changed");
    }

    // A code that isn't one: said, and nothing happens.
    on_page(cx, &mac, |page, window, cx| page.show_move_code(window, cx));
    let text = until_shown(cx, &mac, "Setup code");
    assert!(text.contains("The setup code of pile's server in front of this bucket"), "{text}");
    cx.simulate_input(mac.window, "pile:j1.not-a-code");
    on_page(cx, &mac, |page, window, cx| page.move_with_code(window, cx));
    until_shown(cx, &mac, "That isn't a code from pile's server or from one of your devices.");
    assert_eq!(connection(cx), at.connection);
}
