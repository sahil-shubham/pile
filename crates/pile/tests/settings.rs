//! Settings, through a real (headless) window: ⌘, opens it on the Mac and Esc closes it; joining
//! another device's sync with its link brings that device's pages; the agent's model and key are
//! kept and the model flagged when no zero-retention provider runs it, the flag following what's
//! typed; a key is reported kept only once the keychain has it, and a relaunch reads it back; on
//! a phone it's a sheet over the page. Sync goes through a folder standing in for the bucket, and
//! the connection and key are kept in memory (never the Keychain). Someone new reads what
//! Cloudflare and R2 are before signing in, and where the agent's key is made, both links, and
//! where the pages are.

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, Modifiers, TestAppContext, VisualTestContext};
use pile::agent::MemoryCredentials;
use pile::settings::Settings;
use pile::settings_page::SettingsPage;
use pile_agent::endpoint::OPENROUTER;
use pile_core::{Doc, PileDir, Src};
use pile_sync::connection::Connection;
use pile_sync::{FolderStore, Keys, Sync};

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const PHONE: &str = "01JA0000000000000000000001";

/// Which models keep nothing, as OpenRouter lists them, cut down.
const ZDR: &str = r#"{"data": [
    {"model_id": "z-ai/glm-5.3-flash", "supported_parameters": ["tools", "temperature"]},
    {"model_id": "some/chat-only", "supported_parameters": ["temperature"]}
]}"#;

fn launch(
    cx: &mut TestAppContext,
    pile: &PileDir,
    touch: bool,
) -> (AnyWindowHandle, Entity<pile::pad::Pad>) {
    cx.update(|cx| {
        pile::init(cx);
        if touch {
            pile::touch::enable(cx);
        }
        pile::agent::set_retention(
            pile_agent::zdr::ZeroRetention::parse(ZDR.as_bytes()).unwrap(),
            cx,
        );
    });
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::sync::init(
            Some("Mac".into()),
            Arc::new(pile::sync::InMemory::default()),
            cx,
        );
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    (main.window, main.pad)
}

fn settings(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<SettingsPage>) {
    cx.update(|cx| pile::settings_page::window(cx))
        .expect("Settings is open")
}

fn text_of(cx: &mut TestAppContext, window: AnyWindowHandle) -> String {
    let _ = window;
    cx.update(|cx| {
        let (_, page) = pile::settings_page::window(cx).unwrap();
        page.read(cx).visible_text(cx)
    })
}

fn settings_page_key_field(cx: &mut gpui_kit::App) -> String {
    let (_, page) = pile::settings_page::window(cx).unwrap();
    page.read(cx).key_field(cx)
}

/// Runs `f` on the open Settings page, then its work.
fn on_page(
    cx: &mut TestAppContext,
    f: impl FnOnce(&mut SettingsPage, &mut gpui_kit::Window, &mut gpui_kit::Context<SettingsPage>),
) {
    let (window, page) = settings(cx);
    cx.update_window(window, |_, window, cx| {
        page.update(cx, |page, cx| f(page, window, cx))
    })
    .unwrap();
    cx.run_until_parked();
}

/// The phone: its own pile, writer and page, published to `bucket`.
fn phone_publishes(bucket: &Path, key: &[u8; 32]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap(), PHONE);
    pile.ensure().unwrap();
    let now = pile_core::time::now();
    let path = pile.root().join("from-the-phone.md");
    let (mut doc, _) = Doc::open(path, &pile, &now).unwrap();
    doc.update("Written on the phone.\n", Src::Key, &now, &now)
        .unwrap();
    doc.close(&now).unwrap();
    let store = FolderStore::new(bucket);
    Sync::new(&pile, &store, &Keys::new(key), "iPhone")
        .run(&now)
        .unwrap();
    dir
}

#[gpui_kit::test]
fn joining_with_a_link_brings_the_other_devices_pages(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let bucket = tempfile::tempdir().unwrap();
    let key = [5u8; 32];
    let _phone = phone_publishes(bucket.path(), &key);
    let link = Connection {
        endpoint: format!("file://{}", bucket.path().display()),
        key: key.iter().map(|b| format!("{b:02x}")).collect(),
        ..Connection::default()
    }
    .link();

    let (main, _) = launch(cx, &pile, false);
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, _) = settings(cx);
    assert!(text_of(cx, window).contains("Join from another device"));

    // A wrong link says so and keeps nothing (Join from another device puts the link field
    // first).
    on_page(cx, |page, window, cx| page.show_join(window, cx));
    cx.simulate_input(window, "not a link");
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    assert!(text_of(cx, window).contains("That isn't a sync link"));
    assert_eq!(cx.update(|cx| pile::sync::status(cx)).place, None);

    // The phone's link: joined, synced, and its page is here.
    cx.simulate_keystrokes(window, "cmd-a");
    cx.simulate_input(window, &link);
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    let status = cx.update(|cx| pile::sync::status(cx));
    assert_eq!(
        status.place.as_deref(),
        Some(bucket.path().to_str().unwrap())
    );
    assert!(matches!(status.last, Some(Ok(_))), "{status:?}");
    assert_eq!(
        fs::read_to_string(pile.root().join("from-the-phone.md")).unwrap(),
        "Written on the phone.\n"
    );
    let shown = text_of(cx, window);
    assert!(
        shown.contains("Sync now") && shown.contains("Synced just now"),
        "{shown}"
    );
    // What the bucket holds, measured after the sync: a folder isn't Cloudflare's.
    let held = pile_sync::usage(&FolderStore::new(bucket.path())).unwrap();
    assert!(held.bytes > 0);
    assert_eq!(
        cx.update(|cx| pile::sync::usage(cx)),
        Some(held),
        "measured once synced"
    );
    let using = shown.lines().find(|l| l.starts_with("Using ")).expect(&shown);
    assert!(!using.contains("Cloudflare"), "{using}");
    assert_eq!(
        cx.update(|cx| pile::sync::link(cx)).as_deref(),
        Some(link.as_str()),
        "the link to pass on"
    );

    // Esc closes it; ⌘, opens it again, still connected.
    cx.simulate_keystrokes(window, "escape");
    cx.run_until_parked();
    assert!(cx.update(|cx| pile::settings_page::window(cx)).is_none());
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, _) = settings(cx);
    assert!(text_of(cx, window).contains("Sync now"));
}

#[gpui_kit::test]
fn the_agents_model_and_key_are_kept_and_a_model_without_zero_retention_flagged(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let (main, _) = launch(cx, &pile, false);
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, _) = settings(cx);
    // No key yet: the agent's fields show; the first is the model (nothing else on the page
    // has a field until a way to sync is chosen).
    cx.simulate_keystrokes(window, "tab cmd-a");
    cx.simulate_input(window, "some/chat-only");
    cx.run_until_parked();
    assert!(text_of(cx, window).contains("none with tools"));
    cx.simulate_keystrokes(window, "cmd-a");
    cx.simulate_input(window, "nobody/keeps-this");
    cx.run_until_parked();
    assert!(text_of(cx, window).contains("No zero-retention provider runs it"));
    cx.simulate_keystrokes(window, "cmd-a");
    cx.simulate_input(window, "z-ai/glm-5.3-flash");
    cx.run_until_parked();
    assert!(text_of(cx, window).contains("A zero-retention provider runs it"));

    // Saved without a key: kept, and it says threads need one.
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    assert_eq!(
        Settings::load(&pile).agent.unwrap().model,
        "z-ai/glm-5.3-flash"
    );
    assert!(text_of(cx, window).contains("Threads need a key"));

    // A key: to the keychain, and the field doesn't keep it.
    cx.simulate_keystrokes(window, "tab");
    cx.simulate_input(window, "sk-or-test");
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    let endpoint = cx.update(|cx| pile::agent::endpoint(cx)).unwrap();
    assert_eq!(
        (endpoint.model.as_str(), endpoint.key.as_deref()),
        ("z-ai/glm-5.3-flash", Some("sk-or-test"))
    );
    assert!(text_of(cx, window).contains("Saved."));
    let field = cx.update(settings_page_key_field);
    assert_eq!(field, "", "the field doesn't keep the key");
}

/// `docs/research/onboarding.md` §1.2 rows 6-8 and §7.2: before signing in, someone new to
/// Cloudflare reads what it is, that it's free and what R2 is, with a link; the agent's setup,
/// left with Esc, is here for later, where its key is made a link and the question asked before
/// said to wait; and the pages' folder is named.
#[gpui_kit::test]
fn settings_says_what_cloudflare_is_and_links_to_where_keys_are_made(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let (main, _) = launch(cx, &pile, false);
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, _) = settings(cx);
    let text = text_of(cx, window);
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} in {text}"));
    assert!(at("Sign in with Cloudflare") < at("New to Cloudflare?"));
    for said in ["a free account is enough", "R2, Cloudflare's file storage", "free up to 10 GB", "asks for a card"] {
        at(said);
    }
    at("Threads need an OpenRouter key, from openrouter.ai/keys.");
    at("A question asked before waits in its note: ⌘↩ there sends it.");
    at(&format!("Pages\nMarkdown files in a folder of your own.\n{}", pile.root().display()));

    let click = |cx: &mut TestAppContext, selector: &'static str| {
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let mut visual = VisualTestContext::from_window(window, cx);
        let link = visual
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        visual.simulate_click(link.center(), Modifiers::none());
        cx.run_until_parked();
        cx.opened_url()
    };
    assert_eq!(click(cx, "cf-free").as_deref(), Some("https://developers.cloudflare.com/r2/pricing/"));
    assert_eq!(click(cx, "agent-keys").as_deref(), Some(pile::agent::KEYS_URL));
}

#[gpui_kit::test]
fn on_a_phone_settings_is_a_sheet_over_the_page(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let (main, pad) = launch(cx, &pile, true);
    cx.dispatch_action(main, pile::settings_page::OpenSettings);
    cx.run_until_parked();
    assert!(
        cx.update(|cx| pile::settings_page::window(cx)).is_none(),
        "no second window"
    );
    let page = cx
        .update(|cx| pad.read(cx).settings_page())
        .expect("the sheet is up");
    let shown = cx.update(|cx| page.read(cx).visible_text(cx));
    assert!(shown.contains("Sync") && shown.contains("Agent"));
    assert!(
        !shown.contains("Vim keys") && !shown.contains("Backup") && !shown.contains("Snapshots"),
        "Mac-only sections stay off the phone"
    );
    cx.simulate_keystrokes(main, "escape");
    cx.run_until_parked();
    assert!(cx.update(|cx| pad.read(cx).settings_page()).is_none());
}

#[gpui_kit::test]
fn the_models_verdict_follows_each_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let (main, _) = launch(cx, &pile, false);
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, page) = settings(cx);
    cx.simulate_keystrokes(window, "tab");
    // The page draws again only when it's told to: count each time it is.
    let told = Rc::new(Cell::new(0));
    cx.update(|cx| {
        let told = told.clone();
        cx.observe(&page, move |_, _| told.set(told.get() + 1))
            .detach();
    });
    for (model, verdict) in [
        ("z-ai/glm-5.3-flash", "A zero-retention provider runs it"),
        ("some/chat-only", "none with tools"),
        ("nobody/keeps-this", "No zero-retention provider runs it"),
    ] {
        let before = told.get();
        cx.simulate_keystrokes(window, "cmd-a");
        cx.simulate_input(window, model);
        assert!(
            told.get() > before,
            "{model}: the page wasn't told to draw again"
        );
        assert!(text_of(cx, window).contains(verdict), "{model}");
    }
}

fn credentials(cx: &mut TestAppContext) -> Rc<MemoryCredentials> {
    let credentials = Rc::new(MemoryCredentials::default());
    let kept = credentials.clone();
    cx.update(|cx| pile::agent::use_credentials(kept, cx));
    credentials
}

fn kept_key(credentials: &MemoryCredentials) -> Option<String> {
    credentials
        .kept(OPENROUTER)
        .map(|k| String::from_utf8(k).unwrap())
}

fn key_in_use(cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| pile::agent::endpoint(cx))
        .and_then(|e| e.key)
}

/// pile starting again on `pile`: the endpoint from its settings, the key from the keychain.
fn relaunch(cx: &mut TestAppContext, pile: &PileDir) {
    cx.update(|cx| pile::agent::init(pile, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_key_is_saved_only_once_the_keychain_has_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let keychain = credentials(cx);
    let (main, _) = launch(cx, &pile, false);
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, page) = settings(cx);
    cx.simulate_keystrokes(window, "tab cmd-a");
    cx.simulate_input(window, "z-ai/glm-5.3-flash");
    cx.simulate_keystrokes(window, "tab");
    cx.simulate_input(window, "sk-one");
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    assert!(text_of(cx, window).contains("Saved."));
    assert_eq!(kept_key(&keychain).as_deref(), Some("sk-one"));
    assert_eq!(key_in_use(cx).as_deref(), Some("sk-one"));
    let shown = text_of(cx, window);
    assert!(
        shown.contains("OpenRouter · z-ai/glm-5.3-flash") && shown.contains("Change"),
        "kept: the agent is one row again: {shown}"
    );

    // The keychain refuses the next key (Change, then the key field): the one kept stays in
    // use, and the page says why.
    *keychain.fail.borrow_mut() = Some("the device is locked".into());
    on_page(cx, |page, window, cx| page.change_agent(window, cx));
    cx.simulate_keystrokes(window, "tab");
    cx.simulate_input(window, "sk-two");
    cx.simulate_keystrokes(window, "enter");
    cx.run_until_parked();
    let shown = text_of(cx, window);
    assert!(
        shown.contains("Couldn't keep the key in your keychain: the device is locked")
            && !shown.contains("Saved."),
        "{shown}"
    );
    assert_eq!(key_in_use(cx).as_deref(), Some("sk-one"));
    assert_eq!(kept_key(&keychain).as_deref(), Some("sk-one"));
    assert_eq!(
        cx.update(settings_page_key_field),
        "sk-two",
        "the field keeps it, to try again"
    );

    // Nor will it let the key go: it's still in use, and still there after a relaunch.
    let remove = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            page.update(cx, |page, cx| page.remove_key(window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    };
    remove(cx);
    let shown = text_of(cx, window);
    assert!(
        shown.contains("Couldn't remove the key from your keychain: the device is locked")
            && !shown.contains("Key removed"),
        "{shown}"
    );
    assert_eq!(key_in_use(cx).as_deref(), Some("sk-one"));
    *keychain.fail.borrow_mut() = None;
    relaunch(cx, &pile);
    assert_eq!(key_in_use(cx).as_deref(), Some("sk-one"), "read back");

    // Once the keychain lets it go, it's gone after a relaunch too.
    remove(cx);
    assert!(text_of(cx, window).contains("Key removed"));
    assert_eq!(key_in_use(cx), None);
    relaunch(cx, &pile);
    assert_eq!(key_in_use(cx), None);
    assert_eq!(
        Settings::load(&pile).agent.unwrap().model,
        "z-ai/glm-5.3-flash",
        "the model stays"
    );
}

/// A server on this Mac named in `.pile/settings.json` (a proxy to the cloud, perhaps: a sign-in
/// gateway on 127.0.0.1:4000): Settings says where threads go as far as pile knows, never that
/// they go to OpenRouter or stay on this Mac.
#[gpui_kit::test]
fn settings_promise_nothing_for_a_server_on_this_mac(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    Settings {
        agent: Some(pile::settings::AgentSettings {
            base_url: "http://127.0.0.1:4000/v1".into(),
            model: "claude-sonnet".into(),
        }),
        ..Default::default()
    }
    .save(&pile)
    .unwrap();
    let _keychain = credentials(cx);
    let (main, _) = launch(cx, &pile, false);
    cx.simulate_keystrokes(main, "cmd-,");
    cx.run_until_parked();
    let (window, _) = settings(cx);
    let shown = text_of(cx, window);
    assert!(
        shown.contains(
            "Threads go to a program on this Mac at 127.0.0.1:4000; pile can't tell where it \
             sends your words"
        ),
        "{shown}"
    );
    assert!(!shown.contains("Threads go to OpenRouter"), "{shown}");
    assert!(!shown.to_lowercase().contains("never leaves"), "{shown}");
}
