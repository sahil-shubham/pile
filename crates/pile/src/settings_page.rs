//! Settings: sync with your other devices, the agent's model and key, and on the Mac the editor's
//! keys and backups. One view on both: its own window on the Mac (⌘, or pile → Settings…), a
//! sheet over the page on the iPhone (Settings at the bottom of the panel). Everything applies
//! as soon as it's set; nothing waits for a Save of the whole page.
//!
//! A device that doesn't sync yet has three ways in, in this order: signing in with Cloudflare
//! (pile makes the bucket and this device's key: `pile_sync::cloudflare`), joining another
//! device with its link, or any S3-compatible bucket made by hand, tested before it's kept.
//!
//! A device that syncs lists the devices on the bucket (`pile_sync::devices`). On a bucket pile
//! made with Cloudflare, the Mac adds a device by asking Cloudflare in the browser for a key
//! for that device alone, whose one-time link it copies, and removes one by asking again to
//! delete its key; nothing that could make or delete keys is kept between those moments. A
//! bucket entered by hand has one key, which its link carries, and the page says so.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, Global, Hsla, IntoElement, MouseButton, Render, ScrollHandle,
    SharedString, Subscription, Window, WindowBounds, WindowOptions, div, px, size,
};
use pile_agent::zdr::Verdict;
use pile_core::PileDir;
use pile_sync::cloudflare::{self, Account, Bucket, Cloudflare, Failure, Session, SignIn};
use pile_sync::connection::{self, Capability, CheckFailed, Connection};
use pile_sync::devices::{Device, Key};

use crate::settings::Settings;
use crate::style::Style;
use crate::{IndentItem, NewLine, OutdentItem, agent, backup, sync, touch, windows};

/// The page's key context.
pub const CONTEXT: &str = "Settings";

gpui_kit::actions!(
    pile,
    [
        /// ⌘, (pile → Settings…): the Settings window on the Mac, the sheet on the iPhone.
        OpenSettings,
        /// Esc in Settings: closes it.
        CloseSettings,
    ]
);

pub enum SettingsEvent {
    Close,
}

/// Opens Settings: on a phone over the page in front, on the Mac in its window (brought forward
/// if it's open).
pub fn open(cx: &mut App) {
    if touch::enabled(cx) {
        // Asked from outside a page (the page handles it itself): once that window is free.
        let Some(front) = windows::pads(cx).into_iter().next() else {
            return;
        };
        cx.defer(move |cx| {
            front.update(cx, |pad, window, cx| pad.open_settings(window, cx));
        });
        return;
    }
    if let Some((window, _)) = window(cx)
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let pile = windows::pile(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(size(px(560.), px(760.)), cx)),
        titlebar: Some(windows::titlebar_options("Settings", cx)),
        focus: true,
        ..Default::default()
    };
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| SettingsPage::new(pile, window, cx))
    }) {
        Ok((window, page)) => {
            cx.subscribe(&page, move |_, _: &SettingsEvent, cx| {
                // Asked from inside the window (Done, Esc): closed once it's free.
                cx.defer(move |cx| {
                    window
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                });
            })
            .detach();
            cx.set_global(SettingsWindow(window, page.downgrade()));
        }
        Err(error) => eprintln!("pile: couldn't open Settings: {error}"),
    }
}

struct SettingsWindow(
    gpui_kit::AnyWindowHandle,
    gpui_kit::WeakEntity<SettingsPage>,
);
impl gpui_kit::Global for SettingsWindow {}

/// The Settings window on the Mac and its page, while it's open.
pub fn window(cx: &App) -> Option<(gpui_kit::AnyWindowHandle, Entity<SettingsPage>)> {
    let open = cx.try_global::<SettingsWindow>()?;
    let page = open.1.upgrade()?;
    cx.windows().contains(&open.0).then_some((open.0, page))
}

/// The Cloudflare OAuth client Settings signs in with, when set: a test's stand-in, or none.
/// Unset, it's this build's (`Cloudflare::configured`).
pub struct CloudflareClient(pub Option<Cloudflare>);
impl Global for CloudflareClient {}

fn cloudflare_client(cx: &App) -> Option<Cloudflare> {
    match cx.try_global::<CloudflareClient>() {
        Some(client) => client.0.clone(),
        None => Cloudflare::configured(),
    }
}

/// How long Settings waits for the browser to come back from Cloudflare.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// What the page last heard from a check it started.
#[derive(Clone)]
enum Note {
    Busy(SharedString),
    Done(SharedString),
    Problem(SharedString),
}

/// Which part of Sync a note is about: it shows under that part.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Cloudflare,
    Link,
    S3,
    Connected,
    Devices,
}

/// Asking Cloudflare to add or remove a device, as far as it's got.
enum Asking {
    Idle,
    /// Cloudflare's page is open in the browser; setting this stops waiting for it.
    Waiting(Arc<AtomicBool>),
    /// Allowed: making or deleting the key.
    Working,
}

/// Signing in with Cloudflare, as far as it's got.
enum Signing {
    Idle,
    /// Cloudflare's page is open in the browser; setting this stops waiting for it.
    Waiting(Arc<AtomicBool>),
    /// Signed in: which account and which bucket.
    Choosing(Choice),
    /// Making the bucket and this device's key, then checking it.
    Making,
}

struct Choice {
    session: Arc<Session>,
    accounts: Vec<Account>,
    account: usize,
    /// The account's buckets, once listed.
    buckets: Option<Vec<String>>,
    bucket: Bucket,
}

/// Where an S3-compatible bucket is: presets fill the endpoint and region, and say what that
/// provider needs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    R2,
    Aws,
    B2,
    Wasabi,
    Other,
}

impl Preset {
    pub const ALL: [Preset; 5] = [
        Preset::R2,
        Preset::Aws,
        Preset::B2,
        Preset::Wasabi,
        Preset::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Preset::R2 => "Cloudflare R2",
            Preset::Aws => "AWS S3",
            Preset::B2 => "Backblaze B2",
            Preset::Wasabi => "Wasabi",
            Preset::Other => "MinIO or other",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Preset::R2 => "s3-preset-r2",
            Preset::Aws => "s3-preset-aws",
            Preset::B2 => "s3-preset-b2",
            Preset::Wasabi => "s3-preset-wasabi",
            Preset::Other => "s3-preset-other",
        }
    }

    /// The endpoint it fills in (R2's comes from the account ID).
    fn endpoint(self) -> &'static str {
        match self {
            Preset::R2 | Preset::Other => "",
            Preset::Aws => "https://s3.us-east-1.amazonaws.com",
            Preset::B2 => "https://s3.us-west-004.backblazeb2.com",
            Preset::Wasabi => "https://s3.us-east-1.wasabisys.com",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Preset::R2 => "https://<account id>.r2.cloudflarestorage.com",
            Preset::Aws => "https://s3.<region>.amazonaws.com",
            Preset::B2 => "https://s3.<region>.backblazeb2.com",
            Preset::Wasabi => "https://s3.<region>.wasabisys.com",
            Preset::Other => "https://minio.example.com:9000",
        }
    }

    /// What the bucket needs there, and whether it refuses a second write to a name
    /// (`If-None-Match: *`), which pile needs.
    pub fn hint(self) -> &'static str {
        match self {
            Preset::R2 => {
                "In Cloudflare: R2 → Create bucket, then Manage API tokens → Create token with Object Read & Write on that bucket. The account ID is on R2's overview; it fills in the endpoint. Region: auto. R2 refuses second writes (If-None-Match), as pile needs."
            }
            Preset::Aws => {
                "The region is the bucket's (us-east-1, eu-west-2…) and the endpoint names it. The key needs s3:ListBucket, GetObject, PutObject and DeleteObject on the bucket. AWS refuses second writes (If-None-Match) since 2024."
            }
            Preset::B2 => {
                "The endpoint and region are on the bucket's page (s3.us-west-004…). Backblaze B2 doesn't honour If-None-Match: *, which pile needs so nothing it wrote is replaced: Test connection will say so."
            }
            Preset::Wasabi => {
                "The endpoint names the bucket's region (s3.eu-central-2.wasabisys.com). Wasabi doesn't document If-None-Match: *, which pile needs: Test connection finds out."
            }
            Preset::Other => {
                "Any S3-compatible store over https://: MinIO, Tigris and others. The region is often us-east-1. pile needs If-None-Match: * on writes (MinIO and Tigris honour it): Test connection checks."
            }
        }
    }
}

pub struct SettingsPage {
    pile: PileDir,
    focus: FocusHandle,
    scroll: ScrollHandle,
    // Sync.
    signing: Signing,
    link: Entity<InputState>,
    preset: Preset,
    account: Entity<InputState>,
    endpoint: Entity<InputState>,
    region: Entity<InputState>,
    bucket: Entity<InputState>,
    key_id: Entity<InputState>,
    secret: Entity<InputState>,
    sync_note: Option<(Part, Note)>,
    /// Adding or removing a device.
    asking: Asking,
    /// The name of the device to add.
    device: Entity<InputState>,
    /// The devices on the bucket, once listed, or why they couldn't be.
    devices: Option<Result<Vec<Device>, String>>,
    /// Where the devices were listed for: listed again when this device connects elsewhere.
    listed_for: Option<String>,
    // Agent.
    model: Entity<InputState>,
    key: Entity<InputState>,
    agent_note: Option<Note>,
    _observe: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsPage {
    pub fn new(pile: PileDir, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |placeholder: &str,
                     value: String,
                     masked: bool,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let placeholder = placeholder.to_owned();
            cx.new(|cx| {
                let mut input = InputState::new(window, cx)
                    .placeholder(placeholder)
                    .masked(masked);
                input.set_value(value, window, cx);
                input
            })
        };
        let model = agent::endpoint(cx).map_or(agent::DEFAULT_MODEL.to_owned(), |e| e.model);
        let model = field(agent::DEFAULT_MODEL, model, false, window, cx);
        let preset = Preset::R2;
        let account = field(
            "on R2's overview; fills in the endpoint",
            String::new(),
            false,
            window,
            cx,
        );
        let endpoint = field(preset.placeholder(), String::new(), false, window, cx);
        let region = field("blank: the endpoint's", "auto".into(), false, window, cx);
        let observe = vec![
            cx.observe_global::<sync::State>(|this: &mut Self, cx| {
                if sync::status(cx).place != this.listed_for {
                    this.list_devices(cx);
                }
                cx.notify()
            }),
            cx.observe_global::<agent::AgentEndpoint>(|_, cx| cx.notify()),
            cx.observe_global::<agent::Retention>(|_, cx| cx.notify()),
            // The verdict under the model follows what's typed.
            cx.subscribe(&model, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            // R2's account ID is its endpoint's first label.
            cx.subscribe_in(
                &account,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) && this.preset == Preset::R2 {
                        let id = this.account.read(cx).value().to_string();
                        let endpoint = connection::r2_endpoint(&id).unwrap_or_default();
                        this.endpoint
                            .update(cx, |input, cx| input.set_value(endpoint, window, cx));
                    }
                },
            ),
            // A preset's region follows its endpoint (AWS's names it).
            cx.subscribe_in(
                &endpoint,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) && this.preset != Preset::Other {
                        let endpoint = this.endpoint.read(cx).value().trim().to_owned();
                        if !endpoint.is_empty() {
                            let region = connection::region_for(&endpoint);
                            if this.region.read(cx).value() != region.as_str() {
                                this.region
                                    .update(cx, |input, cx| input.set_value(region, window, cx));
                            }
                        }
                    }
                },
            ),
        ];
        agent::check_retention(cx);
        cx.on_release(|this, cx| this.let_go(cx)).detach();
        let mut page = Self {
            pile,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            signing: Signing::Idle,
            link: field("pile-sync:…", String::new(), true, window, cx),
            preset,
            account,
            endpoint,
            region,
            bucket: field(
                "lowercase letters, digits, dots, hyphens",
                String::new(),
                false,
                window,
                cx,
            ),
            key_id: field("", String::new(), false, window, cx),
            secret: field("", String::new(), true, window, cx),
            sync_note: None,
            asking: Asking::Idle,
            device: field(
                "the device's name, like iPhone",
                String::new(),
                false,
                window,
                cx,
            ),
            devices: None,
            listed_for: None,
            model,
            key: field(Self::key_placeholder(cx), String::new(), true, window, cx),
            agent_note: None,
            _observe: observe,
        };
        page.list_devices(cx);
        page.focus.focus(window, cx);
        page
    }

    fn key_placeholder(cx: &App) -> &'static str {
        if agent::has_key(cx) {
            "Kept in your keychain"
        } else {
            "sk-or-…"
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }

    fn say(&mut self, part: Part, note: Note, cx: &mut Context<Self>) {
        self.sync_note = Some((part, note));
        cx.notify();
    }

    // ---- Sync: signing in with Cloudflare ---------------------------------------------------

    /// Sign in with Cloudflare: its page in the browser, which comes back to this device.
    pub fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.signing, Signing::Idle) {
            return;
        }
        let Some(client) = cloudflare_client(cx) else {
            self.say(
                Part::Cloudflare,
                Note::Problem(
                    "This build of pile has no Cloudflare sign-in yet (it's built with PILE_CLOUDFLARE_CLIENT_ID). Make the bucket and its key in Cloudflare's dashboard and enter them below, under Cloudflare R2."
                        .into(),
                ),
                cx,
            );
            return;
        };
        let (sign_in, url) = match SignIn::start(&client) {
            Ok(started) => started,
            Err(failure) => {
                self.say(
                    Part::Cloudflare,
                    Note::Problem(failure.to_string().into()),
                    cx,
                );
                return;
            }
        };
        cx.open_url(&url);
        let cancel = Arc::new(AtomicBool::new(false));
        self.signing = Signing::Waiting(cancel.clone());
        self.say(
            Part::Cloudflare,
            Note::Busy(
                "Waiting for Cloudflare in your browser: allow pile there, then come back.".into(),
            ),
            cx,
        );
        let signed_in = cx.background_spawn(async move {
            let session = sign_in.finish(&cancel, SIGN_IN_TIMEOUT)?;
            match session.accounts() {
                Ok(accounts) if !accounts.is_empty() => Ok((session, accounts)),
                listed => {
                    session.revoke();
                    Err(listed.err().unwrap_or_else(|| {
                        Failure::Api("this sign-in can't see any account".into())
                    }))
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let mut result = Some(signed_in.await);
            let taken = this.update(cx, |this, cx| match result.take() {
                Some(Ok((session, accounts))) => {
                    this.signing = Signing::Choosing(Choice {
                        session: Arc::new(session),
                        accounts,
                        account: 0,
                        buckets: None,
                        bucket: Bucket::New,
                    });
                    this.sync_note = None;
                    this.list_buckets(cx);
                }
                Some(Err(failure)) => this.signed_out(failure, cx),
                None => {}
            });
            // Settings closed as the sign-in came back: nobody takes the token.
            if taken.is_err()
                && let Some(Ok((session, _))) = result
            {
                cx.background_spawn(async move { session.revoke() })
                    .detach();
            }
        })
        .detach();
    }

    /// Settings going away: a wait for the browser stops (and its listener closes), and a
    /// sign-in nobody will finish is revoked. A bucket being made finishes on its own and
    /// revokes the sign-in itself; so does a device being added (its key removed again, as
    /// nobody will see its link) or removed.
    fn let_go(&mut self, cx: &mut App) {
        match std::mem::replace(&mut self.signing, Signing::Idle) {
            Signing::Waiting(cancel) => cancel.store(true, Ordering::Relaxed),
            Signing::Choosing(choice) => {
                let session = choice.session;
                cx.background_spawn(async move { session.revoke() })
                    .detach();
            }
            Signing::Idle | Signing::Making => {}
        }
        if let Asking::Waiting(cancel) = &self.asking {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn signed_out(&mut self, failure: Failure, cx: &mut Context<Self>) {
        self.signing = Signing::Idle;
        let note = match failure {
            Failure::Cancelled => Note::Done(failure.to_string().into()),
            failure => Note::Problem(failure.to_string().into()),
        };
        self.say(Part::Cloudflare, note, cx);
    }

    /// Stops waiting for the browser, or lets go of the sign-in.
    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        match std::mem::replace(&mut self.signing, Signing::Idle) {
            Signing::Waiting(cancel) => {
                // The wait ends and says so.
                cancel.store(true, Ordering::Relaxed);
                self.signing = Signing::Waiting(cancel);
            }
            Signing::Choosing(choice) => {
                let session = choice.session;
                cx.background_spawn(async move { session.revoke() })
                    .detach();
                self.sync_note = None;
            }
            other => self.signing = other,
        }
        cx.notify();
    }

    fn list_buckets(&mut self, cx: &mut Context<Self>) {
        let Signing::Choosing(choice) = &mut self.signing else {
            return;
        };
        choice.buckets = None;
        let (session, account, at) = (
            choice.session.clone(),
            choice.accounts[choice.account].id.clone(),
            choice.account,
        );
        let listed = cx.background_spawn(async move { session.buckets(&account) });
        cx.spawn(async move |this, cx| {
            let result = listed.await;
            this.update(cx, |this, cx| {
                if let Signing::Choosing(choice) = &mut this.signing
                    && choice.account == at
                {
                    match result {
                        Ok(buckets) => choice.buckets = Some(buckets),
                        Err(failure) => {
                            choice.buckets = Some(Vec::new());
                            this.sync_note =
                                Some((Part::Cloudflare, Note::Problem(failure.to_string().into())));
                        }
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn choose_account(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Signing::Choosing(choice) = &mut self.signing
            && at < choice.accounts.len()
            && at != choice.account
        {
            choice.account = at;
            choice.bucket = Bucket::New;
            self.sync_note = None;
            self.list_buckets(cx);
        }
    }

    pub fn choose_bucket(&mut self, bucket: Bucket, cx: &mut Context<Self>) {
        if let Signing::Choosing(choice) = &mut self.signing {
            choice.bucket = bucket;
            cx.notify();
        }
    }

    /// Connect, once signed in: makes the bucket (or takes the empty one picked), mints this
    /// device's key, locks the history, checks and keeps the connection; then lets go of the
    /// sign-in. A connection that can't be kept takes back what was made for it.
    pub fn make_bucket(&mut self, cx: &mut Context<Self>) {
        let Signing::Choosing(choice) = std::mem::replace(&mut self.signing, Signing::Making)
        else {
            return;
        };
        let (session, account, bucket) = (
            choice.session,
            choice.accounts[choice.account].id.clone(),
            choice.bucket,
        );
        let device = if touch::enabled(cx) { "iPhone" } else { "Mac" };
        self.say(
            Part::Cloudflare,
            Note::Busy(format!("Making the bucket and this {device}'s key…").into()),
            cx,
        );
        let made = {
            let session = session.clone();
            cx.background_spawn(async move {
                let date = pile_core::time::now().strftime("%Y-%m-%d").to_string();
                session.make(&account, &bucket, &connection::device_name(), &date)
            })
        };
        cx.spawn(async move |this, cx| {
            let mut undo = None;
            let note = match made.await {
                // `make` took back what it did.
                Err(failure) => Note::Problem(failure.to_string().into()),
                Ok(made) => {
                    let bucket = made.connection.bucket.clone();
                    let connecting =
                        cx.update(|cx| sync::connect(made.connection, sync::Joining::Own, cx));
                    match connecting.await {
                        Err(error) => {
                            // Not kept here: the token, the lock and a bucket pile made for it
                            // are of no use to anyone, so they go, while the sign-in still can.
                            undo = Some(made.undo);
                            Note::Problem(error.into())
                        }
                        Ok(()) => Note::Done(match made.locked {
                            Ok(()) => format!(
                                "Connected to {bucket}. Its history is locked: nothing pile wrote there can be removed or replaced."
                            )
                            .into(),
                            Err(why) => format!(
                                "Connected to {bucket}, but Cloudflare didn't lock its history ({why}): it syncs, and a leaked key could remove what's there."
                            )
                            .into(),
                        }),
                    }
                }
            };
            // Nothing outlives the sign-in.
            cx.background_spawn(async move {
                if let Some(undo) = undo {
                    session.undo(&undo);
                }
                session.revoke();
            })
            .detach();
            this.update(cx, |this, cx| {
                this.signing = Signing::Idle;
                this.say(
                    if matches!(note, Note::Done(_)) {
                        Part::Connected
                    } else {
                        Part::Cloudflare
                    },
                    note,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    // ---- Sync: a link, or any S3 bucket ------------------------------------------------------

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().to_string();
        match Connection::from_link(&link) {
            Ok(connection) => self.connect(connection, Part::Link, window, cx),
            Err(_) => self.say(
                Part::Link,
                Note::Problem(
                    "That isn't a sync link. On your other device: Settings → Devices → Add a device."
                        .into(),
                ),
                cx,
            ),
        }
    }

    /// Picks where the bucket is: its endpoint and region, as that provider has them.
    pub fn choose_preset(&mut self, preset: Preset, window: &mut Window, cx: &mut Context<Self>) {
        self.preset = preset;
        let endpoint = match preset {
            Preset::R2 => {
                connection::r2_endpoint(self.account.read(cx).value().as_ref()).unwrap_or_default()
            }
            preset => preset.endpoint().to_owned(),
        };
        let region = match preset {
            Preset::Other => String::new(),
            _ if endpoint.is_empty() => "auto".into(),
            _ => connection::region_for(&endpoint),
        };
        self.endpoint.update(cx, |input, cx| {
            input.set_placeholder(preset.placeholder(), window, cx);
            input.set_value(endpoint, window, cx);
        });
        self.region
            .update(cx, |input, cx| input.set_value(region, window, cx));
        if self
            .sync_note
            .as_ref()
            .is_some_and(|(part, _)| *part == Part::S3)
        {
            self.sync_note = None;
        }
        cx.notify();
    }

    /// The bucket the S3 fields describe, or the note saying which field is wrong.
    fn s3_connection(&mut self, cx: &mut Context<Self>) -> Option<Connection> {
        let value = |input: &Entity<InputState>, cx: &App| input.read(cx).value().to_string();
        let made = Connection::s3(
            &value(&self.endpoint, cx),
            &value(&self.region, cx),
            &value(&self.bucket, cx),
            &value(&self.key_id, cx),
            &value(&self.secret, cx),
        );
        match made {
            Ok(connection) => Some(connection),
            Err(error) => {
                self.say(Part::S3, Note::Problem(error.to_string().into()), cx);
                None
            }
        }
    }

    /// Test connection: what the bucket can do of what pile needs, nothing kept.
    pub fn test_bucket(&mut self, cx: &mut Context<Self>) {
        let Some(connection) = self.s3_connection(cx) else {
            return;
        };
        self.say(
            Part::S3,
            Note::Busy(
                "Testing: listing, writing, writing the same name again, reading back, removing…"
                    .into(),
            ),
            cx,
        );
        let checked = cx.background_spawn(async move { connection.check() });
        cx.spawn(async move |this, cx| {
            let note = match checked.await {
                Ok(()) => Note::Done(
                    "It does all pile needs: listing, writing, write-once, reading back and removing. Connect keeps it."
                        .into(),
                ),
                Err(error) => Note::Problem(test_failure(&error).into()),
            };
            this.update(cx, |this, cx| this.say(Part::S3, note, cx)).ok();
        })
        .detach();
    }

    fn connect_bucket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(connection) = self.s3_connection(cx) {
            self.connect(connection, Part::S3, window, cx);
        }
    }

    fn connect(
        &mut self,
        connection: Connection,
        part: Part,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.say(part, Note::Busy("Checking the bucket…".into()), cx);
        let joining = if part == Part::Link {
            sync::Joining::Link
        } else {
            sync::Joining::Own
        };
        let task = sync::connect(connection, joining, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.sync_note = match result {
                    Ok(()) => None,
                    Err(error) => Some((part, Note::Problem(error.into()))),
                };
                if this.sync_note.is_none() {
                    // The secrets are in the keychain now; the fields don't keep them. They're
                    // gone from the page, so the page takes the keys (Esc, Tab).
                    for input in [&this.link, &this.secret] {
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    this.focus.focus(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- Sync: the devices on the bucket ----------------------------------------------------

    /// Lists the devices on the bucket again (off the UI thread); none while not connected.
    fn list_devices(&mut self, cx: &mut Context<Self>) {
        self.listed_for = sync::status(cx).place;
        if self.listed_for.is_none() {
            self.devices = None;
            return;
        }
        let listing = sync::devices(cx);
        let place = self.listed_for.clone();
        cx.spawn(async move |this, cx| {
            let listed = listing.await;
            this.update(cx, |this, cx| {
                if this.listed_for == place {
                    this.devices = Some(listed);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Copy link, on a bucket entered by hand: its one key, which every device shares.
    fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = sync::link(cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(link));
            self.say(
                Part::Devices,
                Note::Done(
                    "Copied. Paste it into Settings on your other device, and only there: it holds the encryption key and this bucket's one key."
                        .into(),
                ),
                cx,
            );
        }
    }

    /// Opens Cloudflare's page in the browser to let pile `what` (add or remove a device), and
    /// waits for it; `None`, saying why, if it can't.
    fn ask_cloudflare(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
    ) -> Option<(SignIn, Arc<AtomicBool>)> {
        let Some(client) = cloudflare_client(cx) else {
            self.say(
                Part::Devices,
                Note::Problem(
                    "This build of pile has no Cloudflare sign-in (it's built with PILE_CLOUDFLARE_CLIENT_ID), so it can't ask Cloudflare to add or remove a device's key."
                        .into(),
                ),
                cx,
            );
            return None;
        };
        let (sign_in, url) = match SignIn::consent(&client) {
            Ok(started) => started,
            Err(failure) => {
                self.say(Part::Devices, Note::Problem(failure.to_string().into()), cx);
                return None;
            }
        };
        cx.open_url(&url);
        let cancel = Arc::new(AtomicBool::new(false));
        self.asking = Asking::Waiting(cancel.clone());
        self.say(
            Part::Devices,
            Note::Busy(
                format!("Waiting for Cloudflare in your browser: allow pile there to {what}, then come back.")
                    .into(),
            ),
            cx,
        );
        Some((sign_in, cancel))
    }

    /// Cloudflare said yes: making or deleting the key now.
    fn allowed(&mut self, busy: String, cx: &mut Context<Self>) {
        self.asking = Asking::Working;
        self.say(Part::Devices, Note::Busy(busy.into()), cx);
    }

    /// Adding or removing a device ended, saying `note`.
    fn asked(&mut self, note: Note, cx: &mut Context<Self>) {
        self.asking = Asking::Idle;
        self.say(Part::Devices, note, cx);
    }

    /// Stops waiting for the browser.
    pub fn cancel_asking(&mut self, cx: &mut Context<Self>) {
        if let Asking::Waiting(cancel) = &self.asking {
            cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    /// Add a device: Cloudflare, in the browser, lets pile make a key for that device alone,
    /// named after it; its link (that key and the encryption key, nothing of this device's own)
    /// goes on the clipboard, and this device remembers the key, to remove it later. Before the
    /// key is made, this device notes that it's adding it (`Connection::unfinished`), so one
    /// made as pile quits is offered for Clean up next time. A key that can't be remembered, or
    /// whose link nobody will see (Settings closed), is removed again while Cloudflare's yes
    /// still holds; then pile lets go of it. All of it goes on whether Settings stays open.
    pub fn add_device(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.asking, Asking::Idle) {
            return;
        }
        let device = self.device.read(cx).value().trim().to_owned();
        if device.is_empty() {
            self.say(
                Part::Devices,
                Note::Problem(
                    "Name the device first, like iPhone: its key is named after it.".into(),
                ),
                cx,
            );
            return;
        }
        let Some(from) = sync::connection(cx) else {
            return;
        };
        // The key's name (checked for length, with its id), before Cloudflare is asked.
        let adding = match cloudflare::prepare_invite(&from, &device, &today()) {
            Ok(adding) => adding,
            Err(failure) => {
                self.say(Part::Devices, Note::Problem(failure.to_string().into()), cx);
                return;
            }
        };
        let Some((sign_in, cancel)) = self.ask_cloudflare(&format!("add {device}"), cx) else {
            return;
        };
        let consented =
            cx.background_spawn(async move { sign_in.finish(&cancel, sync::CONSENT_TIMEOUT) });
        // Every change below is to `from`, the connection this started on, and only while
        // this device still syncs through it (`sync::change_connection`).
        cx.spawn(async move |this, cx| {
            let session = match consented.await {
                Ok(session) => Arc::new(session),
                Err(failure) => {
                    this.update(cx, |this, cx| this.asked(failure_note(failure), cx))
                        .ok();
                    return;
                }
            };
            let revoke = |session: Arc<Session>, cx: &mut gpui_kit::AsyncApp| {
                cx.background_spawn(async move { session.revoke() }).detach();
            };
            let busy = format!("Making {device}'s key…");
            if this.update(cx, |this, cx| this.allowed(busy, cx)).is_err() {
                // Closed before anything was made.
                revoke(session, cx);
                return;
            }
            // A bucket locked before the devices' notes were gets their rule now.
            let locked = {
                let (session, from) = (session.clone(), from.clone());
                cx.background_spawn(async move { session.lock_history(&from) })
                    .await
            };
            // Noted before the key is made; on the UI thread, so it can't cross a Disconnect.
            let noted = cx.update(|cx| {
                sync::change_connection(cx, &from, |c| c.unfinished.push(adding.clone()))
            });
            if let Err(why) = noted {
                revoke(session, cx);
                this.update(cx, |this, cx| this.asked(Note::Problem(why.into()), cx))
                    .ok();
                return;
            }
            let invited = {
                let (session, from, adding) = (session.clone(), from.clone(), adding.clone());
                cx.background_spawn(async move { session.invite(&from, &adding) })
                    .await
            };
            let invited = match invited {
                Ok(invited) => invited,
                Err(failure) => {
                    // `invite` took back what it made, unless it couldn't make sure: then the
                    // note stays, for Clean up.
                    if !matches!(failure, Failure::LeftBehind { .. }) {
                        cx.update(|cx| sync::finished_adding(cx, &from, &adding.name));
                    }
                    revoke(session, cx);
                    this.update(cx, |this, cx| this.asked(failure_note(failure), cx))
                        .ok();
                    return;
                }
            };
            // Remembered in place of the note, then the link, if Settings is still there and
            // this device still syncs through `from`.
            let link = invited.connection.link();
            let invite = invited.invite.clone();
            let shown = this.update(cx, |this, cx| {
                sync::change_connection(cx, &from, |c| {
                    c.unfinished.retain(|u| *u != adding);
                    c.invites.push(invite);
                })?;
                cx.write_to_clipboard(ClipboardItem::new_string(link));
                let unlocked = match &locked {
                    Ok(()) => String::new(),
                    Err(e) => format!(" (The bucket's notes of who joined couldn't be locked: {e}.)"),
                };
                this.asked(
                    Note::Done(
                        format!("Copied {device}'s link. Paste it into Settings on {device}, and only there: it holds that device's own key and the encryption key, and it works once.{unlocked}")
                            .into(),
                    ),
                    cx,
                );
                this.list_devices(cx);
                Ok::<(), String>(())
            });
            let why = match shown {
                Ok(Ok(())) => None,
                Ok(Err(why)) => Some(why),
                Err(_) => Some("Settings closed before its link was shown.".to_owned()),
            };
            if let Some(why) = why {
                let forgot = {
                    let (session, from) = (session.clone(), from.clone());
                    cx.background_spawn(async move {
                        sync::forget_invite(&session, &from, &invited.invite, &why)
                    })
                    .await
                };
                if forgot.is_ok() {
                    cx.update(|cx| sync::finished_adding(cx, &from, &adding.name));
                }
                let said = forgot.unwrap_or_else(|said| said);
                this.update(cx, |this, cx| this.asked(Note::Problem(said.into()), cx))
                    .ok();
            }
            revoke(session, cx);
        })
        .detach();
    }

    /// Clean up after an add that didn't finish (pile quit, or couldn't make sure its key was
    /// gone): Cloudflare, in the browser, lets pile remove the key bearing that add's name
    /// (its id is that add's alone), unless a device holds it (any on the bucket's list, this
    /// device's own, those it added); then the note goes. Offered once the devices are listed,
    /// as their keys are what's spared.
    pub fn clean_up(&mut self, name: &str, cx: &mut Context<Self>) {
        if !matches!(self.asking, Asking::Idle) {
            return;
        }
        let Some(from) = sync::connection(cx) else {
            return;
        };
        let Some(adding) = from.unfinished.iter().find(|u| u.name == name).cloned() else {
            return;
        };
        let Some(Ok(devices)) = &self.devices else {
            return;
        };
        let known: Vec<String> = devices
            .iter()
            .filter_map(|d| d.key.token().map(|(t, _)| t.to_owned()))
            .collect();
        let device = adding.device.clone();
        let Some((sign_in, cancel)) =
            self.ask_cloudflare(&format!("clean up after adding {device}"), cx)
        else {
            return;
        };
        let consented =
            cx.background_spawn(async move { sign_in.finish(&cancel, sync::CONSENT_TIMEOUT) });
        cx.spawn(async move |this, cx| {
            let session = match consented.await {
                Ok(session) => session,
                Err(failure) => {
                    this.update(cx, |this, cx| this.asked(failure_note(failure), cx))
                        .ok();
                    return;
                }
            };
            let busy = format!("Looking for a key adding {device} left…");
            this.update(cx, |this, cx| this.allowed(busy, cx)).ok();
            let cleaned = {
                let (adding, from) = (adding.clone(), from.clone());
                cx.background_spawn(async move {
                    let cleaned = session.clean_up(&from, &adding, &known);
                    session.revoke();
                    cleaned
                })
                .await
            };
            let note = match cleaned {
                Ok(removed) => {
                    cx.update(|cx| sync::finished_adding(cx, &from, &adding.name));
                    Note::Done(
                        if removed == 0 {
                            format!("Adding {device} left no key behind.")
                        } else {
                            format!(
                                "Removed the key adding {device} left behind (\"{}\").",
                                adding.name
                            )
                        }
                        .into(),
                    )
                }
                Err(failure) => Note::Problem(failure.to_string().into()),
            };
            this.update(cx, |this, cx| this.asked(note, cx)).ok();
        })
        .detach();
    }

    /// Remove the device holding the token `token` (Remove on its row): Cloudflare, in the
    /// browser, lets pile delete that key; the bucket gets a note that it's gone (every
    /// device's list leaves it out), and this device forgets it if it added it. Nothing in the
    /// bucket or the pile is removed.
    pub fn remove_device(&mut self, token: &str, window: &mut Window, cx: &mut Context<Self>) {
        let listed = self.devices.as_ref().and_then(|d| d.as_ref().ok());
        let Some(device) = listed
            .into_iter()
            .flatten()
            .find(|d| d.removable && d.key.token().is_some_and(|(t, _)| t == token))
            .cloned()
        else {
            return;
        };
        if !matches!(self.asking, Asking::Idle) {
            return;
        }
        let Some((token, name)) = device
            .key
            .token()
            .map(|(t, n)| (t.to_owned(), n.to_owned()))
        else {
            return;
        };
        let Some(from) = sync::connection(cx) else {
            return;
        };
        let Some(account) = from.minted.as_ref().map(|m| m.account.clone()) else {
            return;
        };
        let who = device.name;
        let Some((sign_in, cancel)) = self.ask_cloudflare(&format!("remove {who}"), cx) else {
            return;
        };
        let consented =
            cx.background_spawn(async move { sign_in.finish(&cancel, sync::CONSENT_TIMEOUT) });
        cx.spawn_in(window, async move |this, cx| {
            let session = match consented.await {
                Ok(session) => session,
                Err(failure) => {
                    this.update(cx, |this, cx| this.asked(failure_note(failure), cx)).ok();
                    return;
                }
            };
            // Asked for, so done even if Settings closed meanwhile.
            let busy = format!("Removing {who}'s key…");
            this.update(cx, |this, cx| this.allowed(busy, cx)).ok();
            let (token_, from_, name_) = (token.clone(), from.clone(), name.clone());
            let removed = cx
                .background_spawn(async move {
                    let removed = session.remove(&account, &token_);
                    session.revoke();
                    removed?;
                    // Every device's list leaves it out from now.
                    Ok::<_, Failure>(from_.removed(&token_, &name_, &today()).err())
                })
                .await;
            this.update(cx, |this, cx| {
                let note = match removed {
                    Err(failure) => Note::Problem(
                        format!("{failure} {who}'s key (\"{name}\") is as it was, so it still syncs; it can also be deleted in Cloudflare's dashboard (Manage Account → Account API Tokens).").into(),
                    ),
                    Ok(unnoted) => {
                        let forgot = if from.invites.iter().any(|i| i.token == token) {
                            sync::change_connection(cx, &from, |c| {
                                c.invites.retain(|i| i.token != token)
                            })
                                .err()
                        } else {
                            None
                        };
                        let mut said = format!(
                            "Removed {who}'s key: from its next sync, the bucket refuses it. {who} keeps its copy of the pile and the encryption key; what it wrote stays here."
                        );
                        if let Some(e) = unnoted {
                            said.push_str(&format!(" (The bucket couldn't be told, so it may still be listed: {e}.)"));
                        }
                        if let Some(e) = forgot {
                            said.push_str(&format!(" ({e})"));
                        }
                        Note::Done(said.into())
                    }
                };
                this.asked(note, cx);
                this.list_devices(cx);
            })
            .ok();
        })
        .detach();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.sync_note = sync::disconnect(cx)
            .err()
            .map(|e| (Part::Connected, Note::Problem(e.into())));
        cx.notify();
    }

    // ---- Agent ------------------------------------------------------------------------------

    fn save_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx).value().to_string();
        let key = Some(self.key.read(cx).value().to_string()).filter(|k| !k.trim().is_empty());
        let had_key = agent::has_key(cx);
        // Settings never calls a save off: it lands whether or not the window stays open.
        let saving = agent::set(
            &self.pile,
            &model,
            key.clone(),
            &agent::Cancel::default(),
            cx,
        );
        self.agent_note = Some(Note::Busy("Saving…".into()));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = saving.await;
            this.update_in(cx, |this, window, cx| {
                let saved = result.is_ok();
                this.agent_note = Some(match result {
                    Ok(()) if key.is_none() && !had_key => Note::Problem(
                        "Saved the model. Threads need a key from openrouter.ai/keys too.".into(),
                    ),
                    Ok(()) => Note::Done("Saved.".into()),
                    Err(error) => Note::Problem(error.into()),
                });
                // Kept: the field lets go of it. Not kept: it stays, to try again.
                if saved && key.is_some() {
                    this.key.update(cx, |input, cx| {
                        input.set_value("", window, cx);
                        input.set_placeholder(Self::key_placeholder(cx), window, cx);
                    });
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Remove key, as its button does: the note says whether the keychain let it go.
    pub fn remove_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let removing = agent::remove_key(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = removing.await;
            this.update_in(cx, |this, window, cx| {
                this.agent_note = Some(match result {
                    Ok(()) => Note::Done("Key removed from your keychain.".into()),
                    Err(error) => Note::Problem(error.into()),
                });
                this.key.update(cx, |input, cx| {
                    input.set_placeholder(Self::key_placeholder(cx), window, cx)
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- Keys -------------------------------------------------------------------------------

    /// Return in a field: what that field's section does.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = |input: &Entity<InputState>| input.focus_handle(cx).is_focused(window);
        if focused(&self.link) {
            self.join(window, cx);
        } else if focused(&self.device) {
            self.add_device(cx);
        } else if self.s3_fields().into_iter().any(|f| focused(&f)) {
            self.connect_bucket(window, cx);
        } else if focused(&self.model) || focused(&self.key) {
            self.save_agent(window, cx);
        }
    }

    /// Tab, ⇧Tab: the next or previous field on the page.
    fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields(cx);
        if fields.is_empty() {
            return;
        }
        let at = fields
            .iter()
            .position(|f| f.focus_handle(cx).is_focused(window));
        let next = match (at, back) {
            (None, _) => 0,
            (Some(i), false) => (i + 1) % fields.len(),
            (Some(i), true) => (i + fields.len() - 1) % fields.len(),
        };
        fields[next].update(cx, |input, cx| input.focus(window, cx));
    }

    /// The S3 section's fields, in order (the account ID only for R2).
    fn s3_fields(&self) -> Vec<Entity<InputState>> {
        let mut out = Vec::new();
        if self.preset == Preset::R2 {
            out.push(self.account.clone());
        }
        out.extend(
            [
                &self.endpoint,
                &self.region,
                &self.bucket,
                &self.key_id,
                &self.secret,
            ]
            .map(Clone::clone),
        );
        out
    }

    /// The fields on screen, in order.
    fn fields(&self, cx: &App) -> Vec<Entity<InputState>> {
        let mut out = Vec::new();
        if sync::status(cx).place.is_none() {
            out.push(self.link.clone());
            out.extend(self.s3_fields());
        } else if matches!(self.adding(cx), Adding::Here) {
            out.push(self.device.clone());
        }
        out.extend([self.model.clone(), self.key.clone()]);
        out
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let phone = touch::enabled(cx);
        let small = style.type_.small_size;
        let body = style.type_.ui_size * 0.88;

        let mut sections: Vec<AnyElement> = vec![
            self.sync_section(&style, cx),
            self.agent_section(&style, cx),
        ];
        if !phone {
            sections.push(self.editor_section(&style, cx));
            sections.push(self.backup_section(&style, cx));
        }

        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(style.space.chrome * 2.)
            .h(px(52.))
            .border_b_1()
            .border_color(p.faint.opacity(0.6))
            .child(
                div()
                    .text_size(style.type_.ui_size)
                    .text_color(p.ink)
                    .child("Settings"),
            )
            .child(
                button("settings-done", "Done", p.accent, &style)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
            );

        div()
            .id("settings")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(body)
            .line_height(gpui_kit::relative(1.45))
            .on_action(cx.listener(|this, _: &NewLine, window, cx| this.submit(window, cx)))
            .on_action(cx.listener(|this, _: &IndentItem, window, cx| this.step(false, window, cx)))
            .on_action(cx.listener(|this, _: &OutdentItem, window, cx| this.step(true, window, cx)))
            .on_action(cx.listener(|this, _: &CloseSettings, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &crate::CloseWindow, _, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // On the Mac the window has pile's title bar (as a page's window does) and closes
            // with Esc or ⌘W; a sheet on the phone needs its own way back.
            .when(!phone, |d| {
                d.child(windows::titlebar(&style, "Settings", None::<gpui_kit::Div>))
            })
            .when(phone, |d| d.child(header))
            .child(
                div()
                    .id("settings-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(28.))
                            .px(style.space.chrome * 2.)
                            .pt(px(if phone { 20. } else { 8. }))
                            .pb(px(if phone { 120. } else { 40. }))
                            .max_w(px(620.))
                            .text_size(body)
                            .children(sections)
                            .child(
                                div().text_size(small).text_color(p.muted).child(format!(
                                    "This device writes as {}.",
                                    self.pile.writer()
                                )),
                            ),
                    ),
            )
    }
}

// ---- What it says -----------------------------------------------------------------------------

/// The line under "Syncing through …": (text, whether it's a problem). A sync that skipped
/// anything says so, with the first thing it skipped, until a later one goes through clean.
fn sync_line(status: &sync::Status) -> (String, bool) {
    match (&status.last, status.running) {
        (_, true) => ("Syncing…".into(), false),
        (Some(Ok(synced)), _) => {
            let at = synced.at.strftime("%H:%M:%S");
            match synced.problems.as_slice() {
                [] => (format!("Synced at {at}."), false),
                [only] => (format!("Synced at {at}, with a problem: {only}"), true),
                [first, ..] => (
                    format!(
                        "Synced at {at}, with {} problems. The first: {first}",
                        synced.problems.len()
                    ),
                    true,
                ),
            }
        }
        (Some(Err(error)), _) => (format!("Couldn't sync: {error}"), true),
        (None, _) => ("Waiting for the first sync.".into(), false),
    }
}

/// What adding or removing a device says when Cloudflare's part stopped: a cancel isn't a
/// problem.
fn failure_note(failure: Failure) -> Note {
    match failure {
        Failure::Cancelled => Note::Done("Cancelled: nothing changed.".into()),
        failure => Note::Problem(failure.to_string().into()),
    }
}

/// Today, as a token's name and a device's note say it.
fn today() -> String {
    pile_core::time::now().strftime("%Y-%m-%d").to_string()
}

/// A failed Test connection: what worked before the capability that didn't, then that.
fn test_failure(error: &std::io::Error) -> String {
    let Some(failed) = CheckFailed::of(error) else {
        return error.to_string();
    };
    let passed: Vec<&str> = Capability::ALL
        .iter()
        .take_while(|c| **c != failed.capability)
        .map(|c| c.what())
        .collect();
    match passed.as_slice() {
        [] => error.to_string(),
        [only] => format!("{} works. {error}", capitalized(only)),
        [rest @ .., last] => format!("{} and {last} work. {error}", capitalized(&rest.join(", "))),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// What the Agent section says of where threads go: OpenRouter's promise, or, for an endpoint set
/// in `.pile/settings.json` by hand (a server on this Mac, say), what pile knows of it and no more.
fn agent_about(cx: &App) -> String {
    match agent::endpoint(cx).filter(|e| e.kind() != pile_agent::endpoint::Kind::OpenRouter) {
        Some(endpoint) => format!(
            "Threads go to {} (`agent.base_url` in .pile/settings.json). Saving here sends them to \
             OpenRouter instead.",
            endpoint.destination()
        ),
        None => "Threads go to OpenRouter, and only to providers that keep nothing (zero data \
                 retention)."
            .into(),
    }
}

/// What's known of whether a zero-retention provider runs `model`: (text, whether it's a
/// problem).
fn verdict_line(model: &str, cx: &App) -> Option<(String, bool)> {
    Some(match agent::retention(cx)? {
        Err(error) => (
            format!("Couldn't ask OpenRouter which models keep nothing: {error}"),
            false,
        ),
        Ok(zdr) => match zdr.verdict(model) {
            Verdict::Ok => (
                "A zero-retention provider runs it, with tools.".into(),
                false,
            ),
            Verdict::NoTools => (
                "Zero-retention providers run it, but none with tools: threads to it will fail."
                    .into(),
                true,
            ),
            Verdict::None => (
                "No zero-retention provider runs it on OpenRouter: threads to it will fail.".into(),
                true,
            ),
        },
    })
}

fn note_line(note: Option<&Note>) -> Option<(SharedString, bool)> {
    Some(match note? {
        Note::Busy(t) | Note::Done(t) => (t.clone(), false),
        Note::Problem(t) => (t.clone(), true),
    })
}

const CLOUDFLARE_TITLE: &str = "Sign in with Cloudflare";
const CLOUDFLARE_ABOUT: &str = "pile makes an R2 bucket in your account, locks its history against removal, and keeps only a key for that bucket on this device.";
const CLOUDFLARE_PHONE: &str = "Sign in on your Mac (Settings → Sign in with Cloudflare), add this iPhone there (Add a device), and join here with the link it copies.";
const JOIN_TITLE: &str = "Join your other device";
const S3_TITLE: &str = "Use any S3-compatible bucket";
const DEVICES_TITLE: &str = "Devices";
const ADD_ABOUT: &str = "Add a device: Cloudflare asks you, in the browser, to let pile make a key for that device alone. Its link (that key and the encryption key, nothing of this Mac's own) is copied: paste it into Settings on that device, and only there. It works once.";
const REMOVE_ABOUT: &str = "Remove asks Cloudflare again, then deletes that device's key: from its next sync, the bucket refuses it. It keeps its copy of the pile and the encryption key, and what it wrote stays here. If it was lost or stolen, that key still opens what's in the bucket: move to a new bucket and key (Disconnect, sign in with Cloudflare for a new bucket, add your devices again), so nothing written from then on can be read with it.";
const ADD_ON_MAC: &str =
    "Add or remove a device on your Mac (Settings → Devices): Cloudflare asks you there.";
const SHARED_ABOUT: &str = "This bucket's key was entered by hand, so pile can't make one for each device: the link carries this device's key, and every device that joins with it shares it. To cut one off, make a new key in your provider's dashboard and connect each device you keep again.";
const LISTING: &str = "Listing the devices…";

/// How this device adds another.
enum Adding {
    /// It asks Cloudflare for a key for the new device (a Mac whose own key pile made).
    Here,
    /// Its key is pile's, but asking Cloudflare happens on the Mac.
    OnMac,
    /// The bucket's one key goes in the link.
    Shared,
}

/// What the devices list says of an add that didn't finish, after the device's name.
fn unfinished_detail(adding: &connection::Unfinished) -> String {
    format!(
        "adding it didn't finish: a key named \"{}\" may be left in Cloudflare",
        adding.name
    )
}

/// What the devices list says of a device, after its name.
fn device_detail(device: &Device) -> String {
    let this = if device.this { "this device · " } else { "" };
    match &device.key {
        Key::Own { name, .. } => format!("{this}its own key, {name}"),
        Key::Invited { name, .. } => format!("added, not joined yet · {name}"),
        Key::Shared if device.this => format!("{this}the bucket's one key"),
        Key::Shared => "shares another device's key, so it can't be removed alone".into(),
    }
}

impl SettingsPage {
    /// The note under `part`, if the last one is about it.
    fn note_at(&self, part: Part) -> Option<&Note> {
        self.sync_note
            .as_ref()
            .filter(|(at, _)| *at == part)
            .map(|(_, note)| note)
    }

    /// The words on the page now, section by section (what a screen reader or a test reads).
    pub fn visible_text(&self, cx: &App) -> String {
        let mut out = vec!["Sync".to_owned()];
        let status = sync::status(cx);
        let note = |part: Part, out: &mut Vec<String>| {
            out.extend(note_line(self.note_at(part)).map(|n| n.0.to_string()));
        };
        match &status.place {
            Some(place) => {
                out.push(format!("Syncing through {place}."));
                out.push(sync_line(&status).0);
                note(Part::Connected, &mut out);
                out.push(DEVICES_TITLE.into());
                match &self.devices {
                    None => out.push(LISTING.into()),
                    Some(Err(e)) => out.push(e.clone()),
                    Some(Ok(devices)) => {
                        for device in devices {
                            let remove = if self.offers_remove(device, cx) {
                                " [Remove]"
                            } else {
                                ""
                            };
                            out.push(format!(
                                "{} — {}{remove}",
                                device.name,
                                device_detail(device)
                            ));
                        }
                    }
                }
                for adding in self.unfinished(cx) {
                    let clean = if self.offers_clean_up(cx) {
                        " [Clean up]"
                    } else {
                        ""
                    };
                    out.push(format!(
                        "{} — {}{clean}",
                        adding.device,
                        unfinished_detail(&adding)
                    ));
                }
                match self.adding(cx) {
                    Adding::Here => out.extend([
                        "Add a device…".into(),
                        ADD_ABOUT.into(),
                        REMOVE_ABOUT.into(),
                    ]),
                    Adding::OnMac => out.push(ADD_ON_MAC.into()),
                    Adding::Shared => out.extend(["Copy link".into(), SHARED_ABOUT.into()]),
                }
                note(Part::Devices, &mut out);
            }
            None => {
                out.push(CLOUDFLARE_TITLE.into());
                if touch::enabled(cx) {
                    out.push(CLOUDFLARE_PHONE.into());
                } else {
                    out.push(CLOUDFLARE_ABOUT.into());
                }
                if let Signing::Choosing(choice) = &self.signing {
                    out.push("Signed in to Cloudflare.".into());
                    if choice.accounts.len() > 1 {
                        out.push(format!(
                            "Account: {}",
                            choice
                                .accounts
                                .iter()
                                .map(|a| a.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    if let Some(buckets) = &choice.buckets {
                        out.push(format!("Bucket: New bucket, {}", buckets.join(", ")));
                    }
                }
                note(Part::Cloudflare, &mut out);
                out.push(JOIN_TITLE.into());
                note(Part::Link, &mut out);
                out.push(S3_TITLE.into());
                out.push(self.preset.hint().into());
                note(Part::S3, &mut out);
            }
        }
        out.push("Agent".into());
        out.push(agent_about(cx));
        out.extend(verdict_line(self.model.read(cx).value().trim(), cx).map(|v| v.0));
        out.extend(note_line(self.agent_note.as_ref()).map(|n| n.0.to_string()));
        if !touch::enabled(cx) {
            out.extend(["Editor".into(), "Vim keys".into(), "Backup".into()]);
        }
        out.join("\n")
    }

    /// What's typed in the key field (kept only until it's saved).
    pub fn key_field(&self, cx: &App) -> String {
        self.key.read(cx).value().to_string()
    }

    /// What's in the S3 section's fields: endpoint, region (for tests, and the snapshot).
    pub fn s3_endpoint_and_region(&self, cx: &App) -> (String, String) {
        (
            self.endpoint.read(cx).value().to_string(),
            self.region.read(cx).value().to_string(),
        )
    }
}

// ---- Sections ---------------------------------------------------------------------------------

impl SettingsPage {
    /// How this device adds another.
    fn adding(&self, cx: &App) -> Adding {
        match sync::connection(cx) {
            Some(c) if c.minted.is_some() && touch::enabled(cx) => Adding::OnMac,
            Some(c) if c.minted.is_some() => Adding::Here,
            _ => Adding::Shared,
        }
    }

    /// Whether `device` has a Remove button: removable from here, on the Mac (the phone
    /// can't ask Cloudflare), while nothing else is being asked.
    fn offers_remove(&self, device: &Device, cx: &App) -> bool {
        device.removable && !touch::enabled(cx) && matches!(self.asking, Asking::Idle)
    }

    /// Adds this device noted and didn't finish (`Connection::unfinished`).
    fn unfinished(&self, cx: &App) -> Vec<connection::Unfinished> {
        sync::connection(cx).map_or_else(Vec::new, |c| c.unfinished)
    }

    /// Whether Clean up is offered: on the Mac, once the devices (whose keys it spares) are
    /// listed, while nothing else is being asked.
    fn offers_clean_up(&self, cx: &App) -> bool {
        matches!(self.adding(cx), Adding::Here)
            && matches!(self.devices, Some(Ok(_)))
            && matches!(self.asking, Asking::Idle)
    }

    fn sync_section(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let status = sync::status(cx);
        let mut section = section(
            style,
            "Sync",
            "Write on any device, even offline; your devices agree when they meet. Everything is encrypted here before it leaves, with a key only your devices hold.",
        );
        match &status.place {
            Some(place) => {
                let (text, problem) = sync_line(&status);
                let line = (text, if problem { p.danger } else { p.muted });
                section = section
                    .child(div().child(format!("Syncing through {place}.")))
                    .child(div().text_color(line.1).child(line.0))
                    .child(
                        row()
                            .child(button("sync-now", "Sync now", p.accent, style).on_click(
                                cx.listener(|_, _: &ClickEvent, _, cx| sync::sync_now(cx)),
                            ))
                            .child(
                                button("sync-disconnect", "Disconnect", p.danger, style).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.disconnect(cx)),
                                ),
                            ),
                    )
                    .children(note(self.note_at(Part::Connected), style))
                    .child(div().h(px(4.)))
                    .child(self.devices_part(style, cx));
            }
            None => {
                section = section
                    .child(self.cloudflare_part(style, cx))
                    .child(div().h(px(4.)))
                    .child(label(style, JOIN_TITLE))
                    .child(hint(
                        style,
                        "On a device that already syncs: Settings → Devices → Add a device (or Copy link). Paste the link here.",
                    ))
                    .child(field(&self.link, style))
                    .child(
                        row().child(button("sync-join", "Join", p.accent, style).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| this.join(window, cx)),
                        )),
                    )
                    .children(note(self.note_at(Part::Link), style))
                    .child(div().h(px(4.)))
                    .child(self.s3_part(style, cx));
            }
        }
        section.into_any_element()
    }

    /// The devices on the bucket, adding one and removing one.
    fn devices_part(&self, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let mut part = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(style, DEVICES_TITLE));
        match &self.devices {
            None => part = part.child(hint(style, LISTING)),
            Some(Err(e)) => {
                part = part.child(
                    div()
                        .text_size(style.type_.small_size)
                        .text_color(p.danger)
                        .child(e.clone()),
                );
            }
            Some(Ok(devices)) => {
                for (i, device) in devices.iter().enumerate() {
                    let mut line = row()
                        .items_center()
                        .child(div().text_color(p.ink).child(device.name.clone()))
                        .child(
                            div()
                                .text_size(style.type_.small_size)
                                .text_color(p.muted)
                                .child(device_detail(device)),
                        );
                    if let Some((token, _)) = device
                        .key
                        .token()
                        .filter(|_| self.offers_remove(device, cx))
                    {
                        let token = token.to_owned();
                        line = line.child(
                            button(("device-remove", i), "Remove", p.danger, style).on_click(
                                cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.remove_device(&token, window, cx)
                                }),
                            ),
                        );
                    }
                    part = part.child(line);
                }
            }
        }
        for (i, adding) in self.unfinished(cx).into_iter().enumerate() {
            let mut line = row()
                .items_center()
                .child(div().text_color(p.ink).child(adding.device.clone()))
                .child(
                    div()
                        .text_size(style.type_.small_size)
                        .text_color(p.muted)
                        .child(unfinished_detail(&adding)),
                );
            if self.offers_clean_up(cx) {
                let name = adding.name.clone();
                line = line.child(
                    button(("device-clean-up", i), "Clean up", p.accent, style).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.clean_up(&name, cx)),
                    ),
                );
            }
            part = part.child(line);
        }
        part = match self.adding(cx) {
            Adding::Here => {
                let mut buttons = row().child(
                    button("device-add", "Add a device…", p.accent, style)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_device(cx))),
                );
                if matches!(self.asking, Asking::Waiting(_)) {
                    buttons =
                        buttons.child(button("device-cancel", "Cancel", p.muted, style).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_asking(cx)),
                        ));
                }
                part.child(labelled(&self.device, "Device", style))
                    .child(buttons)
                    .child(hint(style, ADD_ABOUT))
                    .child(hint(style, REMOVE_ABOUT))
            }
            Adding::OnMac => part.child(hint(style, ADD_ON_MAC)),
            Adding::Shared => part
                .child(
                    row().child(
                        button("sync-copy", "Copy link", p.accent, style).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx)),
                        ),
                    ),
                )
                .child(hint(style, SHARED_ABOUT)),
        };
        part.children(note(self.note_at(Part::Devices), style))
    }

    /// The default way in: Cloudflare signs in, pile makes the rest.
    fn cloudflare_part(&self, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let part = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(style, CLOUDFLARE_TITLE));
        if touch::enabled(cx) {
            // The browser takes the phone's screen and pile stops in the back, so nothing
            // would answer the browser's return; the phone joins with the Mac's link.
            return part.child(hint(style, CLOUDFLARE_PHONE));
        }
        let cancel = |id: &'static str| {
            button(id, "Cancel", p.muted, style)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_sign_in(cx)))
        };
        let part = match &self.signing {
            Signing::Idle => part.child(hint(style, CLOUDFLARE_ABOUT)).child(row().child(
                button("cf-sign-in", CLOUDFLARE_TITLE, p.accent, style).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.sign_in(window, cx)),
                ),
            )),
            Signing::Waiting(_) => part
                .child(hint(style, CLOUDFLARE_ABOUT))
                .child(row().child(cancel("cf-cancel-wait"))),
            Signing::Making => part.child(hint(style, CLOUDFLARE_ABOUT)),
            Signing::Choosing(choice) => {
                let mut part = part.child(div().child("Signed in to Cloudflare."));
                if choice.accounts.len() > 1 {
                    part = part.child(hint(style, "Account")).child(row().children(
                        choice.accounts.iter().enumerate().map(|(i, account)| {
                            choose(
                                ("cf-account", i),
                                account.name.clone(),
                                i == choice.account,
                                style,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| this.choose_account(i, cx),
                            ))
                        }),
                    ));
                }
                part = part.child(hint(style, "Bucket"));
                part = match &choice.buckets {
                    None => part.child(hint(style, "Listing the account's buckets…")),
                    Some(buckets) => part.child(
                        row()
                            .child(
                                choose(
                                    "cf-bucket-new",
                                    "New bucket",
                                    choice.bucket == Bucket::New,
                                    style,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| {
                                        this.choose_bucket(Bucket::New, cx)
                                    },
                                )),
                            )
                            .children(buckets.iter().enumerate().map(|(i, name)| {
                                let picked = Bucket::Existing(name.clone());
                                let selected = choice.bucket == picked;
                                choose(("cf-bucket", i), name.clone(), selected, style).on_click(
                                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.choose_bucket(picked.clone(), cx)
                                    }),
                                )
                            })),
                    ),
                };
                part.child(hint(
                    style,
                    match choice.bucket {
                        Bucket::New => "A new bucket, named pile- and eight letters, made near you.",
                        Bucket::Existing(_) => "A bucket that already syncs a pile takes that pile's link instead (Join, below).",
                    },
                ))
                .child(
                    row()
                        .child(button("cf-connect", "Connect", p.accent, style).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.make_bucket(cx)),
                        ))
                        .child(cancel("cf-cancel")),
                )
            }
        };
        part.children(note(self.note_at(Part::Cloudflare), style))
    }

    /// Any S3-compatible bucket, made by hand: what one needs, tested before it's kept.
    fn s3_part(&self, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(style, S3_TITLE))
            .child(row().children(Preset::ALL.map(|preset| {
                choose(preset.id(), preset.name(), preset == self.preset, style).on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.choose_preset(preset, window, cx)
                    }),
                )
            })))
            .child(hint(style, self.preset.hint()))
            .when(self.preset == Preset::R2, |d| {
                d.child(labelled(&self.account, "Account ID", style))
            })
            .child(labelled(&self.endpoint, "Endpoint", style))
            .child(labelled(&self.region, "Region", style))
            .child(labelled(&self.bucket, "Bucket", style))
            .child(labelled(&self.key_id, "Access key ID", style))
            .child(labelled(&self.secret, "Secret", style))
            .child(
                row()
                    .child(
                        button("s3-test", "Test connection", p.accent, style).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.test_bucket(cx)),
                        ),
                    )
                    .child(
                        button("s3-connect", "Connect", p.accent, style).on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.connect_bucket(window, cx),
                        )),
                    ),
            )
            .children(note(self.note_at(Part::S3), style))
    }

    fn agent_section(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let verdict = verdict_line(self.model.read(cx).value().trim(), cx)
            .map(|(text, problem)| (text, if problem { p.danger } else { p.muted }));
        let has_key = agent::has_key(cx);
        section(style, "Agent", agent_about(cx))
            .child(label(style, "Model"))
            .child(hint(style, "Any OpenRouter model id, like z-ai/glm-5.3-flash."))
            .child(field(&self.model, style))
            .children(verdict.map(|(text, color)| div().text_size(style.type_.small_size).text_color(color).child(text)))
            .child(label(style, "Key"))
            .child(hint(style, "From openrouter.ai/keys. Kept in your keychain, never in the pile."))
            .child(field(&self.key, style))
            .child(
                row()
                    .child(button("agent-save", "Save", p.accent, style).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.save_agent(window, cx)),
                    ))
                    .when(has_key, |r| {
                        r.child(button("agent-remove-key", "Remove key", p.danger, style).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| this.remove_key(window, cx)),
                        ))
                    }),
            )
            .children(note(self.agent_note.as_ref(), style))
            .into_any_element()
    }

    fn editor_section(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let vim = crate::vim_keys(cx);
        section(style, "Editor", "How the page takes keys.")
            .child(
                div()
                    .id("editor-vim")
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .child(div().child("Vim keys"))
                    .child(toggle(vim, style))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::toggle_vim(cx);
                        cx.notify();
                    })),
            )
            .child(hint(
                style,
                "Normal, Insert and Visual modes in the page; Esc to Normal.",
            ))
            .into_any_element()
    }

    fn backup_section(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let folder = Settings::load(&self.pile).backup.map(|b| b.folder);
        let status = backup::status(cx);
        let last = match status {
            Some(s) if s.error.is_some() => (
                format!(
                    "Last backup failed: {}",
                    s.error.clone().unwrap_or_default()
                ),
                p.danger,
            ),
            Some(s) => match s.last {
                Some(at) => (
                    format!("Last backup {}.", at.strftime("%Y-%m-%d %H:%M")),
                    p.muted,
                ),
                None => ("No backup yet.".to_owned(), p.muted),
            },
            None => ("No backup yet.".to_owned(), p.muted),
        };
        section(style, "Backup", "Snapshots of the whole pile to a folder: hourly, at the end of the day, and when pile quits.")
            .child(div().child(match &folder {
                Some(folder) => format!("To {}", folder.display()),
                None => "No folder chosen: no backups.".to_owned(),
            }))
            .when(folder.is_some(), |s| s.child(div().text_color(last.1).child(last.0)))
            .child(
                row()
                    .child(button("backup-folder", "Choose folder…", p.accent, style).on_click(
                        cx.listener(|_, _: &ClickEvent, _, cx| backup::choose_folder(cx)),
                    ))
                    .when(folder.is_some(), |r| {
                        r.child(button("backup-now", "Back up now", p.accent, style).on_click(
                            cx.listener(|_, _: &ClickEvent, _, cx| backup::back_up_now(cx)),
                        ))
                    }),
            )
            .into_any_element()
    }
}

// ---- Pieces -----------------------------------------------------------------------------------

fn section(style: &Style, title: &'static str, about: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(style.type_.ui_size).child(title))
        .child(hint(style, about))
}

fn label(style: &Style, text: &'static str) -> gpui_kit::Div {
    div().pt(px(4.)).text_color(style.palette.ink).child(text)
}

fn hint(style: &Style, text: impl Into<SharedString>) -> gpui_kit::Div {
    let text: SharedString = text.into();
    div()
        .text_size(style.type_.small_size)
        .text_color(style.palette.muted)
        .child(text)
}

fn row() -> gpui_kit::Div {
    div().flex().flex_wrap().gap(px(10.)).pt(px(4.))
}

/// A single-line input fills the height it's given, so each sits in a box of one line; on a
/// phone, a finger's height.
fn field(input: &Entity<InputState>, style: &Style) -> gpui_kit::Div {
    field_box(style).child(Input::new(input))
}

/// A field with its name inside the box, before what's typed.
fn labelled(input: &Entity<InputState>, name: &'static str, style: &Style) -> gpui_kit::Div {
    field_box(style)
        .child(
            div()
                .flex_none()
                .w(px(104.))
                .text_size(style.type_.small_size)
                .text_color(style.palette.muted)
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(Input::new(input)))
}

fn field_box(style: &Style) -> gpui_kit::Div {
    div()
        .flex_none()
        .h(px(38.))
        .px_2()
        .flex()
        .items_center()
        .border_1()
        .border_color(style.palette.faint)
        .rounded_md()
}

fn button(
    id: impl Into<ElementId>,
    text: &'static str,
    color: Hsla,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex_none()
        .min_h(px(36.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(color.opacity(0.5))
        .text_color(color)
        .cursor_pointer()
        .hover(|d| d.bg(color.opacity(0.08)))
        .active(|d| d.bg(color.opacity(0.16)))
        .text_size(style.type_.ui_size * 0.85)
        .child(text)
}

/// One of a few: a button that's filled while it's the one chosen.
fn choose(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    selected: bool,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    div()
        .id(id)
        .flex_none()
        .min_h(px(30.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .text_size(style.type_.small_size)
        .map(|d| {
            if selected {
                d.bg(p.accent.opacity(0.14))
                    .border_color(p.accent.opacity(0.7))
                    .text_color(p.accent)
            } else {
                d.border_color(p.faint)
                    .text_color(p.ink)
                    .hover(|d| d.bg(p.faint.opacity(0.2)))
            }
        })
        .child(text.into())
}

fn toggle(on: bool, style: &Style) -> gpui_kit::Div {
    let p = style.palette;
    div()
        .flex_none()
        .w(px(38.))
        .h(px(22.))
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end())
        .bg(if on { p.accent } else { p.faint })
        .child(div().size(px(18.)).rounded_full().bg(p.paper))
}

fn note(note: Option<&Note>, style: &Style) -> Option<gpui_kit::Div> {
    let p = style.palette;
    let (text, problem) = note_line(note)?;
    let color = if problem { p.danger } else { p.muted };
    Some(
        div()
            .text_size(style.type_.small_size)
            .text_color(color)
            .child(text),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_test_says_what_worked_first() {
        let failed = |capability| {
            std::io::Error::other(CheckFailed {
                capability,
                detail: "no".into(),
                left_behind: None,
            })
        };
        assert_eq!(
            test_failure(&failed(Capability::List)),
            "Couldn't list the bucket: no"
        );
        assert_eq!(
            test_failure(&failed(Capability::Write)),
            "Listing works. Couldn't write to the bucket: no"
        );
        assert_eq!(
            test_failure(&failed(Capability::Read)),
            "Listing, writing and write-once (If-None-Match: *) work. Couldn't read back a test write: no"
        );
        assert_eq!(test_failure(&std::io::Error::other("plain")), "plain");
    }

    #[test]
    fn every_preset_fills_an_endpoint_whose_region_it_knows() {
        for preset in Preset::ALL {
            let endpoint = preset.endpoint();
            if !endpoint.is_empty() {
                assert!(
                    Connection::s3(endpoint, "", "pile", "k", "s").is_ok(),
                    "{preset:?}"
                );
                assert_ne!(connection::region_for(endpoint), "auto", "{preset:?}");
            }
        }
        // Each provider's hint says where it stands on write-once.
        for preset in Preset::ALL {
            assert!(preset.hint().contains("If-None-Match"), "{preset:?}");
        }
    }
}
