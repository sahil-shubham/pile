//! Settings: sync with your other devices, the agent's model and key, and on the Mac the editor's
//! keys and backups. One view on both: its own window on the Mac (⌘, or pile → Settings…), a
//! sheet over the page on the iPhone (Settings at the bottom of the panel). Everything applies
//! as soon as it's set; nothing waits for a Save of the whole page.

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, IntoElement, MouseButton, Render, ScrollHandle, SharedString, Subscription,
    Window, WindowBounds, WindowOptions, div, px, size,
};
use pile_agent::zdr::Verdict;
use pile_core::PileDir;
use pile_sync::connection::Connection;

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
        window_bounds: Some(WindowBounds::centered(size(px(560.), px(720.)), cx)),
        titlebar: Some(gpui_kit::TitlebarOptions {
            title: Some("Settings".into()),
            ..Default::default()
        }),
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

/// What the page last heard from a check it started, per section.
#[derive(Clone)]
enum Note {
    Busy(SharedString),
    Done(SharedString),
    Problem(SharedString),
}

pub struct SettingsPage {
    pile: PileDir,
    focus: FocusHandle,
    scroll: ScrollHandle,
    // Sync.
    link: Entity<InputState>,
    account: Entity<InputState>,
    bucket: Entity<InputState>,
    key_id: Entity<InputState>,
    secret: Entity<InputState>,
    sync_note: Option<Note>,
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
        let observe = vec![
            cx.observe_global::<sync::State>(|_, cx| cx.notify()),
            cx.observe_global::<agent::AgentEndpoint>(|_, cx| cx.notify()),
            cx.observe_global::<agent::Retention>(|_, cx| cx.notify()),
            // The verdict under the model follows what's typed.
            cx.subscribe(&model, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        agent::check_retention(cx);
        let page = Self {
            pile,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            link: field("pile-sync:…", String::new(), true, window, cx),
            account: field("Account ID", String::new(), false, window, cx),
            bucket: field("Bucket name", String::new(), false, window, cx),
            key_id: field("Access Key ID", String::new(), false, window, cx),
            secret: field("Secret Access Key", String::new(), true, window, cx),
            sync_note: None,
            model,
            key: field(Self::key_placeholder(cx), String::new(), true, window, cx),
            agent_note: None,
            _observe: observe,
        };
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

    // ---- Sync -------------------------------------------------------------------------------

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().to_string();
        match Connection::from_link(&link) {
            Ok(connection) => self.connect(connection, window, cx),
            Err(_) => {
                self.sync_note = Some(Note::Problem(
                    "That isn't a sync link. On your other device: Settings → Copy link.".into(),
                ));
                cx.notify();
            }
        }
    }

    fn set_up_bucket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().to_owned();
        let (account, bucket, key_id, secret) = (
            value(&self.account, cx),
            value(&self.bucket, cx),
            value(&self.key_id, cx),
            value(&self.secret, cx),
        );
        if [&account, &bucket, &key_id, &secret]
            .iter()
            .any(|v| v.is_empty())
        {
            self.sync_note = Some(Note::Problem("All four are needed.".into()));
            cx.notify();
            return;
        }
        match Connection::r2(&account, &bucket, &key_id, &secret) {
            Ok(connection) => self.connect(connection, window, cx),
            Err(error) => {
                self.sync_note = Some(Note::Problem(error.to_string().into()));
                cx.notify();
            }
        }
    }

    fn connect(&mut self, connection: Connection, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_note = Some(Note::Busy("Checking the bucket…".into()));
        cx.notify();
        let task = sync::connect(connection, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.sync_note = match result {
                    Ok(()) => None,
                    Err(error) => Some(Note::Problem(error.into())),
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

    fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = sync::link(cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(link));
            self.sync_note = Some(Note::Done(
                "Copied. Paste it into Settings on your other device; it holds your key, so only there."
                    .into(),
            ));
            cx.notify();
        }
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.sync_note = sync::disconnect(cx).err().map(|e| Note::Problem(e.into()));
        cx.notify();
    }

    // ---- Agent ------------------------------------------------------------------------------

    fn save_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx).value().to_string();
        let key = Some(self.key.read(cx).value().to_string()).filter(|k| !k.trim().is_empty());
        let had_key = agent::has_key(cx);
        let saving = agent::set(&self.pile, &model, key.clone(), cx);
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
        } else if [&self.account, &self.bucket, &self.key_id, &self.secret]
            .into_iter()
            .any(focused)
        {
            self.set_up_bucket(window, cx);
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

    /// The fields on screen, in order.
    fn fields(&self, cx: &App) -> Vec<Entity<InputState>> {
        let mut out = Vec::new();
        if sync::status(cx).place.is_none() {
            out.extend(
                [
                    &self.link,
                    &self.account,
                    &self.bucket,
                    &self.key_id,
                    &self.secret,
                ]
                .map(Clone::clone),
            );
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
        let body = style.type_.body_size * 0.88;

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
                    .text_size(style.type_.body_size)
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
            // On the Mac the window has its title and closes with Esc or ⌘W; a sheet on the
            // phone needs its own way back.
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
                            .pt(px(20.))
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

fn note_line(note: &Option<Note>) -> Option<(SharedString, bool)> {
    Some(match note.as_ref()? {
        Note::Busy(t) | Note::Done(t) => (t.clone(), false),
        Note::Problem(t) => (t.clone(), true),
    })
}

impl SettingsPage {
    /// The words on the page now, section by section (what a screen reader or a test reads).
    pub fn visible_text(&self, cx: &App) -> String {
        let mut out = vec!["Sync".to_owned()];
        let status = sync::status(cx);
        match &status.place {
            Some(place) => {
                out.push(format!("Syncing through {place}."));
                out.push(sync_line(&status).0);
            }
            None => out.extend([
                "Join your other device".into(),
                "Or start with a new bucket".into(),
            ]),
        }
        out.extend(note_line(&self.sync_note).map(|n| n.0.to_string()));
        out.push("Agent".into());
        out.extend(verdict_line(self.model.read(cx).value().trim(), cx).map(|v| v.0));
        out.extend(note_line(&self.agent_note).map(|n| n.0.to_string()));
        if !touch::enabled(cx) {
            out.extend(["Editor".into(), "Vim keys".into(), "Backup".into()]);
        }
        out.join("\n")
    }

    /// What's typed in the key field (kept only until it's saved).
    pub fn key_field(&self, cx: &App) -> String {
        self.key.read(cx).value().to_string()
    }
}

// ---- Sections ---------------------------------------------------------------------------------

impl SettingsPage {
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
                            .child(button("sync-copy", "Copy link", p.accent, style).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx)),
                            ))
                            .child(button("sync-disconnect", "Disconnect", p.danger, style).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.disconnect(cx)),
                            )),
                    )
                    .child(hint(style, "Your other devices join with the link: copy it here, paste it there. It holds the key, so paste it only into your own devices."));
            }
            None => {
                section = section
                    .child(label(style, "Join your other device"))
                    .child(hint(style, "On a device that already syncs: Settings → Copy link. Paste it here."))
                    .child(field(&self.link, style))
                    .child(row().child(button("sync-join", "Join", p.accent, style).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.join(window, cx)),
                    )))
                    .child(div().h(px(8.)))
                    .child(label(style, "Or start with a new bucket"))
                    .child(hint(style, "In Cloudflare: R2 → Create bucket. Then R2 → Manage API tokens → Create token, with Object Read & Write on that bucket. The account ID is on R2's overview."))
                    .child(field(&self.account, style))
                    .child(field(&self.bucket, style))
                    .child(field(&self.key_id, style))
                    .child(field(&self.secret, style))
                    .child(row().child(button("sync-connect", "Connect", p.accent, style).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.set_up_bucket(window, cx)),
                    )));
            }
        }
        section
            .children(note(&self.sync_note, style))
            .into_any_element()
    }

    fn agent_section(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let verdict = verdict_line(self.model.read(cx).value().trim(), cx)
            .map(|(text, problem)| (text, if problem { p.danger } else { p.muted }));
        let has_key = agent::has_key(cx);
        section(style, "Agent", "Threads go to OpenRouter, and only to providers that keep nothing (zero data retention).")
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
            .children(note(&self.agent_note, style))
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

fn section(style: &Style, title: &'static str, about: &'static str) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(style.type_.body_size).child(title))
        .child(hint(style, about))
}

fn label(style: &Style, text: &'static str) -> gpui_kit::Div {
    div().pt(px(4.)).text_color(style.palette.ink).child(text)
}

fn hint(style: &Style, text: &'static str) -> gpui_kit::Div {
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
    div()
        .flex_none()
        .h(px(38.))
        .px_2()
        .flex()
        .items_center()
        .border_1()
        .border_color(style.palette.faint)
        .rounded_md()
        .child(Input::new(input))
}

fn button(
    id: &'static str,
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
        .text_size(style.type_.body_size * 0.85)
        .child(text)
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

fn note(note: &Option<Note>, style: &Style) -> Option<gpui_kit::Div> {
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
