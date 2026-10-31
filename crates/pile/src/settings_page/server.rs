//! Settings for a pile on pile's own server (`docs/research/sync-server.md`, "In the app").
//!
//! A new pile on the Mac: Sign in with Cloudflare puts pile's server up on the account (one
//! consent: `cloudflare::SERVER_SCOPES`), from the bundle this pile.app carries
//! (`server_bundle`), and this device joins it as its first; the sign-in is revoked at once. A
//! build that carries no bundle (one run from `target/`) signs in for a bucket, as before.
//!
//! A device on the server: its row says which version the server runs and offers Update… when
//! pile.app carries a newer one (one consent each time); Add a device… shows a QR code (and its
//! text) that works once, for ten minutes; the device that scans it shows six digits, this one
//! asks whether they're the ones there, and only then hands over the key. Remove refuses a
//! device from its next request. The phone adds and removes devices as the Mac does: none of it
//! asks Cloudflare.

use std::sync::mpsc::Sender;
use std::sync::{Arc, LazyLock};

use pile_protocol::api::Hello;
use pile_sync::server_bundle::ServerBundle;

use super::*;

/// The bundle Settings puts up, when set: a test's, or none. Unset, it's the one this build
/// carries (`ServerBundle::shipped`).
pub struct ServerBundleSource(pub Option<Arc<ServerBundle>>);
impl Global for ServerBundleSource {}

/// The bundle Settings would put up or update to: none when this build carries none.
pub(super) fn shipped_bundle(cx: &App) -> Option<Arc<ServerBundle>> {
    if let Some(source) = cx.try_global::<ServerBundleSource>() {
        return source.0.clone();
    }
    static SHIPPED: LazyLock<Option<Arc<ServerBundle>>> = LazyLock::new(|| match ServerBundle::shipped()? {
        Ok(bundle) => Some(Arc::new(bundle)),
        Err(e) => {
            eprintln!("pile: this build's server bundle doesn't read: {e}");
            None
        }
    });
    SHIPPED.clone()
}

/// The server's state on the page.
#[derive(Default)]
pub(super) struct ServerPart {
    /// What the server said of itself, for the server it was asked of.
    hello: Option<(String, Result<Hello, String>)>,
    pub(super) add: Add,
    /// Joining with another device's code: the six digits, once known.
    pub(super) joining: Option<Option<String>>,
    /// Updating: waiting for Cloudflare in the browser (set to stop), then uploading.
    updating: Option<Arc<AtomicBool>>,
}

/// Adding a device to the server, as far as it's got.
#[derive(Default)]
pub(super) enum Add {
    #[default]
    Idle,
    /// Making the invite.
    Inviting,
    /// Its code shown, waiting for the device; then the six digits it shows, to compare.
    Showing {
        name: String,
        code: String,
        qr: Option<Vec<Vec<bool>>>,
        compare: Option<(String, Sender<bool>)>,
    },
}

pub(super) const SERVER_ASKS: [&str; 3] = [
    "See your account names (Account Settings Read), so you can pick one.",
    "Manage R2 storage (Workers R2 Storage Write), to make a storage bucket for your notes and protect its history from being deleted.",
    "Manage Workers (Workers Admin), to create pile's server in your account, and remove it again if setting up stops. Only pile's server is made; nothing else is changed.",
];
pub(super) const UPDATE_ASKS: [&str; 2] = [
    "See your account names (Account Settings Read), to find pile's server.",
    "Edit Workers (Workers Editor), to update pile's server in your account.",
];
pub(super) const SERVER_HINT: &str = "pile makes a bucket and puts its server in front of it, on your account. Your notes are encrypted before they leave this Mac; the server never has the key.";
const SHOW_CODE: &str = "Scan this with the other device's camera, or paste the text below into Settings there (Join from another device). It works once, for ten minutes.";
const UPDATE_TITLE: &str = "Update…";

/// Six digits as people read them: two groups of three.
pub(super) fn digits(code: &str) -> String {
    if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code.to_owned() }
}

/// A bundle's hash as the page shows it: its first eight characters.
fn short(hash: &str) -> &str {
    &hash[..hash.len().min(8)]
}

fn when(at: i64) -> String {
    jiff::Timestamp::from_second(at).map_or_else(|_| at.to_string(), |t| t.strftime("%Y-%m-%d").to_string())
}

/// What the devices list says of a device on the server, under its name.
pub(super) fn device_detail(device: &Device, devices: &[Device], writer: &str) -> String {
    let Key::Server { added, by, removed, .. } = &device.key else {
        return String::new();
    };
    let by = by.as_ref().and_then(|by| {
        devices.iter().find(|d| matches!(&d.key, Key::Server { id, .. } if id == by)).map(|d| d.name.clone())
    });
    let mut out = match by {
        Some(by) => format!("added {} by {by}", when(*added)),
        None => format!("added {}", when(*added)),
    };
    if let Some(at) = removed {
        out = format!("removed {}: the server refuses it", when(*at));
    }
    if device.this {
        out.push_str(&format!(" · writes as {writer}"));
    }
    out
}

impl SettingsPage {
    /// What the place row says of the server, after when it last synced: which version it runs;
    /// whether it's a problem; whether this pile.app carries a newer one (Update…).
    pub(super) fn server_line(&self, cx: &App) -> (String, bool, bool) {
        let url = sync::connection(cx).and_then(|c| c.server).map(|s| s.url).unwrap_or_default();
        let newer = shipped_bundle(cx);
        match self.server.hello.as_ref().filter(|(at, _)| *at == url).map(|(_, h)| h) {
            None => ("asking the server…".into(), false, false),
            Some(Err(e)) => (e.clone(), true, false),
            Some(Ok(hello)) => match (&hello.bundle, &newer) {
                (Some(running), Some(newer)) if *running != newer.sha256 => (
                    format!("version {}; this pile has a newer one, {}", short(running), short(&newer.sha256)),
                    false,
                    true,
                ),
                (Some(running), _) => (format!("version {}, up to date", short(running)), false, false),
                (None, _) => (format!("pile-server {} (not one pile put up, so pile doesn't update it)", hello.build), false, false),
            },
        }
    }

    /// The place row's button on a server pile, in place of Sync now: Update… when this pile.app
    /// carries a newer server (the Mac), Cancel while updating; `None` for Sync now.
    pub(super) fn server_control(&self, style: &Style, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = style.palette;
        if self.server.updating.is_some() {
            return Some(
                text_button("server-update-cancel", "Cancel", p.muted, style)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_update(cx)))
                    .into_any_element(),
            );
        }
        let (_, _, update) = self.server_line(cx);
        (update && !touch::enabled(cx)).then(|| {
            primary("server-update", UPDATE_TITLE, style)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.update_server(cx)))
                .into_any_element()
        })
    }

    /// Asks the server what it runs, when this device is on one and hasn't asked that one yet.
    pub(super) fn refresh_server(&mut self, cx: &mut Context<Self>) {
        let Some(url) = sync::connection(cx).and_then(|c| c.server).map(|s| s.url) else {
            self.server.hello = None;
            return;
        };
        if self.server.hello.as_ref().is_some_and(|(at, _)| *at == url) {
            return;
        }
        self.server.hello = Some((url.clone(), Err("Asking the server…".into())));
        let asking = sync::server_hello(cx);
        cx.spawn(async move |this, cx| {
            let said = asking.await;
            this.update(cx, |this, cx| {
                this.server.hello = Some((url, said));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Under the place row: what updating asks for, and how it went.
    pub(super) fn server_rows(&self, style: &Style, _cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(self.server.updating.as_ref().is_some_and(|c| !c.load(Ordering::Relaxed)), |d| d.child(asks(style, &UPDATE_ASKS)))
            .children(note(self.note_at(Part::Server), style))
    }

    pub(super) fn server_text(&self, out: &mut Vec<String>) {
        if self.server.updating.is_some() {
            push_asks(out, &UPDATE_ASKS);
        }
        out.extend(note_line(self.note_at(Part::Server)).map(|n| n.0.to_string()));
    }

    /// Update…: one consent, then this pile.app's bundle goes up in place of the running one,
    /// and the page asks the server again once it says it runs it.
    pub fn update_server(&mut self, cx: &mut Context<Self>) {
        if self.server.updating.is_some() {
            return;
        }
        let (Some(bundle), Some(server)) = (shipped_bundle(cx), sync::connection(cx).and_then(|c| c.server)) else {
            return;
        };
        let url = server.url.clone();
        let Some(name) = server.worker.clone().or_else(|| cloudflare::worker_of(&url).map(|(name, _)| name)) else {
            self.say(Part::Server, Note::Problem("This server isn't one pile put on Cloudflare, so pile doesn't update it.".into()), cx);
            return;
        };
        let Some(client) = cloudflare_client(cx) else {
            self.say(Part::Server, Note::Problem("This build of pile has no Cloudflare sign-in, so it can't update the server.".into()), cx);
            return;
        };
        let (sign_in, open) = match SignIn::update(&client) {
            Ok(started) => started,
            Err(failure) => {
                self.say(Part::Server, Note::Problem(failure.to_string().into()), cx);
                return;
            }
        };
        cx.open_url(&open);
        let cancel = Arc::new(AtomicBool::new(false));
        self.server.updating = Some(cancel.clone());
        self.say(Part::Server, Note::Busy("Waiting for Cloudflare in your browser: allow pile there to update its server, then come back.".into()), cx);
        let consent = cx.background_spawn(async move { sign_in.finish(&cancel, sync::CONSENT_TIMEOUT) });
        cx.spawn(async move |this, cx| {
            let note = match consent.await {
                Err(failure @ Failure::Cancelled) => Note::Done(failure.to_string().into()),
                Err(failure) => Note::Problem(failure.to_string().into()),
                Ok(session) => {
                    this.update(cx, |this, cx| {
                        this.say(Part::Server, Note::Busy(format!("Putting version {} in place…", short(&bundle.sha256)).into()), cx)
                    })
                    .ok();
                    let updated = cx
                        .background_spawn(async move {
                            let updated = session.update_server(&name, &url, &bundle);
                            session.revoke();
                            updated.map(|()| bundle.sha256.clone())
                        })
                        .await;
                    match updated {
                        Ok(hash) => Note::Done(format!("Updated: the server runs version {} now.", short(&hash)).into()),
                        Err(failure) => Note::Problem(failure.to_string().into()),
                    }
                }
            };
            this.update(cx, |this, cx| {
                this.server.updating = None;
                this.server.hello = None;
                this.refresh_server(cx);
                this.say(Part::Server, note, cx);
            })
            .ok();
        })
        .detach();
    }

    fn cancel_update(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.server.updating {
            cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    /// Sign in with Cloudflare, for a new pile: puts pile's server up on the account picked,
    /// joins this device to it as its first with a new key, and lets go of the sign-in. Taken
    /// back if this device can't join it. The kit's step follows on the Mac.
    pub(super) fn set_up_server(&mut self, cx: &mut Context<Self>) {
        let Signing::Choosing(choice) = std::mem::replace(&mut self.signing, Signing::Making) else {
            return;
        };
        let Choice { session, accounts, account: at, server: Some(bundle), .. } = choice else {
            return;
        };
        let account = accounts[at].id.clone();
        self.say(Part::Cloudflare, Note::Busy("Putting pile's server on your account: a bucket, then the server in front of it…".into()), cx);
        let installing = {
            let session = session.clone();
            cx.background_spawn(async move {
                let installed = session.install_server(&account, &bundle)?;
                let joined = (|| {
                    let key = pile_protocol::device::DeviceKey::generate()?;
                    let store = pile_sync::server::ServerStore::setup(&installed.setup, key.clone())?;
                    let mut connection = Connection::on_server(store.server(), &key, &pile_sync::Keys::generate()?);
                    if let Some(server) = &mut connection.server {
                        server.worker = Some(installed.name.clone());
                        server.bucket = Some(installed.bucket.clone());
                        server.account = Some(account.clone());
                    }
                    Ok::<_, std::io::Error>(connection)
                })();
                match joined {
                    Ok(connection) => Ok((installed, connection)),
                    Err(e) => {
                        session.take_back_server(&installed.undo);
                        Err(Failure::Api(format!("this Mac couldn't join it ({e}), so it was taken back")))
                    }
                }
            })
        };
        cx.spawn(async move |this, cx| {
            let note = match installing.await {
                Err(failure) => Note::Problem(failure.to_string().into()),
                Ok((installed, connection)) => {
                    let host = connection.place();
                    let connecting = cx.update(|cx| sync::connect(connection, sync::Joining::Own, cx));
                    match connecting.await {
                        Err(error) => {
                            let undo = installed.undo.clone();
                            let session = session.clone();
                            cx.background_spawn(async move { session.take_back_server(&undo) }).await;
                            Note::Problem(format!("{error} pile's server was taken back.").into())
                        }
                        Ok(()) => Note::Done(match installed.locked {
                            Some(Err(why)) => format!("pile's server is up at {host}, and this Mac syncs through it. Cloudflare didn't lock its history ({why}).").into(),
                            _ => format!("pile's server is up at {host}, and this Mac syncs through it. Its history is locked: nothing pile wrote there can be removed or replaced.").into(),
                        }),
                    }
                }
            };
            cx.background_spawn(async move { session.revoke() }).detach();
            this.update(cx, |this, cx| {
                this.signing = Signing::Idle;
                let done = matches!(note, Note::Done(_));
                if done {
                    this.way = Way::Choose;
                    if !touch::enabled(cx) {
                        this.start_kit(cx);
                    }
                }
                this.say(if done { Part::Connected } else { Part::Cloudflare }, note, cx);
            })
            .ok();
        })
        .detach();
    }

    // ---- Adding and removing devices --------------------------------------------------------

    /// Add a device… with `name` typed in, then Show code: what the snapshots show.
    pub fn server_add_named(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.device.update(cx, |input, cx| input.set_value(name.to_owned(), window, cx));
        self.server_add(cx);
    }

    /// Add, with the name typed: the invite's QR code and text, then the wait for the device.
    pub fn server_add(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.server.add, Add::Idle) {
            return;
        }
        let name = self.device.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.say(Part::Devices, Note::Problem("Name the device first, like iPhone.".into()), cx);
            return;
        }
        self.server.add = Add::Inviting;
        self.say(Part::Devices, Note::Busy("Making the code…".into()), cx);
        let inviting = sync::add_to_server(&name, cx);
        cx.spawn(async move |this, cx| {
            let adding = match inviting.await {
                Ok(adding) => adding,
                Err(e) => {
                    this.update(cx, |this, cx| {
                        this.server.add = Add::Idle;
                        this.say(Part::Devices, Note::Problem(e.into()), cx);
                    })
                    .ok();
                    return;
                }
            };
            let sync::Adding { code, mut compare, done } = adding;
            let qr = pile_protocol::qr::modules(&code);
            let shown = this.update(cx, |this, cx| {
                this.server.add = Add::Showing { name: name.clone(), code, qr, compare: None };
                this.adding_open = false;
                this.say(Part::Devices, Note::Busy(format!("Waiting for {name} to scan the code…").into()), cx);
            });
            if shown.is_err() {
                return;
            }
            // The six digits the device shows, when it joins.
            let asked = futures::StreamExt::next(&mut compare).await;
            if let Some((digits, answer)) = asked {
                this.update(cx, |this, cx| {
                    if let Add::Showing { compare, .. } = &mut this.server.add {
                        *compare = Some((digits, answer));
                        // The question in the card says it all.
                        this.sync_note = None;
                        cx.notify();
                    }
                })
                .ok();
            }
            let result = done.await.unwrap_or_else(|_| Err("The wait for the device stopped.".into()));
            this.update(cx, |this, cx| {
                let name = match std::mem::take(&mut this.server.add) {
                    Add::Showing { name, .. } => name,
                    _ => name,
                };
                let note = match result {
                    Ok(()) => Note::Done(format!("Added {name}. It has the key now, and syncs.").into()),
                    Err(e) => Note::Problem(e.into()),
                };
                this.say(Part::Devices, note, cx);
                this.list_devices(cx);
            })
            .ok();
        })
        .detach();
    }

    /// They match (or they don't): the answer goes to the wait, which hands over the key only
    /// on a yes.
    pub fn server_compare(&mut self, matches: bool, cx: &mut Context<Self>) {
        if let Add::Showing { compare, .. } = &mut self.server.add
            && let Some((_, answer)) = compare.take()
        {
            answer.send(matches).ok();
            let busy = if matches { "Handing over the key…" } else { "Not added: the codes didn't match." };
            self.say(Part::Devices, Note::Busy(busy.into()), cx);
        }
    }

    /// Copies the invite's text, for a device that can't scan it.
    fn copy_code(&mut self, cx: &mut Context<Self>) {
        if let Add::Showing { code, .. } = &self.server.add {
            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
        }
    }

    /// Remove, on a device of the server's: refused from its next request, every open device told.
    pub fn remove_from_server(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let name = name.to_owned();
        self.say(Part::Devices, Note::Busy(format!("Removing {name}…").into()), cx);
        let removing = sync::remove_from_server(id, cx);
        cx.spawn(async move |this, cx| {
            let note = match removing.await {
                Ok(()) => Note::Done(format!("Removed {name}: from its next request, the server refuses it. {name} keeps its copy of the pile and the key; what it wrote stays here.").into()),
                Err(e) => Note::Problem(e.into()),
            };
            this.update(cx, |this, cx| {
                this.say(Part::Devices, note, cx);
                this.list_devices(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The rows under Devices while adding one to the server.
    pub(super) fn server_add_rows(&self, style: &Style, window: &Window, cx: &mut Context<Self>, rows: &mut Vec<AnyElement>) {
        let p = style.palette;
        match &self.server.add {
            Add::Idle if self.adding_open => {
                rows.push(field_row(style, "Name", &self.device, window, cx, vec![(ADD_SERVER_ABOUT.into(), p.muted)]));
                rows.push(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .child(
                            buttons()
                                .child(primary("device-add", "Show code", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.server_add(cx))))
                                .child(text_button("device-cancel", "Cancel", p.muted, style).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.cancel_add_device(window, cx)))),
                        )
                        .into_any_element(),
                );
            }
            Add::Idle => rows.push(
                row_item(
                    style,
                    text_button("device-add-open", ADD_TITLE, p.accent, style).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.show_add_device(window, cx))),
                    None,
                    None,
                )
                .into_any_element(),
            ),
            Add::Inviting => {}
            Add::Showing { name, code, qr, compare } => {
                let mut part = div().flex().flex_col().gap(px(10.)).px(px(14.)).py(px(12.));
                match compare {
                    None => {
                        part = part.child(div().font_weight(FontWeight::MEDIUM).child(format!("Add {name}")));
                        if let Some(qr) = qr {
                            part = part.child(qr_code(qr));
                        }
                        part = part
                            .child(fact(style, SHOW_CODE, p.muted))
                            .child(div().text_size(fine(style)).text_color(p.muted).child(code.clone()))
                            .child(buttons().child(secondary("device-copy-code", "Copy", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_code(cx)))));
                    }
                    Some((digits_shown, _)) => {
                        part = part
                            .child(div().font_weight(FontWeight::MEDIUM).child(format!("Does {name} show {}?", digits(digits_shown))))
                            .child(fact(style, COMPARE_ABOUT, p.muted))
                            .child(
                                buttons()
                                    .child(primary("device-codes-match", "They match", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.server_compare(true, cx))))
                                    .child(danger_button("device-codes-differ", "They don't", style).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.server_compare(false, cx)))),
                            );
                    }
                }
                rows.push(part.into_any_element());
            }
        }
    }

    pub(super) fn server_add_text(&self, out: &mut Vec<String>) {
        match &self.server.add {
            Add::Idle if self.adding_open => out.extend(["Name".into(), ADD_SERVER_ABOUT.into(), "Show code".into(), "Cancel".into()]),
            Add::Idle => out.push(ADD_TITLE.into()),
            Add::Inviting => {}
            Add::Showing { name, code, qr, compare: None } => {
                out.push(format!("Add {name}"));
                if qr.is_some() {
                    out.push("[QR code]".into());
                }
                out.extend([SHOW_CODE.into(), code.clone(), "Copy".into()]);
            }
            Add::Showing { name, compare: Some((shown, _)), .. } => {
                out.extend([format!("Does {name} show {}?", digits(shown)), COMPARE_ABOUT.into(), "They match".into(), "They don't".into()]);
            }
        }
    }

    // ---- Joining with another device's code -------------------------------------------------

    /// Join, with another device's code (scanned, opened from the camera, or pasted): the six
    /// digits this device shows, then the wait for the other to confirm.
    pub(super) fn join_with_code(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.server.joining.is_some() {
            return;
        }
        let joining = match sync::join_server(code, cx) {
            Ok(joining) => joining,
            Err(e) => {
                self.say(Part::Link, Note::Problem(e.into()), cx);
                return;
            }
        };
        self.link.update(cx, |input, cx| input.set_value("", window, cx));
        self.server.joining = Some(None);
        self.say(Part::Link, Note::Busy("Joining…".into()), cx);
        let sync::ServerJoin { compare, done } = joining;
        cx.spawn(async move |this, cx| {
            let shown = compare.await.ok();
            if let Some(shown) = shown {
                this.update(cx, |this, cx| {
                    this.server.joining = Some(Some(shown.clone()));
                    let device = if touch::enabled(cx) { "iPhone" } else { "Mac" };
                    let note = format!("This {device} shows {}. Check the other device shows the same, and say so there.", digits(&shown));
                    this.say(Part::Link, Note::Busy(note.into()), cx);
                })
                .ok();
            }
            let result = done.await;
            this.update(cx, |this, cx| {
                this.server.joining = None;
                match result {
                    Ok(()) => {
                        this.way = Way::Choose;
                        this.sync_note = None;
                        cx.notify();
                    }
                    Err(e) => this.say(Part::Link, Note::Problem(e.into()), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes a code opened from outside (the camera, a link): joins with it when this device
    /// doesn't sync yet.
    pub fn open_code(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        if sync::connection(cx).is_some() {
            self.say(Part::Connected, Note::Problem("This device syncs already: that code is for a device that doesn't.".into()), cx);
            return;
        }
        self.way = Way::Join;
        self.join_with_code(code, window, cx);
    }
}

/// Codes opened from outside before Settings could take them (the camera opening pile).
pub struct OpenedCode(pub Option<String>);
impl Global for OpenedCode {}

/// A code another device showed, opened from outside pile's Settings (the iPhone's camera
/// scanning its QR code opens `pile:j1.…`): Settings opens and joins with it.
pub fn opened(code: &str, cx: &mut App) {
    if pile_protocol::invite::Invite::parse(code).is_err() {
        eprintln!("pile: opened something that isn't a pile code");
        return;
    }
    let code = code.trim().to_owned();
    // Settings open on the Mac takes it at once; otherwise the page that opens does.
    if let Some((window, page)) = super::window(cx) {
        window
            .update(cx, |_, window, cx| page.update(cx, |page, cx| page.open_code(&code, window, cx)))
            .ok();
    } else {
        cx.set_global(OpenedCode(Some(code)));
    }
    super::open(cx);
}

/// The code waiting for Settings, if one was opened.
pub(super) fn take_opened(cx: &mut App) -> Option<String> {
    if !cx.has_global::<OpenedCode>() {
        return None;
    }
    cx.global_mut::<OpenedCode>().0.take()
}

/// A QR code drawn as squares, black on white with its quiet zone, as a phone's camera reads it.
fn qr_code(modules: &[Vec<bool>]) -> gpui_kit::Div {
    const MODULE: f32 = 4.;
    const QUIET: f32 = 4. * MODULE;
    let black = gpui_kit::rgb(0x000000);
    div()
        .flex_none()
        .self_start()
        .p(px(QUIET))
        .bg(gpui_kit::rgb(0xffffff))
        .flex()
        .flex_col()
        .children(modules.iter().map(|row| {
            div().flex().children(row.iter().map(|&dark| {
                div().size(px(MODULE)).when(dark, |d| d.bg(black))
            }))
        }))
}

pub(super) const ADD_SERVER_ABOUT: &str = "pile shows a code for that device to scan. Both then show six digits: check they're the same before the key goes to it.";
const COMPARE_ABOUT: &str = "If they're different, someone else scanned the code: say so, and nothing is handed over.";
