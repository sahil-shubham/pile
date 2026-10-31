//! The agent's endpoint, for the whole app, and the setup that connects one: the first ⌘↩ in a
//! thread without a model asks for an OpenRouter key and a model, and Settings changes them
//! (`set`, `remove_key`). The model goes to `.pile/settings.json`, the key to the keychain
//! (`Credentials`, under `key_item`); either changes here only once it's kept there. (Other
//! OpenAI-compatible endpoints, a server on this Mac among them, work through `settings.json`'s
//! `base_url` and `model`; the setup only offers OpenRouter for now.)

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::{LocalBoxFuture, Shared};

use gpui_kit::base::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Global, IntoElement,
    MouseButton, Render, SharedString, Task, Window, div, px,
};
use pile_agent::endpoint::{Endpoint, OPENROUTER};
use pile_core::PileDir;

use crate::settings::{AgentSettings, Settings};
use crate::style::Style;
use crate::{IndentItem, NewLine, OutdentItem};

/// The setup form's key context.
pub const CONTEXT: &str = "AgentSetup";
const KEYCHAIN_USER: &str = "api-key";
/// What the model field starts with; any OpenRouter model id works.
pub const DEFAULT_MODEL: &str = "anthropic/claude-sonnet-4.5";
/// Where OpenRouter makes keys; the setup links to it.
pub const KEYS_URL: &str = "https://openrouter.ai/keys";
/// What the setup says of the question and of later: Esc leaves it, the question kept, and
/// Settings is where to connect another time.
pub const SETUP_LATER: &str = "Your question stays in the note. Not now? Esc, and connect later in pile → Settings… → Agent; then ⌘↩ sends it.";
/// The same on the phone, whose Settings is at the foot of the panel.
const SETUP_LATER_PHONE: &str = "Your question stays in the note. Not now? Connect later in Settings, at the foot of the panel.";

gpui_kit::actions!(
    pile,
    [
        /// Esc in the agent's setup: it goes, and the caret is back in the question.
        CloseSetup,
    ]
);

/// Where the key is kept: the platform's keychain unless `use_credentials` says otherwise.
pub trait Credentials {
    fn read(&self, url: &str, cx: &mut App) -> Task<Result<Option<Vec<u8>>, String>>;
    fn write(&self, url: &str, user: &str, secret: &[u8], cx: &mut App)
    -> Task<Result<(), String>>;
    fn delete(&self, url: &str, cx: &mut App) -> Task<Result<(), String>>;
}

/// The platform's keychain (`cx.read_credentials` and the rest).
pub struct Keychain;

impl Credentials for Keychain {
    fn read(&self, url: &str, cx: &mut App) -> Task<Result<Option<Vec<u8>>, String>> {
        let read = cx.read_credentials(url);
        cx.spawn(async move |_| {
            read.await
                .map(|found| found.map(|(_, secret)| secret))
                .map_err(|e| e.to_string())
        })
    }

    fn write(
        &self,
        url: &str,
        user: &str,
        secret: &[u8],
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        let write = cx.write_credentials(url, user, secret);
        cx.spawn(async move |_| write.await.map_err(|e| e.to_string()))
    }

    fn delete(&self, url: &str, cx: &mut App) -> Task<Result<(), String>> {
        let delete = cx.delete_credentials(url);
        cx.spawn(async move |_| delete.await.map_err(|e| e.to_string()))
    }
}

/// Credentials in memory, for tests: kept across a relaunch (`init` again) while the value is,
/// failing with `fail`'s error while it's set, and, while `hold` is on, taking a write or delete
/// only once `release` lets it (a keychain still busy with it).
#[derive(Default)]
pub struct MemoryCredentials {
    kept: Rc<RefCell<HashMap<String, Vec<u8>>>>,
    pub fail: RefCell<Option<String>>,
    pub hold: Cell<bool>,
    held: RefCell<Vec<oneshot::Sender<()>>>,
}

impl MemoryCredentials {
    /// What's kept for `url`.
    pub fn kept(&self, url: &str) -> Option<Vec<u8>> {
        self.kept.borrow().get(url).cloned()
    }

    /// Lets the writes and deletes held so far land (once the executor runs); how many there were.
    pub fn release(&self) -> usize {
        let held = std::mem::take(&mut *self.held.borrow_mut());
        let count = held.len();
        for change in held {
            let _ = change.send(());
        }
        count
    }

    fn failed(&self) -> Result<(), String> {
        self.fail.borrow().clone().map_or(Ok(()), Err)
    }

    /// `change` now, or once released while `hold` is on.
    fn change(
        &self,
        change: impl FnOnce(&mut HashMap<String, Vec<u8>>) + 'static,
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        if let Err(error) = self.failed() {
            return Task::ready(Err(error));
        }
        let kept = self.kept.clone();
        if !self.hold.get() {
            change(&mut kept.borrow_mut());
            return Task::ready(Ok(()));
        }
        let (let_go, released) = oneshot::channel();
        self.held.borrow_mut().push(let_go);
        cx.spawn(async move |_| {
            let _ = released.await;
            change(&mut kept.borrow_mut());
            Ok(())
        })
    }
}

impl Credentials for MemoryCredentials {
    fn read(&self, url: &str, _: &mut App) -> Task<Result<Option<Vec<u8>>, String>> {
        Task::ready(self.failed().map(|()| self.kept(url)))
    }

    fn write(&self, url: &str, _: &str, secret: &[u8], cx: &mut App) -> Task<Result<(), String>> {
        let (url, secret) = (url.to_owned(), secret.to_vec());
        self.change(
            move |kept| {
                kept.insert(url, secret);
            },
            cx,
        )
    }

    fn delete(&self, url: &str, cx: &mut App) -> Task<Result<(), String>> {
        let url = url.to_owned();
        self.change(
            move |kept| {
                kept.remove(&url);
            },
            cx,
        )
    }
}

struct KeyStore(Rc<dyn Credentials>);
impl Global for KeyStore {}

/// Keeps the key in `credentials` from now on (tests: never the real keychain). Call before
/// `init`.
pub fn use_credentials(credentials: Rc<dyn Credentials>, cx: &mut App) {
    cx.set_global(KeyStore(credentials));
}

fn credentials(cx: &App) -> Rc<dyn Credentials> {
    cx.try_global::<KeyStore>()
        .map_or_else(|| Rc::new(Keychain) as Rc<dyn Credentials>, |k| k.0.clone())
}

/// The folder of a scratch pile, whose key is kept apart (`key_item`): a pile named by `PILE_DIR`
/// (`pile_dir`) anywhere but `~/Pile` (`home`'s), as the README's scratch pile and every walk and
/// session recipe are. `root` is the pile's folder as the file system resolves it.
fn scratch_folder(root: &Path, pile_dir: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    pile_dir?;
    let default = home.map(|home| Path::new(home).join("Pile"));
    let default = default.map(|d| d.canonicalize().unwrap_or(d));
    (default.as_deref() != Some(root)).then(|| root.to_owned())
}

/// Whose key the keychain item is: every pile of this Mac's user, or one scratch pile's.
struct KeyScope(Option<PathBuf>);
impl Global for KeyScope {}

/// The keychain item the key for `base_url` is kept under. One per user: the endpoint's URL, as
/// it always was, shared by every pile this macOS user opens, since the key is the person's (their
/// OpenRouter account), not a pile's, and moving a pile's folder mustn't lose it. A scratch pile
/// (`scratch_folder`) has its own, named for its folder, so trying pile on someone's Mac never
/// replaces their key (sync's `PILE_SYNC_ACCOUNT` keeps sync's item apart the same way).
pub fn key_item(base_url: &str, cx: &App) -> String {
    let scratch = cx.try_global::<KeyScope>().and_then(|s| s.0.as_deref());
    item_for(base_url, scratch)
}

fn item_for(base_url: &str, scratch: Option<&Path>) -> String {
    match scratch {
        Some(folder) => format!("{base_url} for the pile at {}", folder.display()),
        None => base_url.to_owned(),
    }
}

/// Where threads are sent, once set up; the key is read from the keychain in the background.
pub struct AgentEndpoint(Option<Endpoint>);
impl Global for AgentEndpoint {}

/// Reads the endpoint from the pile's settings, and its key from the keychain.
pub fn init(pile: &PileDir, cx: &mut App) {
    let scratch = scratch_folder(
        pile.root(),
        std::env::var_os("PILE_DIR").as_deref(),
        std::env::var_os("HOME").as_deref(),
    );
    cx.set_global(KeyScope(scratch));
    let endpoint = Settings::load(pile).agent.map(|a| Endpoint {
        base_url: a.base_url,
        model: a.model,
        key: None,
    });
    if let Some(endpoint) = &endpoint {
        let item = key_item(&endpoint.base_url, cx);
        let read = credentials(cx).read(&item, cx);
        let url = endpoint.base_url.clone();
        cx.spawn(async move |cx| match read.await {
            Ok(Some(key)) => cx.update(|cx| {
                if let Some(endpoint) = cx
                    .global_mut::<AgentEndpoint>()
                    .0
                    .as_mut()
                    .filter(|e| e.base_url == url)
                {
                    endpoint.key = String::from_utf8(key).ok();
                }
            }),
            Ok(None) => {}
            Err(error) => eprintln!("pile: couldn't read the agent's key: {error}"),
        })
        .detach();
    }
    cx.set_global(AgentEndpoint(endpoint));
}

/// The endpoint threads go to, if one is set up.
pub fn endpoint(cx: &App) -> Option<Endpoint> {
    cx.try_global::<AgentEndpoint>().and_then(|e| e.0.clone())
}

/// Whether a key is kept for the endpoint (read from the keychain at launch, in the background).
pub fn has_key(cx: &App) -> bool {
    endpoint(cx).is_some_and(|e| e.key.is_some())
}

/// A `set` that may be called off before it's done (the setup closed while the keychain is still
/// taking the key): nothing it hasn't kept yet is kept, and a key it already wrote is taken back.
#[derive(Clone, Default)]
pub struct Cancel(Rc<Cell<bool>>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.set(true);
    }

    fn cancelled(&self) -> bool {
        self.0.get()
    }
}

/// What a called-off `set` ends with.
pub const CANCELLED: &str = "Called off";

/// The keychain's changes, one at a time in the order they were asked for: a key taken back after
/// a called-off `set` lands before the next `set` or `remove_key` reads or writes it.
#[derive(Default)]
struct KeyQueue(Option<Shared<LocalBoxFuture<'static, ()>>>);
impl Global for KeyQueue {}

/// Queues a keychain change: what to wait for first, and the turn, whose drop lets the next go.
fn take_turn(
    cx: &mut App,
) -> (
    Option<Shared<LocalBoxFuture<'static, ()>>>,
    oneshot::Sender<()>,
) {
    let (turn, done) = oneshot::channel::<()>();
    let next = done.map(|_| ()).boxed_local().shared();
    let before = cx.default_global::<KeyQueue>().0.replace(next);
    (before, turn)
}

/// Sets the model threads go to (OpenRouter), and the key when one is given: the key to the
/// keychain first, then the model to the pile's settings. Nothing changes if the keychain
/// doesn't take the key; the error says why. If the settings can't be saved after it did, the
/// new key is used with the model as it was. Called off (`cancel`) before the settings are saved,
/// nothing is saved and the keychain gets back what it had; it ends with `CANCELLED`.
pub fn set(
    pile: &PileDir,
    model: &str,
    key: Option<String>,
    cancel: &Cancel,
    cx: &mut App,
) -> Task<Result<(), String>> {
    let model = model.trim().to_owned();
    if model.is_empty() {
        return Task::ready(Err("Choose a model".into()));
    }
    let kept = endpoint(cx).and_then(|e| e.key);
    let new_key = key
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty() && kept.as_ref() != Some(k));
    let item = key_item(OPENROUTER, cx);
    let store = credentials(cx);
    let (before, turn) = take_turn(cx);
    let (pile, cancel) = (pile.clone(), cancel.clone());
    cx.spawn(async move |cx| {
        let _turn = turn;
        if let Some(before) = before {
            before.await;
        }
        if cancel.cancelled() {
            return Err(CANCELLED.into());
        }
        if let Some(key) = &new_key {
            let not_kept = |e: String| format!("Couldn't keep the key in your keychain: {e}");
            // What the keychain has now, to give back if this is called off once it's written.
            let previous = cx
                .update(|cx| store.read(&item, cx))
                .await
                .map_err(not_kept)?;
            if cancel.cancelled() {
                return Err(CANCELLED.into());
            }
            cx.update(|cx| store.write(&item, KEYCHAIN_USER, key.as_bytes(), cx))
                .await
                .map_err(not_kept)?;
            if cancel.cancelled() {
                let undo = cx.update(|cx| match &previous {
                    Some(old) => store.write(&item, KEYCHAIN_USER, old, cx),
                    None => store.delete(&item, cx),
                });
                undo.await
                    .map_err(|e| format!("Couldn't take the key back out of your keychain: {e}"))?;
                return Err(CANCELLED.into());
            }
        }
        // Nothing awaits from the last look at `cancel` to here: it can't be called off between.
        cx.update(|cx| {
            let key = new_key.or(kept);
            let mut settings = Settings::load(&pile);
            settings.agent = Some(AgentSettings {
                base_url: OPENROUTER.to_owned(),
                model: model.clone(),
            });
            if let Err(error) = settings.save(&pile) {
                // The key is kept; the model stays as it was.
                if let Some(endpoint) = cx.global_mut::<AgentEndpoint>().0.as_mut() {
                    endpoint.key = key;
                }
                return Err(format!("Couldn't save settings: {error}"));
            }
            cx.set_global(AgentEndpoint(Some(Endpoint {
                base_url: OPENROUTER.to_owned(),
                model,
                key,
            })));
            Ok(())
        })
    })
}

/// Removes the key from the keychain; threads ask for one again. The model stays. The key stays
/// too if the keychain doesn't let it go; the error says why.
pub fn remove_key(cx: &mut App) -> Task<Result<(), String>> {
    let item = key_item(OPENROUTER, cx);
    let store = credentials(cx);
    let (before, turn) = take_turn(cx);
    cx.spawn(async move |cx| {
        let _turn = turn;
        if let Some(before) = before {
            before.await;
        }
        cx.update(|cx| store.delete(&item, cx))
            .await
            .map_err(|e| format!("Couldn't remove the key from your keychain: {e}"))?;
        cx.update(|cx| {
            if let Some(endpoint) = cx.global_mut::<AgentEndpoint>().0.as_mut() {
                endpoint.key = None;
            }
        });
        Ok(())
    })
}

/// Which OpenRouter models a zero-retention provider runs, once known: fetched the first time
/// Settings opens (`check_retention`), or set (`set_retention`).
pub struct Retention(pub Option<Result<pile_agent::zdr::ZeroRetention, String>>);
impl Global for Retention {}

pub fn retention(cx: &App) -> Option<&Result<pile_agent::zdr::ZeroRetention, String>> {
    cx.try_global::<Retention>()?.0.as_ref()
}

/// Asks OpenRouter which models keep nothing, off the UI thread, unless that's known already or
/// being asked.
pub fn check_retention(cx: &mut App) {
    if cx.has_global::<Retention>() {
        return;
    }
    cx.set_global(Retention(None));
    cx.spawn(async move |cx| {
        let fetched = cx
            .background_spawn(async move { pile_agent::zdr::fetch() })
            .await
            .map_err(|e| e.to_string());
        cx.update(|cx| cx.set_global(Retention(Some(fetched))));
    })
    .detach();
}

/// What's known of which models keep nothing, without asking OpenRouter (tests, a list at hand).
pub fn set_retention(known: pile_agent::zdr::ZeroRetention, cx: &mut App) {
    cx.set_global(Retention(Some(Ok(known))));
}

pub enum SetupEvent {
    Connected,
    /// Esc: the setup goes, nothing kept; ⌘↩ asks for it again.
    Closed,
}

/// The form: an OpenRouter key and a model, shown under a thread's note on the first ⌘↩.
pub struct Setup {
    pile: PileDir,
    key: Entity<InputState>,
    model: Entity<InputState>,
    error: Option<SharedString>,
    /// The `set` under way since Enter, called off if the setup closes first.
    connecting: Option<Cancel>,
    focus: FocusHandle,
}

impl EventEmitter<SetupEvent> for Setup {}

impl Setup {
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
        let model = endpoint(cx).map_or(DEFAULT_MODEL.to_owned(), |e| e.model);
        Self {
            pile,
            key: field("sk-or-…", String::new(), true, window, cx),
            model: field(DEFAULT_MODEL, model, false, window, cx),
            error: None,
            connecting: None,
            focus: cx.focus_handle(),
        }
    }

    pub fn focus_in(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.key.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Saves the setup: the key to the keychain, endpoint and model to settings; connected once
    /// both are kept. Enter again while it's under way does nothing.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        if self.connecting.is_some() {
            return;
        }
        let model = self.model.read(cx).value().to_owned();
        let key = Some(self.key.read(cx).value().trim().to_owned()).filter(|k| !k.is_empty());
        let saving = match key {
            None => Task::ready(Err("Paste your OpenRouter key".to_owned())),
            key => {
                let cancel = Cancel::default();
                self.connecting = Some(cancel.clone());
                set(&self.pile, &model, key, &cancel, cx)
            }
        };
        // Detached, so a `set` called off by the setup closing still runs to its end, where it
        // takes back what it wrote.
        cx.spawn(async move |this, cx| {
            let result = saving.await;
            this.update(cx, |this, cx| {
                this.connecting = None;
                match result {
                    Ok(()) => cx.emit(SetupEvent::Connected),
                    Err(error) if error == CANCELLED => {}
                    Err(error) => {
                        this.error = Some(error.into());
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Esc: what Enter started is called off, and the setup goes.
    fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(connecting) = self.connecting.take() {
            connecting.cancel();
        }
        cx.emit(SetupEvent::Closed);
    }

    /// Tab or ⇧Tab: the other field.
    fn other_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.key.focus_handle(cx).is_focused(window) {
            &self.model
        } else {
            &self.key
        };
        to.update(cx, |f, cx| f.focus(window, cx));
    }
}

/// The setup going without Esc (its card closed, the caret put in the page): what Enter started
/// is called off too.
impl Drop for Setup {
    fn drop(&mut self) {
        if let Some(connecting) = self.connecting.take() {
            connecting.cancel();
        }
    }
}

impl Focusable for Setup {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let small = style.type_.small_size;
        let label = |text: &'static str| div().text_size(small).text_color(p.muted).child(text);
        // A single-line input fills the height it's given, so each sits in a box of one line.
        let field = |input: &Entity<InputState>| {
            div()
                .flex_none()
                .h(px(34.))
                .px_2()
                .flex()
                .items_center()
                .border_1()
                .border_color(p.faint)
                .rounded_md()
                .child(Input::new(input))
        };
        div()
            .id("agent-setup")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p(style.space.chrome)
            .border_t_1()
            .border_color(p.faint.opacity(0.5))
            .line_height(gpui_kit::relative(1.4))
            .text_size(style.type_.ui_size * 0.88)
            .on_action(cx.listener(|this, _: &NewLine, _, cx| this.connect(cx)))
            .on_action(cx.listener(|this, _: &IndentItem, window, cx| this.other_field(window, cx)))
            .on_action(
                cx.listener(|this, _: &OutdentItem, window, cx| this.other_field(window, cx)),
            )
            .on_action(cx.listener(|this, _: &CloseSetup, _, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().pb_1().child("Connect OpenRouter"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .text_size(small)
                    .text_color(p.muted)
                    .child("Paste a key from ")
                    .child(
                        div()
                            .id("openrouter-keys")
                            .debug_selector(|| "openrouter-keys".to_owned())
                            .text_color(p.accent)
                            .underline()
                            .cursor_pointer()
                            .on_click(|_, _, cx| cx.open_url(KEYS_URL))
                            .child("openrouter.ai/keys"),
                    )
                    .child(" (OpenRouter is prepaid). It's kept in your keychain."),
            )
            .child(
                div()
                    .pb_2()
                    .text_size(small)
                    .text_color(p.muted)
                    .child(if crate::touch::enabled(cx) { SETUP_LATER_PHONE } else { SETUP_LATER }),
            )
            .child(label("Key"))
            .child(field(&self.key))
            .child(div().h_2())
            .child(label("Model"))
            .child(field(&self.model))
            .children(
                self.error
                    .clone()
                    .map(|e| div().pt_2().text_size(small).text_color(p.danger).child(e)),
            )
            .child(
                div()
                    .pt_2()
                    .text_size(small)
                    .text_color(p.muted)
                    .child("↩ to connect · ⇥ next field · Esc not now"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    /// A home whose `~/Pile` is a link to the folder the notes are in, as on Sahil's Mac.
    fn home() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let notes = home.join("Projects/journal");
        std::fs::create_dir_all(&notes).unwrap();
        std::os::unix::fs::symlink(&notes, home.join("Pile")).unwrap();
        (dir, home, notes)
    }

    #[test]
    fn the_usual_pile_keeps_the_one_key_every_pile_had() {
        let (_dir, home, notes) = home();
        // No PILE_DIR: `~/Pile`, resolved. The item is the endpoint's URL, as it always was.
        assert_eq!(scratch_folder(&notes, None, Some(home.as_os_str())), None);
        assert_eq!(item_for(OPENROUTER, None), OPENROUTER);
        // PILE_DIR naming `~/Pile` (through the link or not) is the same pile.
        for named in [home.join("Pile"), notes.clone()] {
            assert_eq!(
                scratch_folder(&notes, Some(named.as_os_str()), Some(home.as_os_str())),
                None
            );
        }
    }

    #[test]
    fn a_scratch_pile_keeps_its_own_key() {
        let (_dir, home, _) = home();
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().canonicalize().unwrap();
        let folder = scratch_folder(&root, Some(root.as_os_str()), Some(home.as_os_str()));
        assert_eq!(folder.as_deref(), Some(root.as_path()));
        // A walk's HOME pointed away from the real one changes nothing.
        assert_eq!(
            scratch_folder(&root, Some(root.as_os_str()), None).as_deref(),
            Some(root.as_path())
        );
        let item = item_for(OPENROUTER, folder.as_deref());
        assert_ne!(item, OPENROUTER);
        assert!(item.starts_with(OPENROUTER) && item.ends_with(&root.display().to_string()));
    }

    /// The hazard the onboarding walk stepped around: a scratch pile's setup (or Settings'
    /// Remove) writing over the key every other pile of this user reads.
    #[gpui_kit::test]
    async fn a_scratch_piles_key_leaves_the_usual_one_alone(cx: &mut TestAppContext) {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().canonicalize().unwrap();
        let pile = PileDir::new(&root, "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let kept = Rc::new(MemoryCredentials::default());
        kept.kept
            .borrow_mut()
            .insert(OPENROUTER.to_owned(), b"sk-or-the-owners".to_vec());
        let store = kept.clone();
        cx.update(|cx| {
            use_credentials(store, cx);
            cx.set_global(KeyScope(Some(root.clone())));
            cx.set_global(AgentEndpoint(None));
        });
        let own = cx.update(|cx| key_item(OPENROUTER, cx));
        let setting = cx.update(|cx| {
            set(
                &pile,
                DEFAULT_MODEL,
                Some("sk-or-tester".into()),
                &Cancel::default(),
                cx,
            )
        });
        assert_eq!(setting.await, Ok(()));
        assert_eq!(kept.kept(&own).as_deref(), Some(&b"sk-or-tester"[..]));
        assert_eq!(
            kept.kept(OPENROUTER).as_deref(),
            Some(&b"sk-or-the-owners"[..])
        );
        let removing = cx.update(remove_key);
        assert_eq!(removing.await, Ok(()));
        assert_eq!(kept.kept(&own), None);
        assert_eq!(
            kept.kept(OPENROUTER).as_deref(),
            Some(&b"sk-or-the-owners"[..])
        );
    }

    /// A pile with no agent yet, its key kept in `kept` (holding writes until released).
    fn unset(cx: &mut TestAppContext) -> (tempfile::TempDir, PileDir, Rc<MemoryCredentials>) {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(
            dir.path().canonicalize().unwrap(),
            "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
        );
        pile.ensure().unwrap();
        let kept = Rc::new(MemoryCredentials::default());
        kept.hold.set(true);
        let store = kept.clone();
        cx.update(|cx| {
            use_credentials(store, cx);
            cx.set_global(AgentEndpoint(None));
        });
        (dir, pile, kept)
    }

    /// Lets every held keychain change land, and what they lead to.
    fn release_all(kept: &MemoryCredentials, cx: &mut TestAppContext) {
        cx.run_until_parked();
        while kept.release() > 0 {
            cx.run_until_parked();
        }
    }

    fn connect(
        pile: &PileDir,
        key: &str,
        cx: &mut TestAppContext,
    ) -> (Task<Result<(), String>>, Cancel) {
        let cancel = Cancel::default();
        let task = cx.update(|cx| set(pile, DEFAULT_MODEL, Some(key.into()), &cancel, cx));
        (task, cancel)
    }

    /// Enter, then Esc while the keychain is still writing the key: once it has, the key comes
    /// back out (or the one it replaced goes back), and nothing is saved or used.
    #[gpui_kit::test]
    async fn a_set_called_off_while_the_keychain_writes_takes_its_key_back(
        cx: &mut TestAppContext,
    ) {
        for previous in [None, Some(&b"sk-or-before"[..])] {
            let (_dir, pile, kept) = unset(cx);
            if let Some(before) = previous {
                kept.kept
                    .borrow_mut()
                    .insert(OPENROUTER.to_owned(), before.to_vec());
            }
            let (task, cancel) = connect(&pile, "sk-or-new", cx);
            cx.run_until_parked();
            assert_eq!(
                kept.kept(OPENROUTER).as_deref(),
                previous,
                "the write is under way"
            );
            cancel.cancel();
            release_all(&kept, cx);
            assert_eq!(task.await, Err(CANCELLED.to_owned()));
            assert_eq!(
                kept.kept(OPENROUTER).as_deref(),
                previous,
                "the keychain has what it had"
            );
            assert_eq!(Settings::load(&pile).agent, None, "no model saved");
            assert_eq!(cx.update(|cx| endpoint(cx)), None, "and none used");
        }
    }

    #[gpui_kit::test]
    async fn a_set_called_off_before_its_write_writes_nothing(cx: &mut TestAppContext) {
        let (_dir, pile, kept) = unset(cx);
        let (task, cancel) = connect(&pile, "sk-or-new", cx);
        cancel.cancel();
        cx.run_until_parked();
        assert_eq!(kept.release(), 0, "nothing was written");
        assert_eq!(task.await, Err(CANCELLED.to_owned()));
        assert_eq!(kept.kept(OPENROUTER), None);
        assert_eq!(Settings::load(&pile).agent, None);
    }

    /// Called off, then connected again at once: the second waits for the first's key to come
    /// back out, so the taking back never removes the key that's kept.
    #[gpui_kit::test]
    async fn the_next_set_waits_for_a_called_off_one_to_take_its_key_back(cx: &mut TestAppContext) {
        let (_dir, pile, kept) = unset(cx);
        let (first, cancel) = connect(&pile, "sk-or-first", cx);
        cx.run_until_parked();
        cancel.cancel();
        let (second, _) = connect(&pile, "sk-or-second", cx);
        release_all(&kept, cx);
        assert_eq!(first.await, Err(CANCELLED.to_owned()));
        assert_eq!(second.await, Ok(()));
        assert_eq!(kept.kept(OPENROUTER).as_deref(), Some(&b"sk-or-second"[..]));
        assert_eq!(
            cx.update(|cx| endpoint(cx)).and_then(|e| e.key).as_deref(),
            Some("sk-or-second")
        );
        assert_eq!(
            Settings::load(&pile).agent.map(|a| a.model).as_deref(),
            Some(DEFAULT_MODEL)
        );
    }
}
