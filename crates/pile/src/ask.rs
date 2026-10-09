//! Ask: the thread panel beside the page. ⌘L asks about the selection (or the page), ⌘↩ sends,
//! the answer streams in, ⌘. stops it, Esc goes back to the page. The conversation runs on its own
//! thread (`pile_agent::Session`); its events arrive over a channel and only this panel repaints.
//!
//! The first ⌘L without an endpoint shows the setup: base URL, model, key. The endpoint and model
//! go to `.pile/settings.json`, the key to the macOS keychain.

use std::sync::mpsc;
use std::time::Duration;

use gpui_kit::base::input::{Enter, Input, InputState, Textarea, TextareaState};
use gpui_kit::base::text::TextView;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton, Render, ScrollHandle,
    SharedString, Window, div, px,
};
use pile_agent::endpoint::{Endpoint, OPENROUTER};
use pile_agent::{Config, Event, Question, Session};
use pile_core::PileDir;

use crate::settings::{AgentSettings, Settings};
use crate::style::Style;
use crate::{IndentItem, NewLine, OutdentItem};

/// The panel's key context; its bindings are in `crate::init`.
pub const CONTEXT: &str = "AskPanel";
const KEYCHAIN_USER: &str = "api-key";
/// How often the agent's events are taken in while an answer streams: once a frame.
const POLL: Duration = Duration::from_millis(16);

/// What the next question is about, taken from the page when ⌘L is pressed.
#[derive(Clone, Debug, Default)]
pub struct About {
    /// The page, relative to the pile.
    pub page: String,
    /// The selection, if there was one.
    pub quote: Option<String>,
    /// The page as it is on screen.
    pub page_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Answering,
    Done,
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Turn {
    pub quote: Option<String>,
    pub question: String,
    /// One line per tool the agent used: "read_file days/2026-10-09.md".
    pub tools: Vec<String>,
    pub answer: String,
    pub status: Status,
}

struct Setup {
    base_url: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    error: Option<SharedString>,
}

pub struct Ask {
    pile: PileDir,
    endpoint: Option<Endpoint>,
    setup: Option<Setup>,
    session: Option<Session>,
    turns: Vec<Turn>,
    about: About,
    composer: Entity<TextareaState>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    events: Option<mpsc::Receiver<Event>>,
    /// How many questions the agent has finished with; it answers them in order.
    answered: usize,
    polling: bool,
}

impl Ask {
    pub fn new(pile: PileDir, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .placeholder("Ask about this…")
        });
        let endpoint = Settings::load(&pile).agent.map(|a| Endpoint {
            base_url: a.base_url,
            model: a.model,
            key: None,
        });
        let this = Self {
            pile,
            endpoint,
            setup: None,
            session: None,
            turns: Vec::new(),
            about: About::default(),
            composer,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            events: None,
            answered: 0,
            polling: false,
        };
        this.load_key(cx);
        this
    }

    /// Reads the endpoint's key from the keychain in the background.
    fn load_key(&self, cx: &mut Context<Self>) {
        let Some(endpoint) = &self.endpoint else {
            return;
        };
        let read = cx.read_credentials(&endpoint.base_url);
        let url = endpoint.base_url.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Some((_, key))) = read.await {
                let _ = this.update(cx, |this, _| {
                    if let Some(endpoint) = this.endpoint.as_mut().filter(|e| e.base_url == url) {
                        endpoint.key = String::from_utf8(key).ok();
                    }
                });
            }
        })
        .detach();
    }

    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    pub fn is_setting_up(&self) -> bool {
        self.setup.is_some()
    }

    pub fn setup_error(&self) -> Option<&str> {
        self.setup.as_ref().and_then(|s| s.error.as_deref())
    }

    pub fn is_answering(&self) -> bool {
        self.turns
            .last()
            .is_some_and(|t| t.status == Status::Answering)
    }

    /// The quote waiting to go with the next question.
    pub fn quote(&self) -> Option<&str> {
        self.about.quote.as_deref()
    }

    /// Whether keyboard focus is in the panel.
    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// ⌘L: a new thread about `about`. The composer gets focus.
    pub fn start(&mut self, about: About, window: &mut Window, cx: &mut Context<Self>) {
        self.session = None;
        self.events = None;
        self.turns.clear();
        self.about = about;
        self.composer
            .update(cx, |c, cx| c.set_value("", window, cx));
        self.focus_in(window, cx);
    }

    /// ⌥⌘L: another quote for the current thread.
    pub fn add_quote(&mut self, about: About, window: &mut Window, cx: &mut Context<Self>) {
        let quote = match (self.about.quote.take(), about.quote) {
            (Some(old), Some(new)) => Some(format!("{old}\n\n{new}")),
            (old, new) => new.or(old),
        };
        self.about = About { quote, ..about };
        self.focus_in(window, cx);
    }

    /// Focuses the composer, or the setup form if there's no endpoint yet.
    pub fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.endpoint.is_none() && self.setup.is_none() {
            self.show_setup(window, cx);
        }
        match &self.setup {
            Some(setup) => setup.base_url.update(cx, |i, cx| i.focus(window, cx)),
            None => self.composer.update(cx, |c, cx| c.focus(window, cx)),
        }
        cx.notify();
    }

    fn show_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.endpoint.clone();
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
        self.setup = Some(Setup {
            base_url: field(
                "https://openrouter.ai/api/v1",
                current
                    .as_ref()
                    .map_or(OPENROUTER.into(), |e| e.base_url.clone()),
                false,
                window,
                cx,
            ),
            model: field(
                "Model, e.g. anthropic/claude-sonnet-4.5 or llama3.2",
                current.as_ref().map_or(String::new(), |e| e.model.clone()),
                false,
                window,
                cx,
            ),
            key: field(
                "API key (not needed on this Mac)",
                String::new(),
                true,
                window,
                cx,
            ),
            error: None,
        });
    }

    /// Saves the setup: endpoint and model to settings, the key to the keychain.
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.setup else { return };
        let base_url = setup
            .base_url
            .read(cx)
            .value()
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let model = setup.model.read(cx).value().trim().to_owned();
        let key = Some(setup.key.read(cx).value().trim().to_owned()).filter(|k| !k.is_empty());
        let endpoint = Endpoint {
            base_url: base_url.clone(),
            model: model.clone(),
            key: key.clone(),
        };
        let check = if model.is_empty() {
            Err("Choose a model".to_owned())
        } else {
            endpoint.request(&[], &[]).map(|_| ()).map_err(|e| {
                let mut e = e.to_string();
                e[..1].make_ascii_uppercase();
                e
            })
        };
        if let Err(error) = check {
            setup.error = Some(error.into());
            cx.notify();
            return;
        }
        let mut settings = Settings::load(&self.pile);
        settings.agent = Some(AgentSettings {
            base_url: base_url.clone(),
            model,
        });
        if let Err(error) = settings.save(&self.pile) {
            setup.error = Some(format!("Couldn't save settings: {error}").into());
            cx.notify();
            return;
        }
        if let Some(key) = &key {
            cx.write_credentials(&base_url, KEYCHAIN_USER, key.as_bytes())
                .detach();
        }
        self.endpoint = Some(endpoint);
        self.setup = None;
        self.session = None;
        self.focus_in(window, cx);
    }

    /// ⌘↩: sends the composer's text with the quote (or page) it's about.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.setup.is_some() {
            return self.connect(window, cx);
        }
        let text = self.composer.read(cx).value().trim().to_owned();
        if text.is_empty() || self.is_answering() {
            return;
        }
        let Some(endpoint) = self.endpoint.clone() else {
            return;
        };
        if self.session.is_none() {
            let (tx, rx) = mpsc::channel();
            let config = Config {
                endpoint,
                root: self.pile.root().to_path_buf(),
                threads: self.pile.private().join("threads"),
            };
            self.session = Some(Session::spawn(config, move |event| {
                let _ = tx.send(event);
            }));
            self.events = Some(rx);
            self.answered = 0;
        }
        let quote = self.about.quote.take();
        // The whole page goes with the first question when there's no selection; after that the
        // agent can read it itself.
        let first = self.turns.is_empty();
        let question = Question {
            text: text.clone(),
            page: Some(self.about.page.clone()).filter(|p| !p.is_empty()),
            quote: quote.clone(),
            page_text: (quote.is_some() || first).then(|| self.about.page_text.clone()),
        };
        if let Some(session) = &self.session {
            session.ask(question);
        }
        self.turns.push(Turn {
            quote,
            question: text,
            tools: Vec::new(),
            answer: String::new(),
            status: Status::Answering,
        });
        self.composer
            .update(cx, |c, cx| c.set_value("", window, cx));
        self.scroll.scroll_to_bottom();
        self.poll(cx);
        cx.notify();
    }

    /// Takes in the agent's events every frame while an answer is on its way, and stops once
    /// every question sent has its last event. Polled, like the page's writer, so the agent's
    /// thread never wakes the UI (and tests stay deterministic); nothing runs while idle.
    fn poll(&mut self, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        self.polling = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                match this.update(cx, |this, cx| this.take_events(cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Returns whether to keep polling.
    fn take_events(&mut self, cx: &mut Context<Self>) -> bool {
        let events: Vec<Event> = self
            .events
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for event in events {
            self.on_event(event, cx);
        }
        let waiting = self.answered < self.turns.len() && self.session.is_some();
        self.polling = waiting;
        waiting
    }

    /// ⌘.: stops the answer at once; what arrived stays.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let (Some(session), Some(turn)) = (&self.session, self.turns.last_mut())
            && turn.status == Status::Answering
        {
            session.stop();
            turn.status = Status::Stopped;
            cx.notify();
        }
    }

    /// The last answer, as markdown (⌘⇧C copies it).
    pub fn last_answer(&self) -> Option<&str> {
        self.turns
            .iter()
            .rev()
            .map(|t| t.answer.as_str())
            .find(|a| !a.is_empty())
    }

    /// Applies an event to the turn the agent is working on (questions are answered in order).
    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let Some(turn) = self.turns.get_mut(self.answered) else {
            return;
        };
        let last = matches!(event, Event::Done | Event::Stopped | Event::Failed(_));
        // After ⌘. the panel has already let go; late pieces of the stopped answer are dropped.
        if turn.status == Status::Answering {
            match event {
                Event::Text(text) => turn.answer.push_str(&text),
                Event::Tool { name, detail } => turn
                    .tools
                    .push(format!("{name} {detail}").trim().to_owned()),
                Event::Done => turn.status = Status::Done,
                Event::Stopped => turn.status = Status::Stopped,
                Event::Failed(error) => turn.status = Status::Failed(error),
            }
            self.scroll.scroll_to_bottom();
            cx.notify();
        }
        if last {
            self.answered += 1;
        }
    }

    /// Blocks until the agent has answered everything sent and its events are in. For tests.
    pub fn settle(&self) {
        if let Some(session) = &self.session {
            session.settle();
        }
    }

    /// Enter: a newline in the composer; in the setup form, connect.
    fn new_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.setup.is_some() {
            self.connect(window, cx);
        } else {
            window.dispatch_action(
                Box::new(Enter {
                    secondary: false,
                    shift: false,
                }),
                cx,
            );
        }
    }

    /// Tab: the next setup field.
    fn next_field(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = &self.setup else { return };
        let fields = [&setup.base_url, &setup.model, &setup.key];
        let at = fields
            .iter()
            .position(|f| f.focus_handle(cx).is_focused(window))
            .unwrap_or(0);
        let next = if back { (at + 2) % 3 } else { (at + 1) % 3 };
        fields[next].update(cx, |f, cx| f.focus(window, cx));
    }

    fn render_setup(&self, setup: &Setup, style: &Style) -> impl IntoElement {
        let p = style.palette;
        let label = |text: &'static str| {
            div()
                .text_size(style.type_.small_size)
                .text_color(p.muted)
                .child(text)
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p(style.space.chrome)
            .child(div().child("Connect a model"))
            .child(
                div()
                    .text_size(style.type_.small_size)
                    .text_color(p.muted)
                    .child(
                        "OpenRouter (only providers that keep nothing), a model on this Mac \
                         (Ollama: http://localhost:11434/v1, LM Studio: http://localhost:1234/v1), \
                         or any OpenAI-compatible endpoint.",
                    ),
            )
            .child(label("Endpoint"))
            .child(Input::new(&setup.base_url))
            .child(label("Model"))
            .child(Input::new(&setup.model))
            .child(label("Key"))
            .child(Input::new(&setup.key))
            .children(
                setup
                    .error
                    .clone()
                    .map(|e| div().text_color(p.danger).child(e)),
            )
            .child(
                div()
                    .text_size(style.type_.small_size)
                    .text_color(p.muted)
                    .child("↩ to connect"),
            )
    }

    fn render_turn(&self, i: usize, turn: &Turn, style: &Style) -> impl IntoElement {
        let p = style.palette;
        let small = style.type_.small_size;
        let status = match &turn.status {
            Status::Answering if turn.answer.is_empty() && turn.tools.is_empty() => {
                Some(("…".to_owned(), p.muted))
            }
            Status::Stopped => Some(("Stopped".to_owned(), p.muted)),
            Status::Failed(e) => Some((e.clone(), p.danger)),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .when(i > 0, |d| d.border_t_1().border_color(p.faint.opacity(0.5)))
            .children(turn.quote.clone().map(|q| {
                div()
                    .pl_2()
                    .border_l_2()
                    .border_color(p.faint)
                    .text_color(p.muted)
                    .child(q)
            }))
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .child(turn.question.clone()),
            )
            .children(
                turn.tools
                    .iter()
                    .map(|t| div().text_size(small).text_color(p.muted).child(t.clone())),
            )
            .when(!turn.answer.is_empty(), |d| {
                d.child(TextView::markdown(("answer", i), turn.answer.clone()).selectable(true))
            })
            .children(
                status.map(|(text, color)| div().text_size(small).text_color(color).child(text)),
            )
    }
}

impl Focusable for Ask {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let small = style.type_.small_size;
        let title = self
            .turns
            .first()
            .map(|t| t.question.chars().take(60).collect::<String>())
            .unwrap_or_else(|| "Ask".into());
        let chip = self.endpoint.as_ref().map(Endpoint::label);
        let body: gpui_kit::AnyElement = match &self.setup {
            Some(setup) => self.render_setup(setup, &style).into_any_element(),
            None => div()
                .id("thread")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .px(style.space.chrome)
                .children(
                    self.turns
                        .iter()
                        .enumerate()
                        .map(|(i, t)| self.render_turn(i, t, &style)),
                )
                .into_any_element(),
        };
        let composer =
            self.setup.is_none().then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p(style.space.chrome)
                    .border_t_1()
                    .border_color(p.faint.opacity(0.5))
                    .children(self.about.quote.clone().map(|q| {
                        div()
                            .pl_2()
                            .border_l_2()
                            .border_color(p.faint)
                            .text_size(small)
                            .text_color(p.muted)
                            .max_h(px(80.))
                            .overflow_hidden()
                            .child(q)
                    }))
                    .child(Textarea::new(&self.composer))
                    .child(div().text_size(small).text_color(p.muted).child(
                        if self.is_answering() {
                            "⌘. to stop"
                        } else {
                            "⌘↩ to send · Esc to go back to the page"
                        },
                    ))
            });
        div()
            .id("ask")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .w(style.space.panel)
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(p.faint.opacity(0.5))
            .bg(p.paper)
            .text_size(style.type_.body_size * 0.88)
            .on_action(cx.listener(|this, _: &NewLine, window, cx| this.new_line(window, cx)))
            .on_action(
                cx.listener(|this, _: &IndentItem, window, cx| this.next_field(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OutdentItem, window, cx| this.next_field(true, window, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .h(style.space.titlebar)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(style.space.chrome)
                    .text_size(small)
                    .text_color(p.muted)
                    .child(div().overflow_hidden().whitespace_nowrap().child(title))
                    .children(chip.map(|c| div().flex_none().child(c))),
            )
            .child(body)
            .children(composer)
    }
}
