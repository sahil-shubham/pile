//! The find bar (`docs/research/editor-core/e7/modes-find.md` §3.8): under the title bar, above the page, as
//! Typora's panel and Zed's toolbar sit. A query field, Match Case, Whole Word, Regex and Match Accents toggles,
//! the count ("3 of 17", red at none), previous and next, and with ⌥⌘F a replace field with Replace and All.
//!
//! The search itself is the page editor's session (`pile_editor::find`): it runs off the UI thread, keeps the
//! matches mapped through edits, lifts focus mode while it shows them and centres a jump. The bar sends it the
//! query as it is typed (an input method's marked text waits for its commit) and steps, replaces and closes it.
//!
//! Keys: ⌘F opens it with the query field's text selected, seeded from a one-line selection of at most 100
//! characters or else the session's query (Vim's last search, with its case) or the last query; ⌥⌘F with the
//! replace row; ⌘G and ⇧⌘G step, with the bar closed too; ⌘E uses the selection for find without opening it. In the
//! bar: Enter and ⇧Enter step (Enter in the replace field replaces and goes on), ⌥⌘Enter replaces all, Tab moves
//! between the fields, Esc closes it, selects the current match and focuses the page. The query goes to the Mac's
//! find pasteboard (⌘E in another app, then ⌘G here, as Zed does), and to Vim's `n`. Vim's `/` closes the bar and
//! shows its matches with the same highlights (`pile_editor::find`).
//!
//! Private mode: the fields are disguised as every pile field is (gpui-base's display transform); the search runs
//! over the real text and the count is real (§3.7).

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EntityInputHandler, Focusable, IntoElement, KeyBinding, Subscription, Window, div, px};
use pile_editor::{Direction, MarkdownEditor};
use pile_markdown::search::{Accents, SearchQuery};

use super::Pad;
use crate::style::Style;

/// The bar's key context: its keys win over the fields' own there.
pub const CONTEXT: &str = "FindBar";
/// The longest selection ⌘F and ⌘E take as the query (CM6's `defaultQuery`).
const SEED_MAX: usize = 100;

gpui_kit::actions!(
    pile,
    [
        /// ⌘F: the find bar, its query selected.
        Find,
        /// ⌥⌘F: the find bar with its replace field.
        FindAndReplace,
        /// ⌘G: the next match, selected.
        FindNext,
        /// ⇧⌘G: the match before, selected.
        FindPrevious,
        /// ⌘E: the selection as the query, without opening the bar.
        UseSelectionForFind,
        /// Esc in the find bar: close it, the current match selected.
        CloseFind,
        /// Enter in the find bar's query; in its replace field, replace and go on.
        FindBarEnter,
        /// ⇧Enter in the find bar: the match before.
        FindBarShiftEnter,
        /// ⌥⌘Enter in the find bar: replace every match.
        ReplaceAll,
        /// Tab in the find bar: the other field.
        FindBarNextField,
    ]
);

/// The bar's keys. Called from `crate::init`, after the fields' own bindings.
pub fn init(cx: &mut App) {
    let bar = Some(CONTEXT);
    let field = "FindBar > Input";
    cx.bind_keys([
        KeyBinding::new("cmd-f", Find, None),
        // In the bar's own fields, over gpui-base's ⌘F (its search), so ⌘F there selects the query again. Only
        // there: Settings', the agent setup's and the picker's fields keep their own keys.
        KeyBinding::new("cmd-f", Find, Some(field)),
        KeyBinding::new("alt-cmd-f", FindAndReplace, None),
        KeyBinding::new("alt-cmd-f", FindAndReplace, Some(field)),
        KeyBinding::new("cmd-g", FindNext, None),
        KeyBinding::new("cmd-g", FindNext, Some(field)),
        KeyBinding::new("cmd-shift-g", FindPrevious, None),
        KeyBinding::new("cmd-shift-g", FindPrevious, Some(field)),
        KeyBinding::new("cmd-e", UseSelectionForFind, None),
        KeyBinding::new("cmd-e", UseSelectionForFind, Some(field)),
        KeyBinding::new("escape", CloseFind, bar),
        KeyBinding::new("escape", CloseFind, Some(field)),
        KeyBinding::new("enter", FindBarEnter, Some(field)),
        KeyBinding::new("shift-enter", FindBarShiftEnter, Some(field)),
        KeyBinding::new("alt-cmd-enter", ReplaceAll, bar),
        KeyBinding::new("alt-cmd-enter", ReplaceAll, Some(field)),
        KeyBinding::new("tab", FindBarNextField, Some(field)),
        KeyBinding::new("shift-tab", FindBarNextField, Some(field)),
    ]);
}

/// The bar's fields and toggles; kept while it's closed, so its toggles and replacement stay for the next ⌘F.
pub struct FindBar {
    pub(super) open: bool,
    query: Entity<InputState>,
    replace: Entity<InputState>,
    replacing: bool,
    match_case: bool,
    whole_word: bool,
    regex: bool,
    match_accents: bool,
    _subscriptions: Vec<Subscription>,
}

/// The Mac's find pasteboard (what ⌘E or a search in any app leaves for the next ⌘F). iOS has none, so there
/// nothing is read from it or kept on it.
fn read_find_pasteboard(cx: &App) -> Option<String> {
    #[cfg(target_os = "macos")]
    let text = cx.read_from_find_pasteboard().and_then(|item| item.text());
    #[cfg(not(target_os = "macos"))]
    let text = {
        let _ = cx;
        None::<String>
    };
    text.filter(|t| !t.is_empty())
}

fn write_find_pasteboard(text: String, cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.write_to_find_pasteboard(gpui_kit::ClipboardItem::new_string(text));
    #[cfg(not(target_os = "macos"))]
    let _ = (text, cx);
}

impl FindBar {
    /// The query the fields and toggles say.
    fn search_query(&self, cx: &App) -> SearchQuery {
        SearchQuery {
            text: self.query.read(cx).value().to_string(),
            regex: self.regex,
            match_case: self.match_case,
            whole_word: self.whole_word,
            accents: if self.match_accents { Accents::Exact } else { Accents::Folded },
        }
    }
}

impl Pad {
    /// Whether the find bar is open.
    pub fn find_open(&self) -> bool {
        self.find.as_ref().is_some_and(|f| f.open)
    }

    /// Whether the find bar shows its replace row.
    pub fn find_replacing(&self) -> bool {
        self.find.as_ref().is_some_and(|f| f.open && f.replacing)
    }

    /// The find bar's query field, as typed.
    pub fn find_text(&self, cx: &App) -> Option<String> {
        Some(self.find.as_ref()?.query.read(cx).value().to_string())
    }

    /// What the find bar's count says ("3 of 17").
    pub fn find_label(&self, cx: &App) -> String {
        self.editor.read(cx).search_status().label()
    }

    /// Which of the search's matches the page highlights: the bar's, or Vim's search's.
    pub fn search_painted(&self, cx: &App) -> pile_editor::Painted {
        self.editor.read(cx).search_painted()
    }

    /// The one-line selection of at most [`SEED_MAX`] characters, the query ⌘F and ⌘E take.
    fn seed(&self, cx: &App) -> Option<String> {
        let editor = self.editor.read(cx);
        let main = editor.selection().main();
        if main.is_empty() {
            return None;
        }
        let text = editor.text().slice_to_string(main.from()..main.to());
        (!text.contains('\n') && text.chars().count() <= SEED_MAX).then_some(text)
    }

    /// The query when nothing seeds one: the session's last, or the Mac's find pasteboard.
    fn last_query(&self, cx: &App) -> Option<String> {
        match self.editor.read(cx).search_query() {
            Some(q) => Some(q.text.clone()),
            None => read_find_pasteboard(cx),
        }
    }

    /// ⌘F (and ⌥⌘F with `replace`): opens the bar, its query field focused with its text selected. The query is a
    /// one-line selection's, else the session's when it isn't the bar's (Vim's search, with its case, or ⌘E's): one
    /// session, whichever key searched last. A bar opened the first time with neither takes the find pasteboard's.
    pub fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.embedded || self.shown.is_none() {
            return;
        }
        let selection = self.seed(cx);
        let session = self.editor.read(cx).search_query().cloned();
        let fresh = self.find.is_none();
        if fresh {
            self.find = Some(self.make_find_bar(window, cx));
        }
        let bar = self.find.as_mut().expect("made");
        bar.open = true;
        bar.replacing |= replace;
        let shown = bar.search_query(cx);
        let seed = match (selection, session) {
            (Some(text), _) => Some(text),
            (None, Some(query)) if query != shown => {
                bar.match_case = query.match_case;
                bar.whole_word = query.whole_word;
                bar.regex = query.regex;
                bar.match_accents = query.accents == Accents::Exact;
                Some(query.text)
            }
            (None, None) if fresh => read_find_pasteboard(cx),
            _ => None,
        };
        let query = bar.query.clone();
        if let Some(text) = seed {
            query.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        query.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        self.find_changed(cx);
        cx.notify();
    }

    fn make_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FindBar {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder("Replace"));
        let subscriptions = vec![cx.subscribe_in(&query, window, |this, input, event: &InputEvent, window, cx| {
            // An input method's marked text never searches: its commit does (Typora waits for `compositionend`).
            let composing = input.update(cx, |input, cx| input.marked_text_range(window, cx).is_some());
            if matches!(event, InputEvent::Change) && !composing {
                this.find_changed(cx);
            }
        })];
        FindBar {
            open: false,
            query,
            replace,
            replacing: false,
            match_case: false,
            whole_word: false,
            regex: false,
            match_accents: false,
            _subscriptions: subscriptions,
        }
    }

    /// The fields or toggles changed: the page searches again, off the UI thread, and Vim's `n` takes the query.
    fn find_changed(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = self.find.as_ref().filter(|b| b.open) else { return };
        let query = bar.search_query(cx);
        if let Some(vim) = self.vim.as_mut() {
            vim.set_search(&query.text);
        }
        self.editor.update(cx, |editor, cx| editor.set_search(query, cx));
        cx.notify();
    }

    /// ⌘G and ⇧⌘G, and Enter and ⇧Enter in the query: the next or previous match, selected. With the bar closed,
    /// the last query, or the Mac's find pasteboard's. A Vim search still waiting for the page's search text (`dn`)
    /// runs first, from the menu too.
    pub fn find_step(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_vim(window, cx);
        if self.editor.read(cx).search_query().is_none()
            && let Some(text) = self.last_query(cx)
        {
            self.editor.update(cx, |editor, _| editor.set_search_query(SearchQuery::new(text)));
        }
        if let Some(text) = self.editor.read(cx).search_query().map(|q| q.text.clone()) {
            write_find_pasteboard(text, cx);
        }
        self.editor.update(cx, |editor, cx| editor.select_match(direction, cx));
        self.sync_caret(cx);
        cx.notify();
    }

    /// ⌘E: the selection becomes the query (the bar's too, if open), without opening the bar; after a Vim search still
    /// waiting for the page's search text has run, as it was asked for first.
    pub fn use_selection_for_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_vim(window, cx);
        let Some(text) = self.seed(cx) else { return };
        write_find_pasteboard(text.clone(), cx);
        if let Some(vim) = self.vim.as_mut() {
            vim.set_search(&text);
        }
        match self.find.as_ref().filter(|b| b.open).map(|b| b.query.clone()) {
            Some(query) => query.update(cx, |input, cx| input.set_value(text, window, cx)),
            None => {
                let query = match &self.find {
                    Some(bar) => SearchQuery { text, ..bar.search_query(cx) },
                    None => SearchQuery::new(text),
                };
                self.editor.update(cx, |editor, _| editor.set_search_query(query));
            }
        }
        cx.notify();
    }

    /// Esc in the bar: it closes, the current match is selected (or the view goes back to the selection) and the
    /// page has the caret.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find.as_mut().filter(|b| b.open) else { return };
        bar.open = false;
        self.editor.update(cx, |editor, cx| editor.close_search(cx));
        self.focus_page(window, cx);
        self.sync_caret(cx);
        cx.notify();
    }

    /// Enter in the bar: in the query the next match, in the replace field replace the current one and go on.
    fn find_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find.as_ref() else { return };
        if bar.replacing && bar.replace.focus_handle(cx).is_focused(window) {
            let text = bar.replace.read(cx).value().to_string();
            self.editor.update(cx, |editor, cx| editor.replace_current(&text, cx));
            cx.notify();
        } else {
            self.find_step(Direction::Next, window, cx);
        }
    }

    /// All, or ⌥⌘Enter: every match replaced, in one undo step.
    pub fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = self.find.as_ref().filter(|b| b.open) else { return };
        let text = bar.replace.read(cx).value().to_string();
        self.editor.update(cx, |editor, cx| editor.replace_all(&text, cx));
        cx.notify();
    }

    /// Tab in the bar: the other field, when the replace row shows.
    fn find_next_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find.as_ref().filter(|b| b.open && b.replacing) else { return };
        let target = if bar.query.focus_handle(cx).is_focused(window) { bar.replace.clone() } else { bar.query.clone() };
        target.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
    }

    fn toggle_find_option(&mut self, toggle: fn(&mut FindBar), cx: &mut Context<Self>) {
        if let Some(bar) = self.find.as_mut() {
            toggle(bar);
            self.find_changed(cx);
        }
    }

    /// Whether the page's find keys stand down: a picker or Settings over the page has the keys.
    fn find_blocked(&self) -> bool {
        self.quick_open.is_some() || self.settings.is_some()
    }

    /// The find actions every window answers (the menu's and the keys'), unless a panel over the page has the keys.
    pub(super) fn find_actions<E: InteractiveElement>(&self, element: E, cx: &mut Context<Self>) -> E {
        element
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                if !this.find_blocked() {
                    this.open_find(false, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &FindAndReplace, window, cx| {
                if !this.find_blocked() {
                    this.open_find(true, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| {
                if !this.find_blocked() {
                    this.find_step(Direction::Next, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| {
                if !this.find_blocked() {
                    this.find_step(Direction::Previous, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &UseSelectionForFind, window, cx| {
                if !this.find_blocked() {
                    this.use_selection_for_find(window, cx)
                }
            }))
    }

    /// The bar, while open.
    pub(super) fn render_find_bar(&self, style: &Style, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let bar = self.find.as_ref().filter(|b| b.open)?;
        let p = style.palette;
        let status = self.editor.read(cx).search_status();
        let label = status.label();
        let none = !label.is_empty() && status.count == 0;
        let toggle = |id: &'static str, text: &'static str, on: bool, flip: fn(&mut FindBar)| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .px_1()
                .rounded_sm()
                .cursor_pointer()
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.bg(p.accent.opacity(0.18)))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_find_option(flip, cx)))
        };
        let button = |id: &'static str, text: &'static str| {
            div().id(id).debug_selector(move || id.to_owned()).px_1().rounded_sm().cursor_pointer().text_color(p.muted).child(text)
        };
        let field = |input: &Entity<InputState>| div().w(px(240.)).child(Input::new(input));
        let query_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(field(&bar.query))
            .child(toggle("find-case", "Aa", bar.match_case, |b| b.match_case = !b.match_case))
            .child(toggle("find-word", "W", bar.whole_word, |b| b.whole_word = !b.whole_word))
            .child(toggle("find-regex", ".*", bar.regex, |b| b.regex = !b.regex))
            .child(toggle("find-accents", "é", bar.match_accents, |b| b.match_accents = !b.match_accents))
            .child(
                div()
                    .debug_selector(|| "find-count".to_owned())
                    .min_w(px(84.))
                    .text_color(if none { p.danger } else { p.muted })
                    .child(label),
            )
            .child(button("find-previous", "‹").on_click(cx.listener(|this, _, window, cx| this.find_step(Direction::Previous, window, cx))))
            .child(button("find-next", "›").on_click(cx.listener(|this, _, window, cx| this.find_step(Direction::Next, window, cx))))
            // A visible close, for a finger (no Esc on the iPhone's keyboard) and the mouse.
            .child(button("find-close", "✕").on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))));
        let replace_row = bar.replacing.then(|| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(field(&bar.replace))
                .child(button("find-replace", "Replace").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(text) = this.find.as_ref().map(|b| b.replace.read(cx).value().to_string()) {
                        this.editor.update(cx, |editor: &mut MarkdownEditor, cx| editor.replace_current(&text, cx));
                    }
                    cx.notify();
                })))
                .child(button("find-replace-all", "All").on_click(cx.listener(|this, _, _, cx| this.replace_all(cx))))
        });
        Some(
            div()
                .id("find-bar")
                .debug_selector(|| "find-bar".to_owned())
                .key_context(CONTEXT)
                .w_full()
                .flex()
                .flex_col()
                .gap_1()
                .px(style.space.chrome)
                .py_1()
                .border_b_1()
                .border_color(p.faint.opacity(0.5))
                .bg(p.paper)
                .text_size(style.type_.small_size)
                .font_family(style.type_.body_family.clone())
                .on_action(cx.listener(|this, _: &CloseFind, window, cx| this.close_find(window, cx)))
                .on_action(cx.listener(|this, _: &FindBarEnter, window, cx| this.find_enter(window, cx)))
                .on_action(cx.listener(|this, _: &FindBarShiftEnter, window, cx| this.find_step(Direction::Previous, window, cx)))
                .on_action(cx.listener(|this, _: &ReplaceAll, _, cx| this.replace_all(cx)))
                .on_action(cx.listener(|this, _: &FindBarNextField, window, cx| this.find_next_field(window, cx)))
                .child(query_row)
                .children(replace_row)
                .into_any_element(),
        )
    }
}
