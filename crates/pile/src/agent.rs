//! The agent's endpoint, for the whole app, and the setup that connects one: the first ⌘↩ in a
//! thread without a model asks for an OpenRouter key and a model, and Settings changes them
//! (`set`, `remove_key`). The model goes to `.pile/settings.json`, the key to the keychain
//! (`Credentials`); either changes here only once it's kept there. (Other OpenAI-compatible
//! endpoints work through `settings.json`'s `base_url`; the setup only offers OpenRouter for now.)

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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
/// and failing with `fail`'s error while it's set.
#[derive(Default)]
pub struct MemoryCredentials {
    kept: RefCell<HashMap<String, Vec<u8>>>,
    pub fail: RefCell<Option<String>>,
}

impl MemoryCredentials {
    /// What's kept for `url`.
    pub fn kept(&self, url: &str) -> Option<Vec<u8>> {
        self.kept.borrow().get(url).cloned()
    }

    fn failed(&self) -> Result<(), String> {
        self.fail.borrow().clone().map_or(Ok(()), Err)
    }
}

impl Credentials for MemoryCredentials {
    fn read(&self, url: &str, _: &mut App) -> Task<Result<Option<Vec<u8>>, String>> {
        Task::ready(self.failed().map(|()| self.kept(url)))
    }

    fn write(&self, url: &str, _: &str, secret: &[u8], _: &mut App) -> Task<Result<(), String>> {
        Task::ready(self.failed().map(|()| {
            self.kept
                .borrow_mut()
                .insert(url.to_owned(), secret.to_vec());
        }))
    }

    fn delete(&self, url: &str, _: &mut App) -> Task<Result<(), String>> {
        Task::ready(self.failed().map(|()| {
            self.kept.borrow_mut().remove(url);
        }))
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

/// Where threads are sent, once set up; the key is read from the keychain in the background.
pub struct AgentEndpoint(Option<Endpoint>);
impl Global for AgentEndpoint {}

/// Reads the endpoint from the pile's settings, and its key from the keychain.
pub fn init(pile: &PileDir, cx: &mut App) {
    let endpoint = Settings::load(pile).agent.map(|a| Endpoint {
        base_url: a.base_url,
        model: a.model,
        key: None,
    });
    if let Some(endpoint) = &endpoint {
        let read = credentials(cx).read(&endpoint.base_url, cx);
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

/// Sets the model threads go to (OpenRouter), and the key when one is given: the key to the
/// keychain first, then the model to the pile's settings. Nothing changes if the keychain
/// doesn't take the key; the error says why. If the settings can't be saved after it did, the
/// new key is used with the model as it was.
pub fn set(
    pile: &PileDir,
    model: &str,
    key: Option<String>,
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
    let write = new_key
        .as_ref()
        .map(|key| credentials(cx).write(OPENROUTER, KEYCHAIN_USER, key.as_bytes(), cx));
    let pile = pile.clone();
    cx.spawn(async move |cx| {
        if let Some(write) = write {
            write
                .await
                .map_err(|e| format!("Couldn't keep the key in your keychain: {e}"))?;
        }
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
    let delete = credentials(cx).delete(OPENROUTER, cx);
    cx.spawn(async move |cx| {
        delete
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
}

/// The form: an OpenRouter key and a model.
pub struct Setup {
    pile: PileDir,
    key: Entity<InputState>,
    model: Entity<InputState>,
    error: Option<SharedString>,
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
    /// both are kept.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx).value().to_owned();
        let key = Some(self.key.read(cx).value().trim().to_owned()).filter(|k| !k.is_empty());
        let saving = match key {
            None => Task::ready(Err("Paste your OpenRouter key".to_owned())),
            key => set(&self.pile, &model, key, cx),
        };
        cx.spawn(async move |this, cx| {
            let result = saving.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => cx.emit(SetupEvent::Connected),
                Err(error) => {
                    this.error = Some(error.into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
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
            .text_size(style.type_.body_size * 0.88)
            .on_action(cx.listener(|this, _: &NewLine, _, cx| this.connect(cx)))
            .on_action(cx.listener(|this, _: &IndentItem, window, cx| this.other_field(window, cx)))
            .on_action(
                cx.listener(|this, _: &OutdentItem, window, cx| this.other_field(window, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().pb_1().child("Connect OpenRouter"))
            .child(
                div()
                    .pb_2()
                    .text_size(small)
                    .text_color(p.muted)
                    .child("Paste a key from openrouter.ai/keys. It's kept in your keychain."),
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
                    .child("↩ to connect · ⇥ next field"),
            )
    }
}
