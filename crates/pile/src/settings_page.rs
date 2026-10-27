//! Settings: sync and backups, the agent's model and key, and on the Mac the editor's keys. One
//! view on both: its own window on the Mac (⌘, or pile → Settings…), a sheet over the page on the
//! iPhone (Settings at the bottom of the panel). Everything applies as soon as it's set; nothing
//! waits for a Save of the whole page.
//!
//! The page is rows: what a thing is on the left, its value or control on the right, one short
//! line under each section's title, one primary button per state, what can't be undone in red.
//!
//! A device that doesn't sync yet sees one way in, Sign in with Cloudflare (pile makes the bucket
//! and this device's key: `pile_sync::cloudflare`), and two quieter ones: joining another device
//! with its link, or any S3-compatible bucket made by hand, tested before it's kept. Choosing one
//! puts its fields in the button's place, with Back. The phone, which can't sign in, joins.
//!
//! A device that syncs shows where, when it last synced, and the devices on the bucket
//! (`pile_sync::devices`). On a bucket pile made with Cloudflare, the Mac adds a device by asking
//! Cloudflare in the browser for a key for that device alone, whose one-time link it copies, and
//! removes one by asking again to delete its key; nothing that could make or delete keys is kept
//! between those moments. A bucket entered by hand has one key, which its link carries, and the
//! page says so. Snapshots to a folder are a row in the same section (pile → Back Up Now makes one).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, Global, Hsla, IntoElement, MouseButton, Pixels, Render,
    ScrollHandle, SharedString, Subscription, Window, WindowBounds, WindowOptions, div, px, size,
};
use jiff::Zoned;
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

/// How a device that doesn't sync yet is getting in: the three ways side by side, or the one
/// chosen in their place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    Choose,
    Join,
    S3,
}

/// One of the S3 fields: its hint shows while it's focused, or a problem is in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S3Field {
    Account,
    Endpoint,
    Region,
    Bucket,
    KeyId,
    Secret,
}

impl S3Field {
    fn name(self) -> &'static str {
        match self {
            S3Field::Account => "Account ID",
            S3Field::Endpoint => "Endpoint",
            S3Field::Region => "Region",
            S3Field::Bucket => "Bucket",
            S3Field::KeyId => "Access key ID",
            S3Field::Secret => "Secret",
        }
    }

    /// What goes in it, for `preset`.
    fn hint(self, preset: Preset) -> &'static str {
        match (self, preset) {
            (S3Field::Account, _) => "On R2's overview in Cloudflare; it fills in the endpoint.",
            (S3Field::Endpoint, Preset::R2) => "Filled in from the account ID.",
            (S3Field::Endpoint, Preset::Aws) => {
                "Names the bucket's region, like https://s3.eu-west-2.amazonaws.com."
            }
            (S3Field::Endpoint, Preset::B2) => {
                "On the bucket's page in Backblaze, like https://s3.us-west-004.backblazeb2.com."
            }
            (S3Field::Endpoint, Preset::Wasabi) => {
                "Names the bucket's region, like https://s3.eu-central-2.wasabisys.com."
            }
            (S3Field::Endpoint, Preset::Other) => "https:// and the host, and its port if it has one.",
            (S3Field::Region, Preset::R2) => "auto on R2.",
            (S3Field::Region, _) => "The bucket's region; it follows the endpoint. Often us-east-1.",
            (S3Field::Bucket, _) => "Lowercase letters, digits, dots and hyphens.",
            (S3Field::KeyId, _) => "From the key you made for this bucket.",
            (S3Field::Secret, _) => "Kept in this device's Keychain, never in the pile.",
        }
    }

    /// The field a problem `Connection::s3` found is in.
    fn of_problem(problem: &str) -> Option<S3Field> {
        if problem.starts_with("The endpoint") {
            Some(S3Field::Endpoint)
        } else if problem.contains("bucket's name") {
            Some(S3Field::Bucket)
        } else if problem.starts_with("A region") {
            Some(S3Field::Region)
        } else if problem.starts_with("The access key ID") {
            Some(S3Field::KeyId)
        } else if problem.starts_with("The secret") {
            Some(S3Field::Secret)
        } else {
            None
        }
    }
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
                "In Cloudflare: R2 → Create bucket, then Manage API tokens → a token with Object Read & Write on it. R2 refuses second writes (If-None-Match), as pile needs."
            }
            Preset::Aws => {
                "The key needs s3:ListBucket, GetObject, PutObject and DeleteObject on the bucket. AWS refuses second writes (If-None-Match), as pile needs."
            }
            Preset::B2 => {
                "Backblaze B2 doesn't honour If-None-Match: *, which pile needs so nothing it wrote is replaced: Test connection will say so."
            }
            Preset::Wasabi => {
                "Wasabi doesn't document If-None-Match: *, which pile needs: Test connection finds out."
            }
            Preset::Other => {
                "Any S3-compatible store over https://: MinIO, Tigris and others. pile needs If-None-Match: * on writes (MinIO and Tigris honour it): Test connection checks."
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
    /// Not syncing yet: the way in chosen.
    way: Way,
    link: Entity<InputState>,
    preset: Preset,
    account: Entity<InputState>,
    endpoint: Entity<InputState>,
    region: Entity<InputState>,
    bucket: Entity<InputState>,
    key_id: Entity<InputState>,
    secret: Entity<InputState>,
    sync_note: Option<(Part, Note)>,
    /// The S3 field the last S3 problem is in.
    s3_problem: Option<S3Field>,
    /// Adding or removing a device.
    asking: Asking,
    /// Add a device… was chosen: the name field shows.
    adding_open: bool,
    /// Waiting on Cloudflare is for adding a device (not removing or cleaning up one).
    asking_to_add: bool,
    /// What will Cloudflare ask for? was chosen: the list shows.
    show_asks: bool,
    /// Disconnect… was chosen: it asks first.
    confirm_disconnect: bool,
    /// The name of the device to add.
    device: Entity<InputState>,
    /// The devices on the bucket, once listed, or why they couldn't be.
    devices: Option<Result<Vec<Device>, String>>,
    /// Where the devices were listed for: listed again when this device connects elsewhere.
    listed_for: Option<String>,
    // Agent.
    model: Entity<InputState>,
    key: Entity<InputState>,
    /// Change was chosen: the model and key fields show.
    agent_open: bool,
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
        let account = field("", String::new(), false, window, cx);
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
        // "Synced 2 minutes ago" stays true while the page is open.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut page = Self {
            pile,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            signing: Signing::Idle,
            way: Way::Choose,
            link: field("pile-sync:…", String::new(), true, window, cx),
            preset,
            account,
            endpoint,
            region,
            bucket: field("my-pile", String::new(), false, window, cx),
            key_id: field("", String::new(), false, window, cx),
            secret: field("", String::new(), true, window, cx),
            sync_note: None,
            s3_problem: None,
            asking: Asking::Idle,
            adding_open: false,
            asking_to_add: false,
            show_asks: false,
            confirm_disconnect: false,
            device: field("like iPhone", String::new(), false, window, cx),
            devices: None,
            listed_for: None,
            model,
            key: field(Self::key_placeholder(cx), String::new(), true, window, cx),
            agent_open: false,
            agent_note: None,
            _observe: observe,
        };
        // A field's hint shows while it's focused.
        for input in page.s3_inputs() {
            let watch = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                    cx.notify();
                }
            });
            page._observe.push(watch);
        }
        page.list_devices(cx);
        page.focus.focus(window, cx);
        page
    }

    fn key_placeholder(cx: &App) -> &'static str {
        if agent::has_key(cx) {
            "Kept in your Keychain"
        } else {
            "sk-or-…"
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }

    fn say(&mut self, part: Part, note: Note, cx: &mut Context<Self>) {
        self.sync_note = Some((part, note));
        self.s3_problem = None;
        cx.notify();
    }

    // ---- What shows ---------------------------------------------------------------------------

    /// Join from another device: the link field in place of the ways in, focused.
    pub fn show_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_way(Way::Join, window, cx);
    }

    /// Another S3 bucket…: the provider and the bucket's fields in place of the ways in, the
    /// first focused.
    pub fn show_s3(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_way(Way::S3, window, cx);
    }

    /// Back: the ways in again.
    pub fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_way(Way::Choose, window, cx);
    }

    fn choose_way(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        self.way = way;
        if self
            .sync_note
            .as_ref()
            .is_some_and(|(part, _)| matches!(part, Part::Cloudflare | Part::Link | Part::S3))
        {
            self.sync_note = None;
        }
        self.s3_problem = None;
        match self.fields(cx).first() {
            Some(first) if way != Way::Choose => {
                first.update(cx, |input, cx| input.focus(window, cx))
            }
            _ => self.focus.focus(window, cx),
        }
        cx.notify();
    }

    /// Add a device…: the new device's name field, focused.
    pub fn show_add_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.adding_open = true;
        self.device
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Cancel under the name field: stops waiting for the browser if it's waiting, else puts the
    /// field away.
    fn cancel_add_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.asking, Asking::Waiting(_)) {
            self.cancel_asking(cx);
            return;
        }
        self.adding_open = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Waiting for the browser to allow adding a device.
    fn asking_to_add_now(&self) -> bool {
        self.asking_to_add
            && matches!(&self.asking, Asking::Waiting(cancel) if !cancel.load(Ordering::Relaxed))
    }

    /// What will Cloudflare ask for?: shows or hides the list of what it will ask.
    pub fn toggle_asks(&mut self, cx: &mut Context<Self>) {
        self.show_asks = !self.show_asks;
        cx.notify();
    }

    /// Change, beside the agent's model: its model and key fields, the model focused.
    pub fn change_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_open = true;
        self.agent_note = None;
        self.model
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Cancel under the agent's fields: put away, the model as it's kept.
    fn close_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_open = false;
        self.agent_note = None;
        let model = agent::endpoint(cx).map_or(agent::DEFAULT_MODEL.to_owned(), |e| e.model);
        self.model
            .update(cx, |input, cx| input.set_value(model, window, cx));
        self.key
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Whether the agent's fields show: chosen with Change, or needed (no key for OpenRouter).
    fn agent_fields_shown(&self, cx: &App) -> bool {
        self.agent_open || needs_key(cx)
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
                    "This build of pile has no Cloudflare sign-in yet (it's built with PILE_CLOUDFLARE_CLIENT_ID). Make the bucket and its key in Cloudflare's dashboard and enter them under Another S3 bucket…"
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
                    "That isn't a sync link. On your other device: Settings → Sync & backup → Add a device…"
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
            self.s3_problem = None;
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
                let problem = error.to_string();
                let field = S3Field::of_problem(&problem);
                self.say(Part::S3, Note::Problem(problem.into()), cx);
                self.s3_problem = field;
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
                    // Disconnecting later starts from the ways in again.
                    this.way = Way::Choose;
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
        self.asking_to_add = false;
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
        self.asking_to_add = true;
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
                this.adding_open = false;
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
                            "Removed {who}'s key: from its next sync, the bucket refuses it. {who} keeps its copy of the pile and the encryption key; what it wrote stays here. If it was lost or stolen, that key still opens what's already in the bucket: to keep what you write next from it, Disconnect, sign in with Cloudflare for a new bucket and add your devices again."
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

    /// Disconnect…: asks first.
    fn ask_disconnect(&mut self, cx: &mut Context<Self>) {
        self.confirm_disconnect = true;
        cx.notify();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.confirm_disconnect = false;
        self.adding_open = false;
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
                // Kept, with a key: back to the one row, "Saved." beside it.
                if saved && agent::has_key(cx) {
                    this.agent_open = false;
                    this.focus.focus(window, cx);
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
        self.s3_shown()
            .into_iter()
            .map(|f| self.s3_input(f).clone())
            .collect()
    }

    /// The S3 fields shown, in order (the account ID only for R2).
    fn s3_shown(&self) -> Vec<S3Field> {
        let mut out = Vec::new();
        if self.preset == Preset::R2 {
            out.push(S3Field::Account);
        }
        out.extend([
            S3Field::Endpoint,
            S3Field::Region,
            S3Field::Bucket,
            S3Field::KeyId,
            S3Field::Secret,
        ]);
        out
    }

    fn s3_input(&self, field: S3Field) -> &Entity<InputState> {
        match field {
            S3Field::Account => &self.account,
            S3Field::Endpoint => &self.endpoint,
            S3Field::Region => &self.region,
            S3Field::Bucket => &self.bucket,
            S3Field::KeyId => &self.key_id,
            S3Field::Secret => &self.secret,
        }
    }

    /// Every S3 field, shown or not.
    fn s3_inputs(&self) -> [Entity<InputState>; 6] {
        [
            &self.account,
            &self.endpoint,
            &self.region,
            &self.bucket,
            &self.key_id,
            &self.secret,
        ]
        .map(Clone::clone)
    }

    /// The fields on screen, in order.
    fn fields(&self, cx: &App) -> Vec<Entity<InputState>> {
        let mut out = Vec::new();
        if sync::status(cx).place.is_none() {
            if matches!(self.signing, Signing::Idle) {
                match self.way {
                    Way::Join => out.push(self.link.clone()),
                    Way::Choose if touch::enabled(cx) => out.push(self.link.clone()),
                    Way::S3 => out.extend(self.s3_fields()),
                    Way::Choose => {}
                }
            }
        } else if matches!(self.adding(cx), Adding::Here) && self.adding_open {
            out.push(self.device.clone());
        }
        if self.agent_fields_shown(cx) {
            out.extend([self.model.clone(), self.key.clone()]);
        }
        out
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let phone = touch::enabled(cx);

        let mut sections: Vec<AnyElement> = vec![
            self.sync_section(&style, window, cx),
            self.agent_section(&style, window, cx),
        ];
        if !phone {
            sections.push(self.editor_section(&style, cx));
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
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink)
                    .child("Settings"),
            )
            .child(
                text_button("settings-done", "Done", p.accent, &style)
                    .font_weight(FontWeight::SEMIBOLD)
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
            .text_size(style.type_.ui_size)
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
                            .gap(px(36.))
                            .px(style.space.chrome * 2.)
                            .pt(px(if phone { 20. } else { 12. }))
                            .pb(px(if phone { 120. } else { 40. }))
                            .max_w(px(620.))
                            .children(sections),
                    ),
            )
    }
}

// ---- What it says -----------------------------------------------------------------------------

/// The line under where this device syncs: (text, whether it's a problem). A sync that skipped
/// anything says so, with the first thing it skipped, until a later one goes through clean.
fn sync_line(status: &sync::Status, now: &Zoned) -> (String, bool) {
    match (&status.last, status.running) {
        (_, true) => ("Syncing…".into(), false),
        (Some(Ok(synced)), _) => {
            let when = ago(&synced.at, now);
            match synced.problems.as_slice() {
                [] => (format!("Synced {when}"), false),
                [only] => (format!("Synced {when}, with a problem: {only}"), true),
                [first, ..] => (
                    format!(
                        "Synced {when}, with {} problems. The first: {first}",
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

/// When `at` was, from `now`: "just now", "2 minutes ago", "at 14:05" earlier today, else the day.
fn ago(at: &Zoned, now: &Zoned) -> String {
    let seconds = now.timestamp().as_second() - at.timestamp().as_second();
    match seconds / 60 {
        ..1 => "just now".into(),
        1 => "a minute ago".into(),
        minutes @ 2..60 => format!("{minutes} minutes ago"),
        _ if at.date() == now.date() => format!("at {}", at.strftime("%H:%M")),
        _ => format!("on {}", at.strftime("%b %-d at %H:%M")),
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

/// Whether threads go to OpenRouter (or nowhere yet), rather than an endpoint set by hand.
fn openrouter(cx: &App) -> bool {
    agent::endpoint(cx).is_none_or(|e| e.kind() == pile_agent::endpoint::Kind::OpenRouter)
}

/// Whether threads still need an OpenRouter key: the agent's fields show until there is one.
fn needs_key(cx: &App) -> bool {
    !agent::has_key(cx) && openrouter(cx)
}

/// The line under the Agent section's title: OpenRouter's promise, or, for an endpoint set in
/// `.pile/settings.json` by hand (a server on this Mac, say), what pile knows of it and no more.
fn agent_about(cx: &App) -> String {
    match agent::endpoint(cx).filter(|e| e.kind() != pile_agent::endpoint::Kind::OpenRouter) {
        Some(endpoint) => format!(
            "Threads go to {} (`agent.base_url` in .pile/settings.json). Saving here sends them to \
             OpenRouter instead.",
            endpoint.destination()
        ),
        None => AGENT_LINE.into(),
    }
}

/// The agent's row: where threads go, and the model.
fn agent_label(cx: &App) -> String {
    let model = agent::endpoint(cx).map_or(agent::DEFAULT_MODEL.to_owned(), |e| e.model);
    if openrouter(cx) {
        format!("OpenRouter · {model}")
    } else {
        format!("Your endpoint · {model}")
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

/// `path` with the home folder as `~`.
fn tilde(path: &std::path::Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    match home.as_deref().and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Where this device syncs, as its row names it: the provider, then the bucket (or the folder).
/// A bucket pile made with Cloudflare is R2's, wherever its endpoint points.
fn place_label(connection: &Connection) -> String {
    if connection.minted.is_some() && !connection.bucket.is_empty() {
        return format!("Cloudflare R2 · {}", connection.bucket);
    }
    if let Some(path) = connection.endpoint.strip_prefix("file://") {
        return format!("Folder · {}", tilde(std::path::Path::new(path)));
    }
    let host = connection
        .endpoint
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or_default();
    let provider = if host.ends_with(".r2.cloudflarestorage.com") {
        "Cloudflare R2"
    } else if host.ends_with(".amazonaws.com") {
        "AWS S3"
    } else if host.ends_with(".backblazeb2.com") {
        "Backblaze B2"
    } else if host.ends_with(".wasabisys.com") {
        "Wasabi"
    } else {
        host
    };
    format!("{provider} · {}", connection.bucket)
}

const SYNC_TITLE_MAC: &str = "Sync & backup";
const SYNC_TITLE_PHONE: &str = "Sync";
const SYNC_LINE_MAC: &str = "Your notes on all your devices. They're encrypted on this Mac before they leave it, and only your devices have the key, so Cloudflare stores them but can't read them.";
const SYNC_LINE_PHONE: &str = "Your notes on all your devices. They're encrypted on this iPhone before they leave it, and only your devices have the key, so Cloudflare stores them but can't read them.";
const ASKS_LINK: &str = "What will Cloudflare ask for?";
const ASKS_INTRO: &str = "Cloudflare will ask you to allow pile to:";
const SIGN_IN_ASKS: [&str; 3] = [
    "See your account names (Account Settings Read), so you can pick one.",
    "Manage R2 storage (Workers R2 Storage Write), to make a storage bucket for your notes and protect its history from being deleted.",
    "Create API tokens (Account API Tokens Write), to give this Mac a key that opens only that bucket. This permission could make other keys too, so pile uses it only while you sign in and gives it back straight after.",
];
const ADD_ASKS: [&str; 2] = [
    "Create API tokens (Account API Tokens Write), to give the new device its own key to this bucket.",
    "Manage R2 storage (Workers R2 Storage Write), to protect the new device's notes from being deleted.",
];
const ASKS_AFTER: &str = "Pile keeps none of these permissions after you're signed in.";
const CLOUDFLARE_TITLE: &str = "Sign in with Cloudflare";
const JOIN_TITLE: &str = "Join from another device";
const JOIN_ABOUT: &str =
    "On a device that syncs: Settings → Sync & backup → Add a device… (or Copy link). Paste its link here.";
const JOIN_PHONE: &str = "On your Mac: Settings → Sign in with Cloudflare, then Add a device… for this iPhone. Paste its link here.";
const S3_TITLE: &str = "Another S3 bucket…";
const DEVICES_TITLE: &str = "Devices";
const ADD_TITLE: &str = "Add a device…";
const ADD_ABOUT: &str = "Cloudflare asks in your browser, then pile copies a link with a key for that device alone: paste it into Settings there, once.";
const ADD_ON_MAC: &str =
    "Add or remove a device on your Mac (Settings → Sync & backup): Cloudflare asks you there.";
const SHARED_TITLE: &str = "Every device shares this key";
const SHARED_ABOUT: &str = "This bucket's key was entered by hand, so pile can't make one for each device: every device that joins with the link shares it.";
const DISCONNECT_ASK: &str =
    "Stop syncing on this device? The pile stays here and in the bucket.";
const LISTING: &str = "Listing the devices…";
const SNAPSHOTS_TITLE: &str = "Snapshots to a folder";
const AGENT_LINE: &str = "Only providers that keep nothing. Key in your Keychain.";
const KEY_PROMPT: &str = "Threads need an OpenRouter key, from openrouter.ai/keys.";
const EDITOR_LINE: &str = "How the page takes keys.";
const VIM_ABOUT: &str = "Normal, Insert and Visual modes.";

/// How this device adds another.
enum Adding {
    /// It asks Cloudflare for a key for the new device (a Mac whose own key pile made).
    Here,
    /// Its key is pile's, but asking Cloudflare happens on the Mac.
    OnMac,
    /// The bucket's one key goes in the link.
    Shared,
}

/// What the devices list says of an add that didn't finish, under the device's name.
fn unfinished_detail(adding: &connection::Unfinished) -> String {
    format!(
        "adding it didn't finish: a key named \"{}\" may be left in Cloudflare",
        adding.name
    )
}

/// A device's name on its row: this one says so.
fn device_name(device: &Device) -> String {
    if device.this {
        format!("{} (this one)", device.name)
    } else {
        device.name.clone()
    }
}

/// What the devices list says of a device, under its name: its key, and for this one the writer
/// its changes are signed as.
fn device_detail(device: &Device, writer: &str) -> String {
    let key = match &device.key {
        Key::Own { name, .. } => format!("its own key, {name}"),
        Key::Invited { name, .. } => format!("added, not joined yet · {name}"),
        Key::Shared if device.this => "the bucket's one key".into(),
        Key::Shared => "shares another device's key, so it can't be removed alone".into(),
    };
    if device.this {
        format!("{key} · writes as {writer}")
    } else {
        key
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

    /// The S3 problem shown under its field, if the last S3 note is one.
    fn field_problem(&self) -> Option<(S3Field, SharedString)> {
        match (self.s3_problem, self.note_at(Part::S3)) {
            (Some(field), Some(Note::Problem(text))) => Some((field, text.clone())),
            _ => None,
        }
    }

    /// The snapshots row's fact: off, or where they go and the last one.
    fn snapshots_fact(&self, cx: &App) -> (String, bool) {
        let Some(folder) = Settings::load(&self.pile).backup.map(|b| b.folder) else {
            return ("Off".into(), false);
        };
        let place = tilde(&folder);
        match backup::status(cx) {
            Some(status) if status.error.is_some() => (
                format!(
                    "{place} · the last one failed: {}",
                    status.error.clone().unwrap_or_default()
                ),
                true,
            ),
            Some(status) if status.last.is_some() => {
                let at = status.last.unwrap_or_default();
                let now = pile_core::time::now();
                let at = at.to_zoned(now.time_zone().clone());
                (format!("{place} · last one {}", ago(&at, &now)), false)
            }
            _ => (format!("{place} · none yet"), false),
        }
    }

    /// The words on the page now, section by section, in order (what a screen reader or a test
    /// reads).
    pub fn visible_text(&self, cx: &App) -> String {
        let phone = touch::enabled(cx);
        let mut out = vec![
            if phone { SYNC_TITLE_PHONE } else { SYNC_TITLE_MAC }.to_owned(),
            if phone { SYNC_LINE_PHONE } else { SYNC_LINE_MAC }.to_owned(),
        ];
        let note = |part: Part, out: &mut Vec<String>| {
            out.extend(note_line(self.note_at(part)).map(|n| n.0.to_string()));
        };
        match sync::connection(cx) {
            Some(connection) => {
                let status = sync::status(cx);
                out.push(place_label(&connection));
                out.push(sync_line(&status, &pile_core::time::now()).0);
                out.push("Sync now".into());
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
                                device_name(device),
                                device_detail(device, self.pile.writer())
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
                    Adding::Here if self.adding_open => {
                        out.extend(["Name".into(), ADD_ABOUT.into(), "Add".into(), "Cancel".into()])
                    }
                    Adding::Here => out.push(ADD_TITLE.into()),
                    Adding::OnMac => out.push(ADD_ON_MAC.into()),
                    Adding::Shared => out.extend([
                        SHARED_TITLE.into(),
                        SHARED_ABOUT.into(),
                        "Copy link".into(),
                    ]),
                }
                if self.asking_to_add_now() {
                    push_asks(&mut out, &ADD_ASKS);
                }
                note(Part::Devices, &mut out);
                if self.confirm_disconnect {
                    out.extend([DISCONNECT_ASK.into(), "Disconnect".into(), "Cancel".into()]);
                } else {
                    out.push("Disconnect…".into());
                }
            }
            None => match &self.signing {
                Signing::Waiting(cancel) => {
                    note(Part::Cloudflare, &mut out);
                    if !cancel.load(Ordering::Relaxed) {
                        push_asks(&mut out, &SIGN_IN_ASKS);
                    }
                    out.push("Cancel".into());
                }
                Signing::Making => note(Part::Cloudflare, &mut out),
                Signing::Choosing(choice) => {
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
                    match &choice.buckets {
                        Some(buckets) => {
                            out.push(format!("Bucket: New bucket, {}", buckets.join(", ")))
                        }
                        None => out.push("Listing the account's buckets…".into()),
                    }
                    out.push(bucket_hint(&choice.bucket).into());
                    out.extend(["Connect".into(), "Cancel".into()]);
                    note(Part::Cloudflare, &mut out);
                }
                Signing::Idle => match self.way {
                    Way::Choose if !phone => {
                        out.push(CLOUDFLARE_TITLE.into());
                        out.push(ASKS_LINK.into());
                        if self.show_asks {
                            push_asks(&mut out, &SIGN_IN_ASKS);
                        }
                        out.push(format!("or {JOIN_TITLE} · {S3_TITLE}"));
                        note(Part::Cloudflare, &mut out);
                    }
                    Way::Choose | Way::Join => {
                        let phone_choose = phone && self.way == Way::Choose;
                        out.push(JOIN_TITLE.into());
                        out.push(if phone { JOIN_PHONE } else { JOIN_ABOUT }.into());
                        out.extend(["Link".into(), "Join".into()]);
                        if !phone_choose {
                            out.push("Back".into());
                        }
                        note(Part::Link, &mut out);
                        if phone_choose {
                            out.push(format!("or {S3_TITLE}"));
                        }
                    }
                    Way::S3 => {
                        out.push(S3_TITLE.trim_end_matches('…').into());
                        out.push(
                            Preset::ALL
                                .iter()
                                .map(|p| p.name())
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                        out.push(self.preset.hint().into());
                        let problem = self.field_problem();
                        for field in self.s3_shown() {
                            out.push(field.name().into());
                            if let Some((_, text)) = problem.as_ref().filter(|(f, _)| *f == field) {
                                out.push(text.to_string());
                            }
                        }
                        out.extend(["Test connection".into(), "Connect".into(), "Back".into()]);
                        if problem.is_none() {
                            note(Part::S3, &mut out);
                        }
                    }
                },
            },
        }
        if !phone {
            out.push(format!("{SNAPSHOTS_TITLE} — {}", self.snapshots_fact(cx).0));
        }
        out.push("Agent".into());
        out.push(agent_about(cx));
        if self.agent_fields_shown(cx) {
            if needs_key(cx) {
                out.push(KEY_PROMPT.into());
            }
            out.push("Model".into());
            out.extend(verdict_line(self.model.read(cx).value().trim(), cx).map(|v| v.0));
            out.extend(["Key".into(), "Save".into()]);
            if agent::has_key(cx) {
                out.push("Remove key".into());
            }
            if self.agent_open && !needs_key(cx) {
                out.push("Cancel".into());
            }
        } else {
            out.push(agent_label(cx));
            out.extend(self.kept_model_problem(cx));
            out.push("Change".into());
        }
        out.extend(note_line(self.agent_note.as_ref()).map(|n| n.0.to_string()));
        if !phone {
            out.extend([
                "Editor".into(),
                EDITOR_LINE.into(),
                "Vim keys".into(),
                format!("{VIM_ABOUT} See the keys"),
            ]);
        }
        out.join("\n")
    }

    /// The kept model's problem, if no zero-retention provider runs it as threads need.
    fn kept_model_problem(&self, cx: &App) -> Option<String> {
        let model = agent::endpoint(cx).filter(|_| openrouter(cx))?.model;
        verdict_line(&model, cx)
            .filter(|(_, problem)| *problem)
            .map(|(text, _)| text)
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

/// What the bucket chosen after signing in will be.
fn bucket_hint(bucket: &Bucket) -> &'static str {
    match bucket {
        Bucket::New => "A new bucket, named pile- and eight letters, made near you.",
        Bucket::Existing(_) => {
            "A bucket that already syncs a pile takes that pile's link instead (Join from another device)."
        }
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

    fn sync_section(&self, style: &Style, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let phone = touch::enabled(cx);
        let title = if phone { SYNC_TITLE_PHONE } else { SYNC_TITLE_MAC };
        let mut section = section(style, title, if phone { SYNC_LINE_PHONE } else { SYNC_LINE_MAC });
        section = match sync::connection(cx) {
            Some(connection) => self.connected_part(section, &connection, style, window, cx),
            None => section.child(self.way_in(style, window, cx)),
        };
        if !phone {
            section = section.child(div().pt(px(8.)).child(self.snapshots_row(style, cx)));
        }
        section.into_any_element()
    }

    /// Not syncing yet: the ways in, or the one chosen, or signing in with Cloudflare.
    fn way_in(&self, style: &Style, window: &Window, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let phone = touch::enabled(cx);
        let part = div().flex().flex_col().gap(px(12.));
        match &self.signing {
            Signing::Waiting(cancel) => part
                .children(note(self.note_at(Part::Cloudflare), style))
                .when(!cancel.load(Ordering::Relaxed), |part| {
                    part.child(asks(style, &SIGN_IN_ASKS))
                })
                .child(
                buttons().child(
                    secondary("cf-cancel-wait", "Cancel", style)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_sign_in(cx))),
                ),
            ),
            Signing::Making => part.children(note(self.note_at(Part::Cloudflare), style)),
            Signing::Choosing(choice) => part
                .child(self.choosing(choice, style, cx))
                .children(note(self.note_at(Part::Cloudflare), style)),
            Signing::Idle => match self.way {
                Way::Choose if !phone => part
                    .child(buttons().child(
                        primary("cf-sign-in", CLOUDFLARE_TITLE, style).on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.sign_in(window, cx),
                        )),
                    ))
                    .child(
                        quiet(style).child(
                            text_button("cf-asks", ASKS_LINK, p.muted, style).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_asks(cx)),
                            ),
                        ),
                    )
                    .when(self.show_asks, |part| part.child(asks(style, &SIGN_IN_ASKS)))
                    .child(
                        quiet(style)
                            .child("or")
                            .child(text_button("way-join", JOIN_TITLE, p.accent, style).on_click(
                                cx.listener(|this, _: &ClickEvent, window, cx| this.show_join(window, cx)),
                            ))
                            .child("·")
                            .child(text_button("way-s3", S3_TITLE, p.accent, style).on_click(
                                cx.listener(|this, _: &ClickEvent, window, cx| this.show_s3(window, cx)),
                            )),
                    )
                    .children(note(self.note_at(Part::Cloudflare), style)),
                Way::Choose | Way::Join => self.join_part(part, style, window, cx),
                Way::S3 => self.s3_part(part, style, window, cx),
            },
        }
    }

    /// Join from another device: the link it copied.
    fn join_part(
        &self,
        part: gpui_kit::Div,
        style: &Style,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let p = style.palette;
        let phone = touch::enabled(cx);
        // The phone can't sign in: joining is its way in, the other one beside it.
        let phone_choose = phone && self.way == Way::Choose;
        let back = self.back_button(style, cx);
        let other = text_button("way-s3", S3_TITLE, p.accent, style).on_click(cx.listener(
            |this, _: &ClickEvent, window, cx| this.show_s3(window, cx),
        ));
        part.child(subtitle(style, JOIN_TITLE))
            .child(fact(style, if phone { JOIN_PHONE } else { JOIN_ABOUT }, p.muted))
            .child(group(
                style,
                vec![field_row(style, "Link", &self.link, window, cx, Vec::new())],
            ))
            .child(
                buttons()
                    .child(primary("sync-join", "Join", style).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.join(window, cx)),
                    ))
                    .when(!phone_choose, |b| b.child(back)),
            )
            .children(note(self.note_at(Part::Link), style))
            .when(phone_choose, |part| part.child(quiet(style).child("or").child(other)))
    }

    fn back_button(&self, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        text_button("way-back", "Back", style.palette.muted, style)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.back(window, cx)))
    }

    /// Signed in with Cloudflare: which account and which bucket.
    fn choosing(&self, choice: &Choice, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let mut part = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(subtitle(style, "Signed in to Cloudflare."));
        if choice.accounts.len() > 1 {
            part = part.child(fact(style, "Account", p.muted)).child(chips().children(
                choice.accounts.iter().enumerate().map(|(i, account)| {
                    choose(("cf-account", i), account.name.clone(), i == choice.account, style)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.choose_account(i, cx)
                        }))
                }),
            ));
        }
        part = part.child(fact(style, "Bucket", p.muted));
        part = match &choice.buckets {
            None => part.child(fact(style, "Listing the account's buckets…", p.muted)),
            Some(buckets) => part.child(
                chips()
                    .child(
                        choose("cf-bucket-new", "New bucket", choice.bucket == Bucket::New, style)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.choose_bucket(Bucket::New, cx)
                            })),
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
        part.child(fact(style, bucket_hint(&choice.bucket), p.muted)).child(
            buttons()
                .child(primary("cf-connect", "Connect", style).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.make_bucket(cx)),
                ))
                .child(
                    text_button("cf-cancel", "Cancel", p.muted, style)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_sign_in(cx))),
                ),
        )
    }

    /// Another S3 bucket…: where it is, its fields, tested before it's kept.
    fn s3_part(
        &self,
        part: gpui_kit::Div,
        style: &Style,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let p = style.palette;
        let problem = self.field_problem();
        let rows: Vec<AnyElement> = self
            .s3_shown()
            .into_iter()
            .map(|field| {
                let input = self.s3_input(field);
                let mut below = Vec::new();
                if let Some((_, text)) = problem.as_ref().filter(|(f, _)| *f == field) {
                    below.push((text.clone(), p.danger));
                }
                if input.focus_handle(cx).is_focused(window) || !below.is_empty() {
                    below.push((field.hint(self.preset).into(), p.muted));
                }
                field_row(style, field.name(), input, window, cx, below)
            })
            .collect();
        let back = self.back_button(style, cx);
        part.child(subtitle(style, S3_TITLE.trim_end_matches('…')))
            .child(chips().children(Preset::ALL.map(|preset| {
                choose(preset.id(), preset.name(), preset == self.preset, style).on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.choose_preset(preset, window, cx)
                    }),
                )
            })))
            .child(fact(style, self.preset.hint(), p.muted))
            .child(group(style, rows))
            .child(
                buttons()
                    .child(
                        secondary("s3-test", "Test connection", style)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.test_bucket(cx))),
                    )
                    .child(primary("s3-connect", "Connect", style).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.connect_bucket(window, cx),
                    )))
                    .child(back),
            )
            .when(problem.is_none(), |part| {
                part.children(note(self.note_at(Part::S3), style))
            })
    }

    /// Syncing: where and when, the devices, and Disconnect….
    fn connected_part(
        &self,
        section: gpui_kit::Div,
        connection: &Connection,
        style: &Style,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let p = style.palette;
        let status = sync::status(cx);
        let (line, problem) = sync_line(&status, &pile_core::time::now());
        let place = row_item(
            style,
            div().child(place_label(connection)),
            Some((line.into(), if problem { p.danger } else { p.muted })),
            Some(
                primary("sync-now", "Sync now", style)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| sync::sync_now(cx)))
                    .into_any_element(),
            ),
        );
        let disconnect = if self.confirm_disconnect {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(DISCONNECT_ASK)
                .child(
                    buttons()
                        .child(danger_button("sync-disconnect", "Disconnect", style).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.disconnect(cx)),
                        ))
                        .child(
                            text_button("sync-disconnect-cancel", "Cancel", p.muted, style).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.confirm_disconnect = false;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
        } else {
            buttons().child(
                text_button("sync-disconnect-ask", "Disconnect…", p.danger, style)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_disconnect(cx))),
            )
        };
        section
            .child(group(style, vec![place.into_any_element()]))
            .children(note(self.note_at(Part::Connected), style))
            .child(self.devices_part(style, window, cx))
            .child(disconnect)
    }

    /// The devices on the bucket, adding one and removing one.
    fn devices_part(&self, style: &Style, window: &Window, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let mut rows: Vec<AnyElement> = Vec::new();
        match &self.devices {
            None => rows.push(row_item(style, fact(style, LISTING, p.muted), None, None).into_any_element()),
            Some(Err(e)) => rows.push(
                row_item(style, fact(style, e.clone(), p.danger), None, None).into_any_element(),
            ),
            Some(Ok(devices)) => {
                for (i, device) in devices.iter().enumerate() {
                    let remove = device
                        .key
                        .token()
                        .filter(|_| self.offers_remove(device, cx))
                        .map(|(token, _)| {
                            let token = token.to_owned();
                            text_button(("device-remove", i), "Remove", p.danger, style)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.remove_device(&token, window, cx)
                                }))
                                .into_any_element()
                        });
                    let name = div()
                        .flex()
                        .gap(px(6.))
                        .child(device.name.clone())
                        .when(device.this, |d| {
                            d.child(div().text_color(p.muted).child("(this one)"))
                        });
                    let detail = device_detail(device, self.pile.writer());
                    rows.push(
                        row_item(style, name, Some((detail.into(), p.muted)), remove)
                            .into_any_element(),
                    );
                }
            }
        }
        for (i, adding) in self.unfinished(cx).into_iter().enumerate() {
            let clean = self.offers_clean_up(cx).then(|| {
                let name = adding.name.clone();
                text_button(("device-clean-up", i), "Clean up", p.accent, style)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.clean_up(&name, cx)))
                    .into_any_element()
            });
            rows.push(
                row_item(
                    style,
                    div().child(adding.device.clone()),
                    Some((unfinished_detail(&adding).into(), p.muted)),
                    clean,
                )
                .into_any_element(),
            );
        }
        match self.adding(cx) {
            Adding::Here if self.adding_open => {
                rows.push(field_row(
                    style,
                    "Name",
                    &self.device,
                    window,
                    cx,
                    vec![(ADD_ABOUT.into(), p.muted)],
                ));
                rows.push(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .child(
                            buttons()
                                .child(primary("device-add", "Add", style).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.add_device(cx)),
                                ))
                                .child(text_button("device-cancel", "Cancel", p.muted, style).on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.cancel_add_device(window, cx)
                                    }),
                                )),
                        )
                        .into_any_element(),
                );
            }
            Adding::Here => rows.push(
                row_item(
                    style,
                    text_button("device-add-open", ADD_TITLE, p.accent, style).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.show_add_device(window, cx)
                        }),
                    ),
                    None,
                    None,
                )
                .into_any_element(),
            ),
            Adding::OnMac => rows.push(
                row_item(style, fact(style, ADD_ON_MAC, p.muted), None, None).into_any_element(),
            ),
            Adding::Shared => rows.push(
                row_item(
                    style,
                    div().child(SHARED_TITLE),
                    Some((SHARED_ABOUT.into(), p.muted)),
                    Some(
                        secondary("sync-copy", "Copy link", style)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx)))
                            .into_any_element(),
                    ),
                )
                .into_any_element(),
            ),
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(overline(style, DEVICES_TITLE))
            .child(group(style, rows))
            .when(self.asking_to_add_now(), |d| d.child(asks(style, &ADD_ASKS)))
            .children(note(self.note_at(Part::Devices), style))
    }

    /// Snapshots to a folder: off or where, the last one, and choosing the folder. pile → Back
    /// Up Now makes one at once.
    fn snapshots_row(&self, style: &Style, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = style.palette;
        let chosen = Settings::load(&self.pile).backup.is_some();
        let (text, problem) = self.snapshots_fact(cx);
        group(
            style,
            vec![
                row_item(
                    style,
                    div().child(SNAPSHOTS_TITLE),
                    Some((text.into(), if problem { p.danger } else { p.muted })),
                    Some(
                        secondary(
                            "backup-folder",
                            if chosen { "Change…" } else { "Choose…" },
                            style,
                        )
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| backup::choose_folder(cx)))
                        .into_any_element(),
                    ),
                )
                .into_any_element(),
            ],
        )
    }

    fn agent_section(&self, style: &Style, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let mut section = section(style, "Agent", agent_about(cx));
        if self.agent_fields_shown(cx) {
            let needs = needs_key(cx);
            let verdict = verdict_line(self.model.read(cx).value().trim(), cx)
                .map(|(text, problem)| (text.into(), if problem { p.danger } else { p.muted }));
            let rows = vec![
                field_row(style, "Model", &self.model, window, cx, verdict.into_iter().collect()),
                field_row(style, "Key", &self.key, window, cx, Vec::new()),
            ];
            let mut actions = buttons().child(primary("agent-save", "Save", style).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.save_agent(window, cx)),
            ));
            if agent::has_key(cx) {
                actions = actions.child(
                    text_button("agent-remove-key", "Remove key", p.danger, style).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.remove_key(window, cx)),
                    ),
                );
            }
            if self.agent_open && !needs {
                actions = actions.child(
                    text_button("agent-cancel", "Cancel", p.muted, style).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.close_agent(window, cx),
                    )),
                );
            }
            section = section
                .when(needs, |s| s.child(div().child(KEY_PROMPT)))
                .child(group(style, rows))
                .child(actions);
        } else {
            let problem = self.kept_model_problem(cx).map(|t| (t.into(), p.danger));
            let change = secondary("agent-change", "Change", style)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.change_agent(window, cx)));
            section = section.child(group(
                style,
                vec![
                    row_item(
                        style,
                        div().child(agent_label(cx)),
                        problem,
                        Some(change.into_any_element()),
                    )
                    .into_any_element(),
                ],
            ));
        }
        section
            .children(note(self.agent_note.as_ref(), style))
            .into_any_element()
    }

    fn editor_section(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let vim = crate::vim_keys(cx);
        let label = div().flex().flex_col().child("Vim keys").child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .text_size(fine(style))
                .text_color(p.muted)
                .child(VIM_ABOUT)
                .child(
                    text_button("editor-see-keys", "See the keys", p.accent, style)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| crate::shortcuts::open_vim(cx))),
                ),
        );
        let switch = div()
            .id("editor-vim")
            .cursor_pointer()
            .child(toggle(vim, style))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                crate::toggle_vim(cx);
                cx.notify();
            }));
        section(style, "Editor", EDITOR_LINE)
            .child(group(
                style,
                vec![row_item(style, label, None, Some(switch.into_any_element())).into_any_element()],
            ))
            .into_any_element()
    }
}

// ---- Pieces -----------------------------------------------------------------------------------

/// The size of secondary facts: a device's key, when it synced, a field's hint.
fn fine(style: &Style) -> Pixels {
    style.type_.ui_size * 0.8125
}

/// A section: its title, and one short line under it.
fn section(style: &Style, title: &'static str, line: impl Into<SharedString>) -> gpui_kit::Div {
    let p = style.palette;
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(style.type_.ui_size * 1.125)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().text_color(p.muted).child(line.into())),
        )
}

/// The name of a part of a section, over it.
fn subtitle(style: &Style, text: &'static str) -> gpui_kit::Div {
    div()
        .font_weight(FontWeight::MEDIUM)
        .text_color(style.palette.ink)
        .child(text)
}

/// A small capital label over a group (DEVICES).
fn overline(style: &Style, text: &'static str) -> gpui_kit::Div {
    div()
        .pt(px(4.))
        .text_size(fine(style))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.palette.muted)
        .child(text.to_uppercase())
}

/// A secondary fact, on its own line.
fn fact(style: &Style, text: impl Into<SharedString>, color: Hsla) -> gpui_kit::Div {
    let text: SharedString = text.into();
    div().text_size(fine(style)).text_color(color).child(text)
}

/// What Cloudflare will ask pile for, and why, in plain words.
fn asks(style: &Style, items: &[&'static str]) -> gpui_kit::Div {
    let p = style.palette;
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(fact(style, ASKS_INTRO, p.muted))
        .children(items.iter().map(|item| {
            div()
                .flex()
                .gap(px(6.))
                .pl(px(4.))
                .text_size(fine(style))
                .text_color(p.muted)
                .child(div().flex_none().child("•"))
                .child(div().flex_1().min_w_0().child(*item))
        }))
        .child(fact(style, ASKS_AFTER, p.muted))
}

fn push_asks(out: &mut Vec<String>, items: &[&str]) {
    out.push(ASKS_INTRO.into());
    out.extend(items.iter().map(|item| format!("• {item}")));
    out.push(ASKS_AFTER.into());
}

/// Rows in a rounded box, a hairline between each.
fn group(style: &Style, rows: Vec<AnyElement>) -> gpui_kit::Div {
    let p = style.palette;
    div()
        .flex()
        .flex_col()
        .rounded_lg()
        .border_1()
        .border_color(p.faint.opacity(0.5))
        .bg(p.faint.opacity(0.07))
        .children(rows.into_iter().enumerate().map(|(i, row)| {
            div()
                .when(i > 0, |d| d.border_t_1().border_color(p.faint.opacity(0.35)))
                .child(row)
        }))
}

/// A row: what it is on the left, a secondary fact under that, its control on the right.
fn row_item(
    style: &Style,
    label: impl IntoElement,
    under: Option<(SharedString, Hsla)>,
    control: Option<AnyElement>,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(14.))
        .py(px(9.))
        .min_h(px(46.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(label)
                .children(under.map(|(text, color)| fact(style, text, color))),
        )
        .children(control.map(|control| div().flex_none().child(control)))
}

/// A field as a group's row: its name on the left, what's typed on the right, and lines under it
/// (a hint while it's focused, a problem in it). A single-line input fills the height it's given,
/// so it sits in a box of one line; on a phone, a finger's height.
fn field_row(
    style: &Style,
    name: &'static str,
    input: &Entity<InputState>,
    window: &Window,
    cx: &App,
    below: Vec<(SharedString, Hsla)>,
) -> AnyElement {
    let p = style.palette;
    let focused = input.focus_handle(cx).is_focused(window);
    let phone = touch::enabled(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(14.))
        .py(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child({
                    // A click on its name focuses the field, as a label's does.
                    let input = input.clone();
                    div()
                        .flex_none()
                        .w(px(if phone { 92. } else { 116. }))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            input.update(cx, |input, cx| input.focus(window, cx))
                        })
                        .child(name)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(if phone { 44. } else { 34. }))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded_md()
                        .border_1()
                        .border_color(if focused { p.accent.opacity(0.8) } else { p.faint.opacity(0.7) })
                        .bg(p.paper)
                        .child(Input::new(input)),
                ),
        )
        .children(below.into_iter().map(|(text, color)| {
            div()
                .pl(px(if phone { 104. } else { 128. }))
                .child(fact(style, text, color))
        }))
        .into_any_element()
}

/// Buttons side by side.
fn buttons() -> gpui_kit::Div {
    div().flex().flex_wrap().items_center().gap(px(16.))
}

/// The quiet line of other ways: "or" and links.
fn quiet(style: &Style) -> gpui_kit::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .text_color(style.palette.muted)
}

/// The one button a state leads with.
fn primary(
    id: impl Into<ElementId>,
    text: &'static str,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    div()
        .id(id)
        .flex_none()
        .h(px(34.))
        .px(px(16.))
        .flex()
        .items_center()
        .rounded_md()
        .bg(p.accent)
        .text_color(p.paper)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|d| d.opacity(0.88))
        .active(|d| d.opacity(0.75))
        .child(text)
}

/// A button beside the primary one, or a row's own.
fn secondary(
    id: impl Into<ElementId>,
    text: &'static str,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    outlined(id, text, style.palette.ink, style)
}

/// What can't be undone, once asked.
fn danger_button(
    id: impl Into<ElementId>,
    text: &'static str,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    outlined(id, text, style.palette.danger, style)
}

fn outlined(
    id: impl Into<ElementId>,
    text: &'static str,
    color: Hsla,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    div()
        .id(id)
        .flex_none()
        .h(px(34.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(if color == p.ink { p.faint } else { color.opacity(0.6) })
        .bg(p.paper)
        .text_color(color)
        .cursor_pointer()
        .hover(|d| d.bg(p.faint.opacity(0.18)))
        .active(|d| d.bg(p.faint.opacity(0.3)))
        .child(text)
}

/// A link-like button: words in a colour, underlined under the pointer.
fn text_button(
    id: impl Into<ElementId>,
    text: &'static str,
    color: Hsla,
    _style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex_none()
        .text_color(color)
        .cursor_pointer()
        .hover(|d| d.underline())
        .child(text)
}

/// Chips side by side.
fn chips() -> gpui_kit::Div {
    div().flex().flex_wrap().gap(px(8.))
}

/// One of a few: a chip that's filled while it's the one chosen.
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
        .h(px(30.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded_full()
        .border_1()
        .cursor_pointer()
        .text_size(fine(style))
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

/// What the page last heard: a problem in red, what's done in ink, what's under way in grey.
fn note(note: Option<&Note>, style: &Style) -> Option<gpui_kit::Div> {
    let p = style.palette;
    let color = match note? {
        Note::Busy(_) => p.muted,
        Note::Done(_) => p.ink,
        Note::Problem(_) => p.danger,
    };
    let (text, _) = note_line(note)?;
    Some(div().text_color(color).child(text))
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

    #[test]
    fn each_s3_problem_shows_under_its_field() {
        let ok = "https://s3.us-east-1.amazonaws.com";
        let problem = |e: &str, r: &str, b: &str, k: &str, s: &str| {
            Connection::s3(e, r, b, k, s).err().unwrap().to_string()
        };
        for (problem, field) in [
            (problem("", "", "pile", "k", "s"), S3Field::Endpoint),
            (problem("http://minio:9000", "", "pile", "k", "s"), S3Field::Endpoint),
            (problem("s3.example.com", "", "pile", "k", "s"), S3Field::Endpoint),
            (problem("https://h o", "", "pile", "k", "s"), S3Field::Endpoint),
            (problem("https://host/a/b", "", "pile", "k", "s"), S3Field::Endpoint),
            (problem(ok, "", "", "k", "s"), S3Field::Bucket),
            (problem(ok, "", "My_Pile", "k", "s"), S3Field::Bucket),
            (problem(ok, "us east", "pile", "k", "s"), S3Field::Region),
            (problem(ok, "", "pile", "", "s"), S3Field::KeyId),
            (problem(ok, "", "pile", "k", ""), S3Field::Secret),
        ] {
            assert_eq!(S3Field::of_problem(&problem), Some(field), "{problem}");
        }
    }

    #[test]
    fn when_it_synced_reads_as_people_say_it() {
        let now: Zoned = "2026-10-27T15:30:00+01:00[Europe/Amsterdam]".parse().unwrap();
        let at = |s: &str| -> Zoned { s.parse().unwrap() };
        assert_eq!(ago(&at("2026-10-27T15:29:40+01:00[Europe/Amsterdam]"), &now), "just now");
        assert_eq!(ago(&at("2026-10-27T15:29:00+01:00[Europe/Amsterdam]"), &now), "a minute ago");
        assert_eq!(ago(&at("2026-10-27T15:28:00+01:00[Europe/Amsterdam]"), &now), "2 minutes ago");
        assert_eq!(ago(&at("2026-10-27T09:05:00+01:00[Europe/Amsterdam]"), &now), "at 09:05");
        assert_eq!(ago(&at("2026-10-26T22:00:00+01:00[Europe/Amsterdam]"), &now), "on Oct 26 at 22:00");
    }
}
