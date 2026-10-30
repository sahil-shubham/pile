//! The page's side of links (`crate::links`): the list that comes up under a `[[` as you type, and
//! following the link under the caret (`gd`, ⌘-click; `gD`, ⌘⇧-click into a new window).
//!
//! **When the list shows.** Only typing opens it: a keystroke that leaves the caret just after a
//! `[[` and a name being typed (`links::token_at`), outside code, with nothing selected, while the
//! page has the caret (in Vim, in Insert mode). Moving the caret alone never opens it, so walking
//! through a page full of links stays quiet. Once open, it follows the caret: the name is what's
//! between the `[[` and the caret, so moving left narrows what it matches; leaving that `[[`
//! (before it, past a `]]`, onto another line), selecting, or leaving Insert mode closes it. Esc
//! closes it and keeps it closed while the caret is still in that `[[`, so `[[` can be typed as
//! text; Vim's Esc also leaves Insert mode, as always.
//!
//! **Keys while it shows.** ↓ / ⌃N / ⌃J and ↑ / ⌃P / ⌃K move (wrapping); Enter or Tab chooses;
//! clicking a row chooses it. Choosing a note links it; choosing **New note …** makes the note
//! (empty, a pile page) and links it, as one undoable edit in the page.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, KeystrokeEvent, MouseButton, Window, anchored,
    deferred, div, point, px,
};
use nucleo_matcher::{Config, Matcher};
use pile_core::Doc;
use pile_core::time::now;
use pile_vim::Mode;

use super::{Lasts, NAMES_FRESH, Pad};
use crate::links::{self, Action, Follow, Note, Suggestion, Token};
use crate::markdown::{self, Role};
use crate::style::Style;

/// The list under a `[[` being typed.
pub(super) struct LinkMenu {
    /// Where the `[[` starts.
    anchor: usize,
    query: String,
    items: Vec<Suggestion>,
    selected: usize,
}

/// The open list as tests see it.
#[derive(Debug, PartialEq)]
pub struct MenuShown {
    /// What's typed after the `[[`, up to the caret.
    pub query: String,
    /// Each row's label and file.
    pub rows: Vec<(String, String)>,
    /// The highlighted row.
    pub selected: usize,
}

/// What the page keeps for links: the open list, the `[[` Esc closed, and the folder's notes.
pub(super) struct Links {
    menu: Option<LinkMenu>,
    dismissed: Option<usize>,
    /// The folder's Markdown files, listed off the UI thread, and when.
    pub(super) notes: Option<(Arc<Vec<Note>>, Instant)>,
    listing: bool,
    matcher: Matcher,
}

impl Default for Links {
    fn default() -> Self {
        Self {
            menu: None,
            dismissed: None,
            notes: None,
            listing: false,
            matcher: Matcher::new(Config::DEFAULT),
        }
    }
}

impl Pad {
    /// Keeps the list in step with the text and the caret. `typed`: this follows an edit (only an
    /// edit opens it).
    pub(super) fn update_link_menu(
        &mut self,
        typed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let token = self.link_token(window, cx);
        let here = token.as_ref().map(|t| t.start);
        if self.links.dismissed.is_some() && self.links.dismissed != here {
            self.links.dismissed = None;
        }
        let Some(token) = token else {
            self.close_link_menu(cx);
            return;
        };
        match &mut self.links.menu {
            Some(menu) if menu.anchor == token.start => {
                if menu.query != token.query {
                    menu.query = token.query;
                    self.refresh_link_items();
                    cx.notify();
                }
            }
            _ if typed && self.links.dismissed != Some(token.start) => {
                self.links.menu = Some(LinkMenu {
                    anchor: token.start,
                    query: token.query,
                    items: Vec::new(),
                    selected: 0,
                });
                self.refresh_link_items();
                let stale = self
                    .links
                    .notes
                    .as_ref()
                    .is_none_or(|(_, at)| at.elapsed() > NAMES_FRESH);
                if stale {
                    self.list_notes(None, window, cx);
                }
                cx.notify();
            }
            _ => self.close_link_menu(cx),
        }
    }

    /// The `[[` the caret is typing a name after, when the list may show for it.
    fn link_token(&self, window: &Window, cx: &App) -> Option<Token> {
        let typing = self.vim.as_ref().is_none_or(|v| v.mode() == Mode::Insert);
        if !typing || self.card.is_some() || !self.editor_focused(window, cx) {
            return None;
        }
        let editor = self.editor.read(cx);
        let main = editor.selection().main();
        if !main.is_empty() {
            return None;
        }
        let text = editor.text().to_string();
        let token = links::token_at(&text, main.head())?;
        let roles = markdown::marks(&text);
        let in_code = roles
            .get(token.start)
            .is_some_and(|r| r.has(Role::Code) || r.has(Role::CodeBlock) || r.has(Role::Meta));
        (!in_code).then_some(token)
    }

    /// A new page on screen: nothing carries over.
    pub(super) fn close_link_menu_for_load(&mut self) {
        self.links.menu = None;
        self.links.dismissed = None;
    }

    pub(super) fn close_link_menu(&mut self, cx: &mut Context<Self>) {
        if self.links.menu.take().is_some() {
            cx.notify();
        }
    }

    /// A link still being typed: its list open, or closed by Esc with the caret still in it.
    pub(super) fn typing_link(&self) -> bool {
        self.links.menu.is_some() || self.links.dismissed.is_some()
    }

    fn refresh_link_items(&mut self) {
        let Some(mut menu) = self.links.menu.take() else {
            return;
        };
        let note = self.path();
        let notes = self.links.notes.as_ref().map(|(n, _)| n.as_slice());
        menu.items = links::suggest(
            &menu.query,
            note.as_deref(),
            &self.root,
            notes,
            &mut self.links.matcher,
        );
        menu.selected = 0;
        self.links.menu = Some(menu);
    }

    /// Lists the folder's notes off the UI thread; then refreshes the list, and follows `then`'s
    /// link (into a new window if it says so) if a follow was waiting on them.
    pub(super) fn list_notes(
        &mut self,
        then: Option<(links::Target, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.links.listing && then.is_none() {
            return;
        }
        self.links.listing = true;
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let notes = cx
                .background_spawn(async move { links::list_notes(&root) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.links.notes = Some((Arc::new(notes), Instant::now()));
                this.links.listing = false;
                if this.links.menu.is_some() {
                    this.refresh_link_items();
                    cx.notify();
                }
                this.peek_names_listed(window, cx);
                if let Some((target, new_window)) = then {
                    this.follow(target, new_window, true, window, cx);
                }
            });
        })
        .detach();
    }

    /// A key while the list shows. Returns whether the list took it.
    pub(super) fn link_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.links.menu.is_none() || !self.editor_focused(window, cx) {
            return false;
        }
        // An input method composing (Japanese, Chinese) gets its keys.
        let composing = self.editor.read(cx).marked_range().is_some();
        if composing {
            return false;
        }
        let stroke = &event.keystroke;
        let mods = stroke.modifiers;
        if mods.platform || mods.alt || mods.function {
            return false;
        }
        let step = match (stroke.key.as_str(), mods.control) {
            ("down", false) | ("n" | "j", true) => Some(1isize),
            ("up", false) | ("p" | "k", true) => Some(-1),
            _ => None,
        };
        if let Some(step) = step {
            if let Some(menu) = self.links.menu.as_mut()
                && !menu.items.is_empty()
            {
                let n = menu.items.len() as isize;
                menu.selected = (menu.selected as isize + step).rem_euclid(n) as usize;
                cx.notify();
            }
            return true;
        }
        match stroke.key.as_str() {
            "enter" | "tab" if !mods.control && !mods.shift => {
                let selected = self.links.menu.as_ref().map_or(0, |m| m.selected);
                self.accept_link(selected, window, cx);
                true
            }
            "escape" => {
                self.links.dismissed = self.links.menu.as_ref().map(|m| m.anchor);
                self.close_link_menu(cx);
                // In Vim, Esc goes on to leave Insert mode.
                self.vim.is_none()
            }
            _ => false,
        }
    }

    /// Chooses row `ix`: links the note, making it first if it's new.
    fn accept_link(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.links.menu.as_ref() else {
            return;
        };
        let Some(item) = menu.items.get(ix).cloned() else {
            return;
        };
        let anchor = menu.anchor;
        let (path, label, create) = match item.action {
            Action::Link { path, label } => (path, label, false),
            Action::Create { path, label } => (path, label, true),
            Action::Invalid(_) => return,
        };
        let Some(token) = self.link_token(window, cx).filter(|t| t.start == anchor) else {
            self.close_link_menu(cx);
            return;
        };
        if create && !self.make_note(&path, cx) {
            self.close_link_menu(cx);
            return;
        }
        let note_dir = self.note_dir();
        let link = links::link(&note_dir, &path, &label);
        self.links.menu = None;
        let at = token.replace.start + link.len();
        self.edit(
            token.replace,
            &link,
            at..at,
            pile_markdown::UserEvent::Input(pile_markdown::Input::Type),
            cx,
        );
        cx.notify();
    }

    /// The folder of the note on screen (the window's folder if it has none).
    pub(super) fn note_dir(&self) -> std::path::PathBuf {
        self.path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.root.clone())
    }

    /// Makes the note at `path` (empty, a pile page) and adds it to the listed notes, so links
    /// find it at once; `[[` and the picker's new note both make notes this way. A note already
    /// there is left as it is. False, with a notice, when it couldn't be made.
    pub(super) fn make_note(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        match Doc::create_page(path, &self.pile, "", &now()) {
            Ok(None) => true,
            Ok(Some(_)) => {
                if let Some((notes, _)) = self.links.notes.as_mut() {
                    Arc::make_mut(notes).push(Note {
                        rel: links::relative_path(&self.root, path)
                            .to_string_lossy()
                            .replace('\\', "/"),
                        path: path.to_path_buf(),
                        modified: Some(std::time::SystemTime::now()),
                    });
                }
                self.week_note_made(path, cx);
                true
            }
            Err(error) => {
                self.say(
                    format!("Couldn't make {}: {error}", path.display()),
                    Lasts::UntilTyping,
                    cx,
                );
                false
            }
        }
    }

    /// `gd`, ⌥↩: opens what the link under the caret (or just before it, as the preview takes
    /// it) leads to; `gD`, ⌥⇧↩: in a new window (`new_window`). Whether there was a link there.
    pub(super) fn follow_link(
        &mut self,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = self.editor.read(cx);
        let head = editor.selection().main().head();
        let text = editor.text().to_string();
        let after_link = links::link_at(&text, head).is_none()
            && (text[..head].ends_with(']') || text[..head].ends_with(')'));
        let at = if after_link { head - 1 } else { head };
        self.follow_link_at(at, new_window, window, cx)
    }

    /// ⌘-click, ⌘⇧-click (`pile_editor::EditorEvent::LinkClicked`), `gd`: opens what the link at
    /// byte `at` of the editor's text leads to, here or in a new window. Whether there was one.
    pub(super) fn follow_link_at(
        &mut self,
        at: usize,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let target = links::link_at(&self.editor.read(cx).text().to_string(), at);
        let found = target.is_some();
        if let Some(target) = target {
            self.follow(target, new_window, false, window, cx);
        }
        found
    }

    /// Opens what `target` leads to, here or in a new window. A link that only its name could
    /// find waits for the notes to be listed (once: `listed`). Web links open in the browser.
    fn follow(
        &mut self,
        target: links::Target,
        new_window: bool,
        listed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let notes = self.links.notes.as_ref().map(|(n, _)| n.as_slice());
        let days = self.pile.days();
        let note = self.path();
        match links::resolve(
            &target,
            note.as_deref(),
            &self.note_dir(),
            &self.root,
            &days,
            notes,
        ) {
            Follow::Open(path) if new_window => self.open_in_new_window(path, None, cx),
            Follow::Open(path) => self.open_here(path, None, window, cx),
            Follow::Url(url) => cx.open_url(&url),
            Follow::NotFound(_) if !listed => {
                self.list_notes(Some((target, new_window)), window, cx)
            }
            Follow::NotFound(name) => {
                self.say(format!("No note at {name}"), Lasts::UntilTyping, cx);
            }
        }
    }

    /// The list, for tests.
    pub fn link_menu(&self) -> Option<MenuShown> {
        let menu = self.links.menu.as_ref()?;
        Some(MenuShown {
            query: menu.query.clone(),
            rows: menu
                .items
                .iter()
                .map(|s| (s.label.clone(), s.detail.clone()))
                .collect(),
            selected: menu.selected,
        })
    }

    /// The list, drawn under the `[[` it's for (above it when there's no room below), from the
    /// editor's last layout.
    pub(super) fn render_link_menu(
        &self,
        style: &Style,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.links.menu.as_ref()?;
        if menu.items.is_empty() || !self.editor_focused(window, cx) {
            return None;
        }
        let at = self.visible_bounds(menu.anchor, cx)?;
        let p = style.palette;
        let rows = menu.items.iter().enumerate().map(|(ix, item)| {
            let (label_color, invalid) = match item.action {
                Action::Link { .. } => (p.ink, false),
                Action::Create { .. } => (p.accent, false),
                Action::Invalid(_) => (p.muted, true),
            };
            div()
                .id(("link-row", ix))
                .flex()
                .items_baseline()
                .justify_between()
                .gap_3()
                .px_2()
                .py(px(3.))
                .rounded(px(4.))
                .when(ix == menu.selected && !invalid, |row| row.bg(p.selection))
                .when(!invalid, |row| {
                    row.cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.accept_link(ix, window, cx);
                        }),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(label_color)
                        .child(crate::private::shown(&item.label, cx)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(style.type_.small_size)
                        .text_color(p.muted)
                        .child(crate::private::shown(&item.detail, cx)),
                )
        });
        let card = div()
            .id("link-menu")
            .min_w(px(280.))
            .max_w(px(520.))
            .p_1()
            .flex()
            .flex_col()
            .bg(p.paper)
            .border_1()
            .border_color(p.faint)
            .rounded(px(6.))
            .shadow_md()
            .text_size(style.type_.body_size * 0.9)
            .font_family(style.type_.body_family.clone())
            .children(rows);
        Some(
            deferred(
                anchored()
                    .position(point(at.left() - px(8.), at.bottom() + px(2.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
